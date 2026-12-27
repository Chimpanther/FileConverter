//! The context-menu handler object.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fc_settings::PresetReference;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_POINTER, S_OK};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Registry::HKEY;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, CMINVOKECOMMANDINFO, GCS_UNICODE, GCS_VALIDATEA, GCS_VALIDATEW, IContextMenu,
    IContextMenu_Impl, IShellExtInit, IShellExtInit_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::HMENU;
use windows_core::{HRESULT, PSTR, Ref, Result, implement};

use super::native_menu::{self, Bitmaps, Command};
use super::{ModuleReference, guard, host, selection};
use crate::menu;

#[derive(Default)]
struct State {
    /// The selected paths, UTF-16.
    selection: Arc<[Vec<u16>]>,
    /// Read once per object, like the original.
    presets: Option<Arc<[PresetReference]>>,
    /// What each command offset of the last menu does.
    commands: Vec<Command>,
    /// Alive as long as the menu that shows them may be.
    bitmaps: Option<Bitmaps>,
}

#[implement(IShellExtInit, IContextMenu)]
pub(super) struct ContextMenu {
    state: Mutex<State>,
    _module: ModuleReference,
}

impl ContextMenu {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::default(),
            _module: ModuleReference::new(),
        }
    }

    /// The state. Never held while a message box may run a message loop, which
    /// can call back into this object.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn query(&self, menu: HMENU, position: u32, first: u32, last: u32) -> Result<u32> {
        let mut state = self.state();
        state.commands.clear();

        let extensions = menu::selected_extensions(
            state
                .selection
                .iter()
                .map(|path| String::from_utf16_lossy(path)),
        );
        if state.presets.is_none() {
            state.presets = host::load_presets().map(Arc::from);
        }
        let Some(presets) = state.presets.clone() else {
            return Err(E_FAIL.into());
        };
        let Some(items) = menu::build(&presets, &extensions) else {
            return Ok(0);
        };

        // Fails, and shows nothing, when the registry key is missing.
        let preset_icons = host::display_preset_icons().map_err(|_| E_FAIL)?;
        let bitmaps = state.bitmaps.get_or_insert_with(Bitmaps::load);
        let commands = native_menu::Builder::new(bitmaps, preset_icons, first, last)
            .insert(menu, position, &items);
        state.commands = commands;
        Ok(u32::try_from(state.commands.len()).unwrap_or(0))
    }

    fn invoke(&self, offset: usize) -> Result<()> {
        let (command, selection) = {
            let state = self.state();
            let command = state.commands.get(offset).ok_or(E_FAIL)?.clone();
            (command, Arc::clone(&state.selection))
        };
        match command {
            // A folder, a separator, the root or a disabled preset.
            Command::None => Ok(()),
            Command::Settings => host::open_settings(),
            Command::Convert(preset) => host::convert(&preset, &selection),
        }
    }
}

impl IShellExtInit_Impl for ContextMenu_Impl {
    fn Initialize(
        &self,
        _folder: *const ITEMIDLIST,
        data: Ref<IDataObject>,
        _key: HKEY,
    ) -> Result<()> {
        guard(|| {
            if let Some(data) = data.as_ref() {
                let selection = selection::read(data)?;
                self.state().selection = selection.into();
            }
            Ok(())
        })
    }
}

impl IContextMenu_Impl for ContextMenu_Impl {
    fn QueryContextMenu(
        &self,
        menu: HMENU,
        position: u32,
        first: u32,
        last: u32,
        flags: u32,
    ) -> HRESULT {
        let count = guard(|| {
            if flags & CMF_DEFAULTONLY != 0 {
                return Ok(0);
            }
            self.query(menu, position, first, last)
        });
        match count {
            // A success code carries the number of command ids used.
            Ok(count) => HRESULT(i32::try_from(count).unwrap_or(S_OK.0)),
            Err(error) => error.code(),
        }
    }

    fn InvokeCommand(&self, info: *const CMINVOKECOMMANDINFO) -> Result<()> {
        guard(|| {
            // SAFETY: the shell passes null or a `CMINVOKECOMMANDINFO`, or the
            // longer `CMINVOKECOMMANDINFOEX` that starts with it, which stays
            // valid during this call.
            let info = unsafe { info.as_ref() }.ok_or(E_INVALIDARG)?;
            let verb = info.lpVerb.0.addr();
            // Above 16 bits it is a verb string. No item has a named verb.
            if verb > usize::from(u16::MAX) {
                return Err(E_FAIL.into());
            }
            self.invoke(verb)
        })
    }

    /// Only the root item answers, with an empty help text and verb.
    fn GetCommandString(
        &self,
        offset: usize,
        kind: u32,
        _reserved: *const u32,
        buffer: PSTR,
        length: u32,
    ) -> Result<()> {
        guard(|| {
            if offset != 0 {
                return Err(E_FAIL.into());
            }
            if kind == GCS_VALIDATEA || kind == GCS_VALIDATEW {
                return Ok(());
            }
            if buffer.is_null() || length == 0 {
                return Err(E_POINTER.into());
            }
            if kind & GCS_UNICODE != 0 {
                // SAFETY: for a Unicode request `buffer` holds `length`, at
                // least one, UTF-16 units. `PSTR` promises only byte alignment,
                // hence the unaligned write.
                unsafe { buffer.0.cast::<u16>().write_unaligned(0) };
            } else {
                // SAFETY: `buffer` is not null and holds at least one byte.
                unsafe { buffer.0.write(0) };
            }
            Ok(())
        })
    }
}
