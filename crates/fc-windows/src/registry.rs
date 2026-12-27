//! Registry values the application reads.

use fc_core::OfficeApp;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::HSTRING;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use crate::wide;

const SETTINGS_KEY: &str = r"Software\FileConverter";
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

/// `HKCU\Software\FileConverter` does not exist: the application is not
/// installed for this user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Can't retrieve file converter registry entry.")]
pub struct SettingsKeyMissing;

/// `RegistryKey.GetValue(name) as string`: `None` for a missing value or one of
/// another type; `REG_EXPAND_SZ` is expanded.
fn string_value(key: &Key, name: &str) -> Option<String> {
    let value = key.get_value(name).ok()?;
    match value.ty() {
        Type::String => Some(wide::until_nul(value.as_wide())),
        Type::ExpandString => Some(expand(&wide::until_nul(value.as_wide()))),
        _ => None,
    }
}

fn expand(text: &str) -> String {
    let source = HSTRING::from(text);
    // SAFETY: `source` is NUL terminated; no destination asks for the length.
    let length = unsafe { ExpandEnvironmentStringsW(&source, None) };
    let mut buffer = vec![0; length as usize];
    // SAFETY: as above, with a buffer of the length just returned.
    let written = unsafe { ExpandEnvironmentStringsW(&source, Some(&mut buffer)) };
    if written == 0 || written > length {
        return text.to_owned();
    }
    wide::until_nul(&buffer)
}

fn settings_value(user: &Key, name: &str) -> Result<Option<String>, SettingsKeyMissing> {
    let key = user.open(SETTINGS_KEY).map_err(|_| SettingsKeyMissing)?;
    Ok(string_value(&key, name))
}

/// The `Path` value the installer writes: the full path of `FileConverter.exe`,
/// next to which the default settings live.
pub fn app_path() -> Result<Option<String>, SettingsKeyMissing> {
    settings_value(CURRENT_USER, "Path")
}

/// The hidden `DisplayPresetIcons` value: true only for a string that
/// `bool.TryParse` reads as true.
pub fn display_preset_icons() -> Result<bool, SettingsKeyMissing> {
    display_preset_icons_in(CURRENT_USER)
}

fn display_preset_icons_in(user: &Key) -> Result<bool, SettingsKeyMissing> {
    let value = settings_value(user, "DisplayPresetIcons")?;
    Ok(value.is_some_and(|value| {
        value
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .eq_ignore_ascii_case("true")
    }))
}

pub(crate) fn office_available(app: OfficeApp) -> bool {
    office_available_in(CURRENT_USER, LOCAL_MACHINE, app)
}

/// Looks for the default value of the application's `App Paths` key, for the
/// user and then for the machine.
fn office_available_in(user: &Key, machine: &Key, app: OfficeApp) -> bool {
    let executable = match app {
        OfficeApp::Word => "winword.exe",
        OfficeApp::Excel => "excel.exe",
        OfficeApp::PowerPoint => "powerpnt.exe",
    };
    let path = format!(r"{APP_PATHS}\{executable}");
    for root in [user, machine] {
        let Ok(key) = root.open(&path) else {
            continue;
        };
        match key.get_value("") {
            // The original crashes on a key without a default value, and the
            // job fails without looking further.
            Err(_) => return false,
            // An empty string moves on to the next hive; any other data counts.
            Ok(value) => {
                let is_text = matches!(value.ty(), Type::String | Type::ExpandString);
                if !is_text || !wide::until_nul(value.as_wide()).is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_key::TestKey;

    #[test]
    fn settings_values() {
        let user = TestKey::new("settings");
        assert_eq!(settings_value(&user, "Path"), Err(SettingsKeyMissing));
        assert_eq!(display_preset_icons_in(&user), Err(SettingsKeyMissing));

        let key = user.create(SETTINGS_KEY).expect("key");
        assert_eq!(settings_value(&user, "Path"), Ok(None));
        assert_eq!(display_preset_icons_in(&user), Ok(false));

        key.set_string("Path", r"C:\Prog é\FileConverter.exe")
            .expect("set");
        assert_eq!(
            settings_value(&user, "Path"),
            Ok(Some(r"C:\Prog é\FileConverter.exe".into()))
        );
        key.set_expand_string("Path", r"%SystemRoot%\x.exe")
            .expect("set");
        let expanded = settings_value(&user, "Path").expect("key").expect("value");
        assert!(
            expanded.ends_with(r"\x.exe") && !expanded.contains('%'),
            "{expanded}"
        );

        for (text, expected) in [
            ("True", true),
            (" tRUE ", true),
            ("False", false),
            ("1", false),
            ("", false),
        ] {
            key.set_string("DisplayPresetIcons", text).expect("set");
            assert_eq!(display_preset_icons_in(&user), Ok(expected), "{text:?}");
        }
        key.set_u32("DisplayPresetIcons", 1).expect("set");
        assert_eq!(display_preset_icons_in(&user), Ok(false));
    }

    #[test]
    fn office_is_found_for_the_user_then_the_machine() {
        let user = TestKey::new("office-user");
        let machine = TestKey::new("office-machine");
        let available = || office_available_in(&user, &machine, OfficeApp::Word);
        let path = format!(r"{APP_PATHS}\winword.exe");
        assert!(!available());

        let in_machine = machine.create(&path).expect("key");
        assert!(!available(), "no default value");
        in_machine
            .set_string("", r"C:\Office\WINWORD.EXE")
            .expect("set");
        assert!(available());
        assert!(!office_available_in(&user, &machine, OfficeApp::Excel));

        // A user key that is empty defers to the machine.
        let in_user = user.create(&path).expect("key");
        in_user.set_string("", "").expect("set");
        assert!(available());
        // One without a default value fails, as the original does.
        in_user.remove_value("").expect("remove");
        in_user.set_string("Path", r"C:\Office").expect("set");
        assert!(!available());
        in_user.set_string("", r"D:\WINWORD.EXE").expect("set");
        in_machine.set_string("", "").expect("set");
        assert!(available());
    }
}
