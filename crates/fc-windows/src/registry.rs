//! Registry values the application reads.

use fc_core::OfficeApp;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use crate::wide;

const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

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
            // The original throws on a key without a default value: its job
            // fails without looking further, and its settings window cannot be
            // built (DECISIONS V18).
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
