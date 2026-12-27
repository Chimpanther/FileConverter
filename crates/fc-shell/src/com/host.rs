//! What the handler asks of the machine it runs on: registry, folders, message
//! boxes and starting the application (`PathHelpers.cs`, `ConvertFiles`,
//! `OpenSettings`).

use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};

use fc_settings::PresetReference;
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::Win32::UI::WindowsAndMessaging::{MB_OK, MessageBoxW};
use windows_core::{HSTRING, PCWSTR, Result};
use windows_registry::{CURRENT_USER, Key, Type};

use crate::command;
use crate::presets;

const SETTINGS_KEY: &str = r"Software\FileConverter";

const EXECUTABLE_PATH_UNKNOWN: &str = "Can't retrieve the file converter executable path. \
     You should try to reinstall the application.";

/// `HKCU\Software\FileConverter` does not exist.
#[derive(Debug)]
pub(super) struct SettingsKeyMissing;

fn settings_key() -> std::result::Result<Key, SettingsKeyMissing> {
    CURRENT_USER
        .open(SETTINGS_KEY)
        .map_err(|_| SettingsKeyMissing)
}

/// `RegistryKey.GetValue(name) as string`.
fn string_value(key: &Key, name: &str) -> Option<String> {
    let value = key.get_value(name).ok()?;
    let text = || {
        let units = value.as_wide();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    };
    match value.ty() {
        Type::String => Some(text()),
        Type::ExpandString => Some(expand(&text())),
        _ => None,
    }
}

fn expand(text: &str) -> String {
    let source = HSTRING::from(text);
    // SAFETY: `source` is NUL terminated; without a destination the needed
    // length is returned.
    let length = unsafe { ExpandEnvironmentStringsW(&source, None) };
    let mut buffer = vec![0; length as usize];
    // SAFETY: as above, with a destination of that length.
    let written = unsafe { ExpandEnvironmentStringsW(&source, Some(&mut buffer)) };
    if written == 0 || written > length {
        return text.to_owned();
    }
    // The count includes the terminator.
    String::from_utf16_lossy(&buffer[..written as usize - 1])
}

/// The `Path` value the installer writes: the full path of `FileConverter.exe`.
fn executable_path() -> std::result::Result<Option<String>, SettingsKeyMissing> {
    Ok(string_value(&settings_key()?, "Path"))
}

pub(super) fn display_preset_icons() -> std::result::Result<bool, SettingsKeyMissing> {
    Ok(string_value(&settings_key()?, "DisplayPresetIcons")
        .is_some_and(|value| presets::display_preset_icons(&value)))
}

/// `%LocalAppData%\FileConverter`, created when missing as the original does.
fn user_data_dir() -> Option<PathBuf> {
    // SAFETY: the folder id is a constant and no token is passed, so the current
    // user is queried. On success the result is a string that we own.
    let path =
        unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: `path` is the NUL-terminated string just returned.
    let base = OsString::from_wide(unsafe { path.as_wide() });
    // SAFETY: it was allocated with the COM task allocator and is not used
    // after this.
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    let directory = PathBuf::from(base).join("FileConverter");
    // The files in it may still be readable if this fails.
    let _ = fs::create_dir_all(&directory);
    Some(directory)
}

pub(super) fn load_presets() -> Option<Vec<PresetReference>> {
    let executable = executable_path().ok().flatten();
    presets::load(user_data_dir().as_deref(), executable.as_deref())
}

/// `MessageBox.Show(text)` of Windows Forms: no title, no icon, owned by the
/// active window.
fn show_message(text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: no preconditions; the result may be null.
    let owner = unsafe { GetActiveWindow() };
    // SAFETY: both strings are NUL terminated and live across the call; the
    // owner is null or a window of this thread.
    unsafe {
        MessageBoxW(
            (!owner.is_invalid()).then_some(owner),
            &text,
            &HSTRING::new(),
            MB_OK,
        )
    };
}

/// The application to start. `Ok(None)` when the user was told why there is
/// none; an error, silently, when the registry key is missing.
fn application() -> Result<Option<PathBuf>> {
    let path = executable_path().map_err(|_| E_FAIL)?;
    let Some(path) = path.filter(|path| !path.is_empty()) else {
        show_message(EXECUTABLE_PATH_UNKNOWN);
        return Ok(None);
    };
    if !Path::new(&path).is_file() {
        show_message(&format!(
            "Can't find the file converter executable ({path}). \
             You should try to reinstall the application."
        ));
        return Ok(None);
    }
    Ok(Some(PathBuf::from(path)))
}

/// `Process.Start` without the shell: the argument string is used verbatim.
fn start(program: &Path, arguments: &[u16]) -> Result<Child> {
    Command::new(program)
        .raw_arg(OsString::from_wide(arguments))
        .spawn()
        .map_err(|_| E_FAIL.into())
}

pub(super) fn open_settings() -> Result<()> {
    let Some(program) = application()? else {
        return Ok(());
    };
    let arguments: Vec<u16> = command::SETTINGS_ARGUMENT.encode_utf16().collect();
    start(&program, &arguments).map(drop)
}

pub(super) fn convert(preset: &str, paths: &[Vec<u16>]) -> Result<()> {
    let Some(program) = application()? else {
        return Ok(());
    };
    if let Some(arguments) = command::inline_arguments(preset, paths) {
        return start(&program, &arguments).map(drop);
    }

    let list = command::create_list(&std::env::temp_dir(), &command::list_contents(paths))
        .map_err(|_| E_FAIL)?;
    let name: Vec<u16> = list.as_os_str().encode_wide().collect();
    let child = start(&program, &command::list_arguments(preset, &name))?;
    delete_after_exit(child, list);
    Ok(())
}

/// Deletes the list file once the application has exited. If Explorer ends
/// first the file stays, as in the original.
fn delete_after_exit(mut child: Child, list: PathBuf) {
    // The waiting thread runs code of this DLL, which therefore must never be
    // unloaded. (The .NET original could not be unloaded either.)
    if !pin() {
        return;
    }
    // If no thread can be started the file stays.
    let _ = std::thread::Builder::new().spawn(move || {
        if child.wait().is_ok() {
            let _ = fs::remove_file(list);
        }
    });
}

static PINNED: AtomicBool = AtomicBool::new(false);

pub(super) fn is_pinned() -> bool {
    PINNED.load(Ordering::SeqCst)
}

/// Keeps this DLL loaded until the process ends.
fn pin() -> bool {
    if is_pinned() {
        return true;
    }
    let mut module = HMODULE::default();
    let address = std::ptr::from_ref(&PINNED).cast::<u16>();
    // SAFETY: with `FROM_ADDRESS` the name argument is an address inside the
    // wanted module, here one of its statics, and is not read as a string;
    // `module` is writable.
    let result = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            PCWSTR(address),
            &mut module,
        )
    };
    PINNED.store(result.is_ok(), Ordering::SeqCst);
    result.is_ok()
}
