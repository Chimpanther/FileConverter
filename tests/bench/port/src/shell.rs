//! Times the shell extension the way Explorer uses it. Usage:
//!
//! ```text
//! shell.exe <FileConverterExtension.dll> <out.json> <iterations> <selected file>...
//! ```
//!
//! The first iteration includes what happens once per Explorer process (loading
//! the DLL). Every iteration creates a new handler object, calls `Initialize`
//! and `QueryContextMenu`, and releases it. `HKCU\Software\FileConverter\Path`
//! must point at the installed `FileConverter.exe`, next to which the default
//! settings are read when the user has none.

#![allow(unsafe_code)]

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows_host::main()
}

#[cfg(windows)]
mod windows_host {
    use std::error::Error;
    use std::ffi::c_void;
    use std::time::Instant;

    use serde_json::{Value, json};
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, IClassFactory, IDataObject,
    };
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        IContextMenu, IShellExtInit, IShellFolder, SHBindToParent, SHParseDisplayName,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetSubMenu, HMENU,
    };
    use windows_core::{GUID, HRESULT, HSTRING, Interface, s};

    const CLSID: GUID = GUID::from_u128(0xAF9B72B5_F4E4_44B0_A3D9_B55B748EFE90);

    type GetClassObject =
        unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

    fn milliseconds(since: Instant) -> f64 {
        since.elapsed().as_secs_f64() * 1000.0
    }

    fn working_set() -> (usize, usize) {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: the structure is writable for the size passed.
        let _ = unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
        };
        (counters.WorkingSetSize, counters.PagefileUsage)
    }

    /// The data object the shell makes for files of one folder.
    fn data_object(paths: &[String]) -> Result<IDataObject, Box<dyn Error>> {
        let mut lists = Vec::new();
        for path in paths {
            let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: the name is NUL terminated and `list` is writable.
            unsafe { SHParseDisplayName(&HSTRING::from(path.as_str()), None, &mut list, 0, None) }?;
            lists.push(list);
        }
        let mut folder: Option<IShellFolder> = None;
        let mut children = Vec::new();
        for &list in &lists {
            let mut child = std::ptr::null_mut();
            // SAFETY: a full item id list; `child` points into it.
            let parent: IShellFolder = unsafe { SHBindToParent(list, Some(&mut child)) }?;
            folder.get_or_insert(parent);
            children.push(child.cast_const());
        }
        // SAFETY: the children are relative ids of items in `folder`.
        let object = unsafe {
            folder
                .ok_or("no selection")?
                .GetUIObjectOf(Default::default(), &children, None)
        }?;
        for list in lists {
            // SAFETY: allocated by the shell with the task allocator.
            unsafe { CoTaskMemFree(Some(list.cast_const().cast())) };
        }
        Ok(object)
    }

    /// Items of a menu, submenus included: (entries, submenus).
    fn count(menu: HMENU) -> (i32, i32) {
        // SAFETY: a menu handle; -1 for a bad one.
        let direct = unsafe { GetMenuItemCount(Some(menu)) };
        let mut total = (direct.max(0), 0);
        for position in 0..direct {
            // SAFETY: a position below the count.
            let sub = unsafe { GetSubMenu(menu, position) };
            if !sub.is_invalid() {
                let (items, submenus) = count(sub);
                total.0 += items;
                total.1 += submenus + 1;
            }
        }
        total
    }

    pub(super) fn main() -> Result<(), Box<dyn Error>> {
        let mut arguments = std::env::args().skip(1);
        let (Some(dll), Some(out), Some(iterations)) =
            (arguments.next(), arguments.next(), arguments.next())
        else {
            return Err("usage: shell <dll> <out> <iterations> <file>...".into());
        };
        let files: Vec<String> = arguments.collect();
        let iterations: usize = iterations.parse()?;

        // Explorer has COM and the shell loaded before the extension.
        // SAFETY: no preconditions.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        let selection = data_object(&files)?;
        // SAFETY: no preconditions.
        let warm_up = unsafe { CreatePopupMenu() }?;
        // SAFETY: just created.
        unsafe { DestroyMenu(warm_up) }?;

        let before = working_set();
        let started = Instant::now();
        // SAFETY: loading runs the initialiser of the DLL under test.
        let module = unsafe { LoadLibraryW(&HSTRING::from(dll.as_str())) }?;
        // SAFETY: the module is loaded and the name is NUL terminated.
        let entry =
            unsafe { GetProcAddress(module, s!("DllGetClassObject")) }.ok_or("no export")?;
        // SAFETY: an export of this name has this signature by the COM contract.
        let get_class_object = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClassObject>(entry)
        };
        let load = milliseconds(started);
        let loaded = working_set();

        let mut runs = Vec::new();
        let mut shown = Value::Null;
        let mut after = loaded;
        for iteration in 0..iterations {
            let started = Instant::now();
            let mut factory = std::ptr::null_mut();
            // SAFETY: the pointers are valid for the call.
            unsafe { get_class_object(&CLSID, &IClassFactory::IID, &mut factory) }.ok()?;
            // SAFETY: on success an owned class factory.
            let factory = unsafe { IClassFactory::from_raw(factory) };
            // SAFETY: no aggregation.
            let init: IShellExtInit = unsafe { factory.CreateInstance(None) }?;
            let create = milliseconds(started);

            let started = Instant::now();
            // SAFETY: a data object for existing files; no folder or key.
            unsafe { init.Initialize(None, &selection, None) }?;
            let initialize = milliseconds(started);

            let context: IContextMenu = init.cast()?;
            // SAFETY: no preconditions.
            let menu = unsafe { CreatePopupMenu() }?;
            let started = Instant::now();
            // SAFETY: a menu and a range of command ids, as Explorer passes.
            let result = unsafe { context.QueryContextMenu(menu, 0, 1, 0x7fff, 0) };
            let query = milliseconds(started);
            result.ok()?;
            if iteration == 0 {
                after = working_set();
                let (items, submenus) = count(menu);
                shown = json!({
                    "items_including_separators_and_folders": items,
                    "submenus": submenus,
                    // The success code is the number of command ids used.
                    "command_ids": result.0,
                });
            }
            let started = Instant::now();
            drop(context);
            drop(init);
            drop(factory);
            // SAFETY: created above, destroyed once.
            unsafe { DestroyMenu(menu) }?;
            let release = milliseconds(started);
            runs.push(json!({
                "create": create,
                "initialize": initialize,
                "query": query,
                "release": release,
            }));
        }

        std::fs::write(
            out,
            serde_json::to_string(&json!({
                "load": load,
                "iterations": runs,
                "menu": shown,
                "working_set": {
                    "before_load": before.0,
                    "after_load": loaded.0,
                    "after_first_query": after.0,
                    "final": working_set().0,
                },
                "private_bytes": {
                    "before_load": before.1,
                    "after_load": loaded.1,
                    "after_first_query": after.1,
                    "final": working_set().1,
                },
            }))?,
        )?;
        Ok(())
    }
}
