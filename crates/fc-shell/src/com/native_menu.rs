//! The classic menu, as SharpShell's `NativeContextMenuWrapper` built it: every
//! item, separators and folders included, takes the next command id in the
//! order it is inserted, a submenu right after its parent.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
    HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetSystemMetrics, HMENU, InsertMenuItemW, MENUITEMINFOW,
    MFS_DISABLED, MFS_ENABLED, MFT_SEPARATOR, MFT_STRING, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, SM_CXSMICON,
};
use windows_core::{HSTRING, PWSTR};

use crate::icon::{self, Icon, Image};
use crate::menu::{self, Item};

/// What a command id does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Command {
    None,
    Settings,
    /// The preset's full name.
    Convert(String),
}

/// A menu bitmap, deleted when dropped. Kept as the handle's address, since GDI
/// bitmaps are not tied to a thread.
#[derive(Debug)]
struct Bitmap(usize);

impl Bitmap {
    fn new(image: &Image) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: i32::try_from(image.width).ok()?,
                // Negative: the first row is the top one.
                biHeight: -i32::try_from(image.height).ok()?,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` describes an uncompressed 32 bit DIB without palette,
        // `bits` is a writable pointer, and no file mapping is used.
        let handle = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) };
        let bitmap = Self(handle.ok()?.0.expose_provenance());
        let count = (image.width as usize) * (image.height as usize);
        if bits.is_null() || image.pixels.len() != count {
            return None;
        }
        // SAFETY: the section holds width x height 32 bit pixels, which is the
        // length of `pixels` as checked; it is newly allocated, so the two do
        // not overlap, and no GDI drawing on it is pending.
        unsafe {
            std::ptr::copy_nonoverlapping(image.pixels.as_ptr(), bits.cast::<u32>(), count);
        }
        Some(bitmap)
    }

    fn handle(&self) -> HBITMAP {
        HBITMAP(std::ptr::with_exposed_provenance_mut(self.0))
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `new` and is deleted only here.
        let _ = unsafe { DeleteObject(HGDIOBJ(self.handle().0)) };
    }
}

/// The four icons at the small icon size. A missing one leaves its items
/// without picture.
#[derive(Debug)]
pub(super) struct Bitmaps([Option<Bitmap>; 4]);

impl Bitmaps {
    pub(super) fn load() -> Self {
        // SAFETY: no preconditions.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
        let size = u32::try_from(size).ok().filter(|&s| s > 0).unwrap_or(16);
        Self(
            Icon::ALL
                .map(|icon| icon::decode(icon.file(), size).and_then(|image| Bitmap::new(&image))),
        )
    }

    fn get(&self, icon: Icon) -> Option<HBITMAP> {
        let index = Icon::ALL.iter().position(|&candidate| candidate == icon)?;
        self.0[index].as_ref().map(Bitmap::handle)
    }
}

/// One line to insert.
struct Line<'a> {
    label: &'a str,
    enabled: bool,
    icon: Option<Icon>,
    command: Command,
}

pub(super) struct Builder<'a> {
    bitmaps: &'a Bitmaps,
    preset_icons: bool,
    first: u32,
    last: u32,
    commands: Vec<Command>,
}

impl<'a> Builder<'a> {
    /// Command ids run from `first` and do not exceed `last`.
    pub(super) fn new(bitmaps: &'a Bitmaps, preset_icons: bool, first: u32, last: u32) -> Self {
        Self {
            bitmaps,
            preset_icons,
            first,
            last,
            commands: Vec::new(),
        }
    }

    /// Puts "File Converter" with `items` below it at `position` of `menu`, and
    /// returns what each command offset does.
    pub(super) fn insert(mut self, menu: HMENU, position: u32, items: &[Item<'_>]) -> Vec<Command> {
        let root = Line {
            label: menu::ROOT_LABEL,
            enabled: true,
            icon: Some(Icon::Application),
            command: Command::None,
        };
        self.submenu(menu, position, root, items);
        self.commands
    }

    fn next_id(&self) -> Option<u32> {
        u32::try_from(self.commands.len())
            .ok()
            .and_then(|offset| self.first.checked_add(offset))
            .filter(|&id| id <= self.last)
    }

    fn items(&mut self, menu: HMENU, items: &[Item<'_>]) {
        // Positions count the lines that were actually inserted.
        let mut position = 0;
        for item in items {
            let inserted = match item {
                Item::Folder { label, items } => {
                    let folder = Line {
                        label,
                        enabled: true,
                        icon: Some(Icon::Folder),
                        command: Command::None,
                    };
                    self.submenu(menu, position, folder, items)
                }
                Item::Preset {
                    label,
                    full_name,
                    enabled,
                } => {
                    let command = if *enabled {
                        Command::Convert((*full_name).to_owned())
                    } else {
                        Command::None
                    };
                    let preset = Line {
                        label,
                        enabled: *enabled,
                        icon: self.preset_icons.then_some(Icon::Preset),
                        command,
                    };
                    self.line(menu, position, preset, None)
                }
                Item::Separator => self.separator(menu, position),
                Item::ConfigurePresets => {
                    let configure = Line {
                        label: menu::CONFIGURE_PRESETS_LABEL,
                        enabled: true,
                        icon: Some(Icon::Settings),
                        command: Command::Settings,
                    };
                    self.line(menu, position, configure, None)
                }
            };
            position += u32::from(inserted);
        }
    }

    fn submenu(&mut self, menu: HMENU, position: u32, line: Line<'_>, items: &[Item<'_>]) -> bool {
        // SAFETY: no preconditions.
        let Ok(popup) = (unsafe { CreatePopupMenu() }) else {
            return false;
        };
        let inserted = self.line(menu, position, line, Some(popup));
        if inserted {
            self.items(popup, items);
        } else {
            // SAFETY: the popup was not attached to any menu, so it is still
            // ours to destroy.
            let _ = unsafe { DestroyMenu(popup) };
        }
        inserted
    }

    fn line(&mut self, menu: HMENU, position: u32, line: Line<'_>, popup: Option<HMENU>) -> bool {
        let Some(id) = self.next_id() else {
            return false;
        };
        let label = HSTRING::from(line.label);
        let bitmap = line.icon.and_then(|icon| self.bitmaps.get(icon));
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STATE | MIIM_ID | MIIM_STRING | MIIM_FTYPE,
            fType: MFT_STRING,
            fState: if line.enabled {
                MFS_ENABLED
            } else {
                MFS_DISABLED
            },
            wID: id,
            // Only read by `InsertMenuItemW`.
            dwTypeData: PWSTR(label.as_ptr().cast_mut()),
            ..Default::default()
        };
        if let Some(bitmap) = bitmap {
            info.fMask |= MIIM_BITMAP;
            info.hbmpItem = bitmap;
        }
        if let Some(popup) = popup {
            info.fMask |= MIIM_SUBMENU;
            info.hSubMenu = popup;
        }
        // SAFETY: `info` has its size set; `label` is NUL terminated and lives
        // across the call, which copies it; the handles are valid or unused. A
        // bad `menu` handle makes the call fail.
        let inserted = unsafe { InsertMenuItemW(menu, position, true, &info) }.is_ok();
        if inserted {
            self.commands.push(line.command);
        }
        inserted
    }

    fn separator(&mut self, menu: HMENU, position: u32) -> bool {
        if self.next_id().is_none() {
            return false;
        }
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE,
            fType: MFT_SEPARATOR,
            ..Default::default()
        };
        // SAFETY: `info` has its size set and no pointers.
        let inserted = unsafe { InsertMenuItemW(menu, position, true, &info) }.is_ok();
        if inserted {
            self.commands.push(Command::None);
        }
        inserted
    }
}
