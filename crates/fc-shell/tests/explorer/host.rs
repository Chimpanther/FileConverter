//! The Win32 side of the harness: what Explorer, the installed application and
//! a person closing message boxes would do.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{DV_E_FORMATETC, E_INVALIDARG, E_NOTIMPL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DIBSECTION,
    DeleteDC, DeleteObject, GetObjectW, HBITMAP, HGDIOBJ, SelectObject,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Com::{
    CoTaskMemFree, FORMATETC, IAdviseSink, IClassFactory, IDataObject, IDataObject_Impl,
    IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Environment::GetCommandLineW;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMINVOKECOMMANDINFO, DROPFILES, FOLDERID_LocalAppData, IContextMenu, IShellFolder,
    KF_FLAG_DEFAULT, SHBindToParent, SHGetKnownFolderPath, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, EnumChildWindows, EnumWindows, GetClassNameW,
    GetMenuItemCount, GetMenuItemInfoW, GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId,
    HICON, HMENU, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW, MENUITEMINFOW, MFS_DISABLED,
    MFT_SEPARATOR, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU,
    PostMessageW, SM_CXSMICON, SW_SHOWNORMAL, WM_CLOSE,
};
use windows_core::{BOOL, GUID, HRESULT, HSTRING, Interface, PCSTR, PWSTR, Ref, implement, w};

/// How long the stand-in and the harness wait for each other.
const PATIENCE: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------- the stand-in

/// Run as `FileConverter.exe`: writes down the command line, and for a list
/// file keeps running until told to exit, so that the harness can see when the
/// list is deleted.
pub fn record_launch() {
    let directory = std::env::current_exe()
        .expect("own path")
        .parent()
        .expect("own directory")
        .to_path_buf();
    // SAFETY: the returned string is NUL terminated and lives as long as the
    // process.
    let command_line = unsafe { GetCommandLineW() };
    // SAFETY: as above.
    let command_line = unsafe { command_line.as_wide() };
    let list = std::env::args_os()
        .skip_while(|argument| argument != "--input-files")
        .nth(1);
    if let Some(list) = &list {
        let contents = std::fs::read(list).expect("list file");
        std::fs::write(directory.join("record.list"), contents).expect("list copy");
    }
    let bytes: Vec<u8> = command_line.iter().flat_map(|u| u.to_le_bytes()).collect();
    std::fs::write(directory.join("record.tmp"), bytes).expect("record");
    std::fs::rename(directory.join("record.tmp"), directory.join("record")).expect("record");
    if list.is_some() {
        let release = directory.join("release");
        wait_for(|| release.exists().then_some(()));
        let _ = std::fs::remove_file(release);
    }
}

pub fn wait_for<T>(mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = probe() {
            return Some(found);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------- the DLL

type GetClassObject =
    unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type CanUnloadNow = unsafe extern "system" fn() -> HRESULT;

#[derive(Clone, Copy)]
pub struct Extension {
    get_class_object: GetClassObject,
    can_unload_now: CanUnloadNow,
}

impl Extension {
    pub fn load(dll: &Path) -> Self {
        let name = HSTRING::from(dll.as_os_str());
        // SAFETY: `name` is NUL terminated; loading runs the DLL's initialiser,
        // which is the code under test.
        let module = unsafe { LoadLibraryW(&name) }.expect("load the extension");
        // SAFETY: the module is loaded and the names are NUL terminated.
        let get = unsafe { GetProcAddress(module, windows_core::s!("DllGetClassObject")) };
        // SAFETY: as above.
        let can = unsafe { GetProcAddress(module, windows_core::s!("DllCanUnloadNow")) };
        // SAFETY: an export of this name has this signature by the COM contract.
        let get_class_object = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClassObject>(
                get.expect("DllGetClassObject"),
            )
        };
        // SAFETY: as above.
        let can_unload_now = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, CanUnloadNow>(
                can.expect("DllCanUnloadNow"),
            )
        };
        Self {
            get_class_object,
            can_unload_now,
        }
    }

    pub fn class_object<T: Interface>(&self, class: &GUID) -> windows_core::Result<T> {
        let mut object = std::ptr::null_mut();
        // SAFETY: the pointers are valid for the call.
        unsafe { (self.get_class_object)(class, &T::IID, &mut object) }.ok()?;
        // SAFETY: on success the export returned an owned `T`.
        Ok(unsafe { T::from_raw(object) })
    }

    pub fn factory(&self) -> IClassFactory {
        self.class_object(&FileConverterExtension::CLSID)
            .expect("class factory")
    }

    pub fn can_unload_now(&self) -> HRESULT {
        // SAFETY: no preconditions.
        unsafe { (self.can_unload_now)() }
    }
}

// ---------------------------------------------------------------- data objects

struct ItemIdList(*mut ITEMIDLIST);

impl Drop for ItemIdList {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell with the task allocator, freed once.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

fn parse_name(path: &str) -> ItemIdList {
    let name = HSTRING::from(path);
    let mut list = std::ptr::null_mut();
    // SAFETY: `name` is NUL terminated and `list` is writable.
    unsafe { SHParseDisplayName(&name, None, &mut list, 0, None) }
        .unwrap_or_else(|error| panic!("the shell cannot find {path}: {error}"));
    ItemIdList(list)
}

/// The data object the shell itself makes for existing items of one folder.
pub fn shell_data_object(paths: &[String]) -> IDataObject {
    let lists: Vec<ItemIdList> = paths.iter().map(|path| parse_name(path)).collect();
    let mut children = Vec::new();
    let mut folder = None;
    for list in &lists {
        let mut child = std::ptr::null_mut();
        // SAFETY: the list is a full item id list; `child` receives a pointer
        // into it, which lives as long as `lists`.
        let parent: IShellFolder =
            unsafe { SHBindToParent(list.0, Some(&mut child)) }.expect("parent folder");
        folder.get_or_insert(parent);
        children.push(child.cast_const());
    }
    // SAFETY: the children are relative ids of items in `folder`.
    unsafe {
        folder
            .expect("a selection")
            .GetUIObjectOf(HWND::default(), &children, None)
    }
    .expect("data object")
}

/// A data object written here, for what the shell of the test system cannot
/// make: paths that need not exist, or no file list at all.
#[implement(IDataObject)]
struct HandMade {
    /// The names of a `CF_HDROP`, double NUL terminated.
    names: Option<Vec<u16>>,
}

impl IDataObject_Impl for HandMade_Impl {
    fn GetData(&self, format: *const FORMATETC) -> windows_core::Result<STGMEDIUM> {
        // SAFETY: the caller passes a valid format description.
        let format = unsafe { format.as_ref() }.ok_or(E_INVALIDARG)?;
        let names = self
            .names
            .as_ref()
            .filter(|_| format.cfFormat == CF_HDROP.0)
            .ok_or(DV_E_FORMATETC)?;
        let header = size_of::<DROPFILES>();
        // SAFETY: no preconditions.
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, header + names.len() * 2) }?;
        // SAFETY: a fresh moveable block, locked until the matching unlock.
        let target = unsafe { GlobalLock(memory) }.cast::<u8>();
        let files = DROPFILES {
            pFiles: header as u32,
            fWide: true.into(),
            ..Default::default()
        };
        // SAFETY: the block holds the header followed by the names.
        unsafe {
            target.cast::<DROPFILES>().write_unaligned(files);
            std::ptr::copy_nonoverlapping(
                names.as_ptr().cast::<u8>(),
                target.add(header),
                names.len() * 2,
            );
            let _ = GlobalUnlock(memory);
        }
        // The receiver releases the memory.
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            ..Default::default()
        })
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(
        &self,
        _: *const FORMATETC,
        _: *const STGMEDIUM,
        _: BOOL,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, _: u32) -> windows_core::Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }

    fn DAdvise(
        &self,
        _: *const FORMATETC,
        _: u32,
        _: Ref<IAdviseSink>,
    ) -> windows_core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _: u32) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows_core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

pub fn drop_data_object(paths: &[Vec<u16>]) -> IDataObject {
    let mut names = Vec::new();
    for path in paths {
        names.extend_from_slice(path);
        names.push(0);
    }
    names.push(0);
    HandMade { names: Some(names) }.into()
}

/// A data object without any file, as a virtual item gives.
pub fn empty_data_object() -> IDataObject {
    HandMade { names: None }.into()
}

// ---------------------------------------------------------------- menus

/// A line of a native menu.
#[derive(Debug)]
pub struct Line {
    pub separator: bool,
    pub text: String,
    pub enabled: bool,
    pub bitmap: Option<HBITMAP>,
    pub id: u32,
    pub children: Vec<Line>,
}

pub fn read_menu(menu: HMENU) -> Vec<Line> {
    // SAFETY: a bad handle gives -1.
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    (0..u32::try_from(count).expect("a menu"))
        .map(|position| {
            let mut text = [0_u16; 1024];
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING | MIIM_SUBMENU | MIIM_BITMAP,
                dwTypeData: PWSTR(text.as_mut_ptr()),
                cch: text.len() as u32,
                ..Default::default()
            };
            // SAFETY: `info` has its size set and points to a buffer of `cch`
            // units.
            unsafe { GetMenuItemInfoW(menu, position, true, &mut info) }.expect("menu item");
            let separator = info.fType.0 & MFT_SEPARATOR.0 != 0;
            Line {
                separator,
                text: if separator {
                    String::new()
                } else {
                    String::from_utf16_lossy(&text[..info.cch as usize])
                },
                enabled: info.fState.0 & MFS_DISABLED.0 == 0,
                bitmap: (!info.hbmpItem.is_invalid()).then_some(info.hbmpItem),
                id: info.wID,
                children: if info.hSubMenu.is_invalid() {
                    Vec::new()
                } else {
                    read_menu(info.hSubMenu)
                },
            }
        })
        .collect()
}

pub fn invoke(menu: &IContextMenu, verb: usize) -> windows_core::Result<()> {
    let info = CMINVOKECOMMANDINFO {
        cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
        lpVerb: PCSTR(std::ptr::without_provenance(verb)),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is complete and lives across the call. A verb below 65536
    // is an offset; anything else must point to a string, which the callers
    // provide.
    unsafe { menu.InvokeCommand(&info) }
}

// ---------------------------------------------------------------- bitmaps

/// Size and pixels of a 32 bit DIB section, in memory order.
pub fn bitmap_pixels(bitmap: HBITMAP) -> (u32, u32, Vec<u32>) {
    let mut section = DIBSECTION::default();
    // SAFETY: `section` is writable for the size passed.
    let written = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<DIBSECTION>() as i32,
            Some((&raw mut section).cast()),
        )
    };
    assert_eq!(
        written as usize,
        size_of::<DIBSECTION>(),
        "not a DIB section"
    );
    assert_eq!(section.dsBm.bmBitsPixel, 32);
    let width = section.dsBm.bmWidth as u32;
    let height = section.dsBm.bmHeight as u32;
    // SAFETY: a DIB section keeps width x height pixels at `bmBits`.
    let pixels = unsafe {
        std::slice::from_raw_parts(section.dsBm.bmBits.cast::<u32>(), (width * height) as usize)
    }
    .to_vec();
    (width, height, pixels)
}

pub fn small_icon_size() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetSystemMetrics(SM_CXSMICON) as u32 }
}

/// What Windows itself draws for the icon file at `size` onto `background`.
pub fn draw_icon(file: &Path, size: u32, background: u32) -> Vec<u32> {
    let name = HSTRING::from(file.as_os_str());
    // SAFETY: `name` is NUL terminated.
    let icon = unsafe {
        LoadImageW(
            None,
            &name,
            IMAGE_ICON,
            size as i32,
            size as i32,
            LR_LOADFROMFILE,
        )
    }
    .expect("icon file");
    let icon = HICON(icon.0);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: a valid 32 bit DIB description and a writable pointer.
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
        .expect("section");
    let count = (size * size) as usize;
    // SAFETY: the new section holds size x size pixels.
    unsafe { std::slice::from_raw_parts_mut(bits.cast::<u32>(), count) }.fill(background);
    // SAFETY: no preconditions.
    let context = unsafe { CreateCompatibleDC(None) };
    // SAFETY: both handles are live.
    let previous = unsafe { SelectObject(context, HGDIOBJ(bitmap.0)) };
    // SAFETY: the context has the section selected.
    unsafe {
        DrawIconEx(
            context,
            0,
            0,
            icon,
            size as i32,
            size as i32,
            0,
            None,
            DI_NORMAL,
        )
    }
    .expect("draw");
    // SAFETY: the section holds size x size pixels.
    let pixels = unsafe { std::slice::from_raw_parts(bits.cast::<u32>(), count) }.to_vec();
    // SAFETY: restoring and releasing what was created above.
    unsafe {
        SelectObject(context, previous);
        let _ = DeleteDC(context);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DestroyIcon(icon);
    }
    pixels
}

// ---------------------------------------------------------------- message boxes

struct Search {
    process: u32,
    found: Option<HWND>,
    texts: Vec<String>,
}

fn window_text(window: HWND) -> String {
    let mut buffer = [0_u16; 1024];
    // SAFETY: the buffer is writable for its length.
    let length = unsafe { GetWindowTextW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length as usize])
}

unsafe extern "system" fn find_dialog(window: HWND, state: LPARAM) -> BOOL {
    // SAFETY: `state` is the `Search` passed to `EnumWindows`, which is not
    // touched elsewhere while it enumerates.
    let search = unsafe { &mut *(state.0 as *mut Search) };
    let mut process = 0;
    // SAFETY: `process` is writable.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    let mut class = [0_u16; 16];
    // SAFETY: the buffer is writable for its length.
    let length = unsafe { GetClassNameW(window, &mut class) };
    if process == search.process && String::from_utf16_lossy(&class[..length as usize]) == "#32770"
    {
        search.found = Some(window);
        return false.into();
    }
    true.into()
}

unsafe extern "system" fn collect_texts(window: HWND, state: LPARAM) -> BOOL {
    // SAFETY: as in `find_dialog`.
    let search = unsafe { &mut *(state.0 as *mut Search) };
    let mut class = [0_u16; 16];
    // SAFETY: the buffer is writable for its length.
    let length = unsafe { GetClassNameW(window, &mut class) };
    if String::from_utf16_lossy(&class[..length as usize]).eq_ignore_ascii_case("static") {
        let text = window_text(window);
        if !text.is_empty() {
            search.texts.push(text);
        }
    }
    true.into()
}

/// Runs `action`, which is expected to show a message box, closes the box and
/// returns its title and text.
pub fn with_message_box<T>(action: impl FnOnce() -> T) -> (T, Option<(String, String)>) {
    let (seen, result) = mpsc::channel();
    // SAFETY: no preconditions.
    let process = unsafe { GetCurrentProcessId() };
    let closer = std::thread::spawn(move || {
        let found = wait_for(|| {
            let mut search = Search {
                process,
                found: None,
                texts: Vec::new(),
            };
            let state = LPARAM(&raw mut search as isize);
            // SAFETY: the callback only uses `state` as the `Search` it is. An
            // early stop is reported as an error, which is expected.
            let _ = unsafe { EnumWindows(Some(find_dialog), state) };
            let dialog = search.found?;
            // SAFETY: as above.
            let _ = unsafe { EnumChildWindows(Some(dialog), Some(collect_texts), state) };
            (!search.texts.is_empty()).then(|| {
                let message = (window_text(dialog), search.texts.join("\n"));
                // SAFETY: posting to a window has no preconditions.
                let _ = unsafe { PostMessageW(Some(dialog), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                message
            })
        });
        let _ = seen.send(found);
    });
    let value = action();
    // Without a box the closer gives up after its patience runs out.
    let message = result.recv().ok().flatten();
    closer.join().expect("closer");
    (value, message)
}

// ---------------------------------------------------------------- machine

/// `%LocalAppData%`.
pub fn local_app_data() -> PathBuf {
    // SAFETY: a constant folder id and no token.
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None) }
        .expect("local app data");
    // SAFETY: the string just returned.
    let folder = OsString::from_wide(unsafe { path.as_wide() });
    // SAFETY: freed with the allocator that made it, once.
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    folder.into()
}

/// The file version and the product name of a binary.
pub fn version_of(file: &Path) -> Option<([u16; 4], String)> {
    let name = HSTRING::from(file.as_os_str());
    // SAFETY: `name` is NUL terminated.
    let size = unsafe { GetFileVersionInfoSizeW(&name, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0_u8; size as usize];
    // SAFETY: the buffer has the size just returned.
    unsafe { GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()) }.ok()?;
    let query = |block: windows_core::PCWSTR| {
        let mut value = std::ptr::null_mut();
        let mut length = 0;
        // SAFETY: `data` is a version block; the result points into it.
        unsafe { VerQueryValueW(data.as_ptr().cast(), block, &mut value, &mut length) }
            .as_bool()
            .then_some((value, length))
    };
    let (fixed, _) = query(w!("\\"))?;
    // SAFETY: the root block is a `VS_FIXEDFILEINFO`.
    let fixed = unsafe { fixed.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    let version = [
        (fixed.dwFileVersionMS >> 16) as u16,
        fixed.dwFileVersionMS as u16,
        (fixed.dwFileVersionLS >> 16) as u16,
        fixed.dwFileVersionLS as u16,
    ];
    let (product, length) = query(w!("\\StringFileInfo\\040904B0\\ProductName"))?;
    // SAFETY: a string value of `length` units including its terminator.
    let product = unsafe { std::slice::from_raw_parts(product.cast::<u16>(), length as usize) };
    let product = String::from_utf16_lossy(product);
    Some((version, product.trim_end_matches('\0').to_owned()))
}
