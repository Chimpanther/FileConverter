//! Registration of the Explorer context-menu handler.
//!
//! Writes the native COM registration and removes what `regasm /codebase` left
//! behind for the .NET extension of versions up to 2.2, which a major upgrade
//! does not unregister.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows_registry::{Key, LOCAL_MACHINE};

use crate::admin::is_administrator;

/// The class id of the extension, unchanged since the .NET version.
pub const SHELL_EXTENSION_CLSID: &str = "{AF9B72B5-F4E4-44B0-A3D9-B55B748EFE90}";

const CLASSES: &str = r"SOFTWARE\Classes";
/// `RegAsm` wrote the .NET class name as ProgId and as display name.
const CLASS_NAME: &str = "FileConverterExtension.FileConverterExtension";
const HANDLER_KEY: &str = r"*\shellex\ContextMenuHandlers\FileConverterExtension";
/// Values of `InprocServer32` that only `mscoree.dll` reads.
const MANAGED_VALUES: [&str; 4] = ["Class", "Assembly", "RuntimeVersion", "CodeBase"];

#[derive(Debug, thiserror::Error)]
pub enum RegistrationError {
    #[error("administrator privileges are required")]
    NotElevated,
    #[error("the shell extension {} does not exist", .0.display())]
    MissingExtension(PathBuf),
    #[error("cannot make {} a full path", .path.display())]
    UnusablePath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot update the registry: {0}")]
    Registry(#[from] windows::core::Error),
}

fn check(dll: &Path) -> Result<(), RegistrationError> {
    if !is_administrator() {
        return Err(RegistrationError::NotElevated);
    }
    if !dll.is_file() {
        return Err(RegistrationError::MissingExtension(dll.to_owned()));
    }
    Ok(())
}

fn machine_classes() -> Result<Key, RegistrationError> {
    // This is a 64-bit program, so the 64-bit view.
    Ok(LOCAL_MACHINE.create(CLASSES)?)
}

/// Treats removing something that is not there as done.
fn ignore_missing(result: windows::core::Result<()>) -> windows::core::Result<()> {
    match result {
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        other => other,
    }
}

fn notify_shell() {
    // SAFETY: with `SHCNE_ASSOCCHANGED` both item pointers must be null.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Registers `dll` as the context-menu handler of all files. Requires
/// elevation.
pub fn register_shell_extension(dll: &Path) -> Result<(), RegistrationError> {
    check(dll)?;
    register_in(&machine_classes()?, dll)?;
    notify_shell();
    Ok(())
}

/// Removes the registration, native or left by `RegAsm`. Requires elevation
/// and, like the original, the extension file.
pub fn unregister_shell_extension(dll: &Path) -> Result<(), RegistrationError> {
    check(dll)?;
    unregister_in(&machine_classes()?)?;
    notify_shell();
    Ok(())
}

fn register_in(classes: &Key, dll: &Path) -> Result<(), RegistrationError> {
    // `RegAsm /codebase` recorded a full path. Explorer would look a relative
    // one up in its own search path.
    let dll = std::path::absolute(dll).map_err(|source| RegistrationError::UnusablePath {
        path: dll.to_owned(),
        source,
    })?;

    let class = classes.create(format!(r"CLSID\{SHELL_EXTENSION_CLSID}"))?;
    class.set_string("", CLASS_NAME)?;

    let server = class.create("InprocServer32")?;
    server.set_hstring("", &dll.as_os_str().into())?;
    server.set_string("ThreadingModel", "Apartment")?;

    for value in MANAGED_VALUES {
        ignore_missing(server.remove_value(value))?;
    }
    // `RegAsm` adds one copy of the managed values per assembly version
    // (1.2.1.0 for version 2.2, older ones after upgrades). A native server has
    // no subkeys.
    let versions: Vec<String> = server.keys()?.collect();
    for version in versions {
        ignore_missing(server.remove_tree(&version))?;
    }
    ignore_missing(class.remove_tree("ProgId"))?;
    ignore_missing(class.remove_tree("Implemented Categories"))?;
    ignore_missing(classes.remove_tree(CLASS_NAME))?;

    classes
        .create(HANDLER_KEY)?
        .set_string("", SHELL_EXTENSION_CLSID.to_ascii_lowercase())?;
    Ok(())
}

fn unregister_in(classes: &Key) -> windows::core::Result<()> {
    ignore_missing(classes.remove_tree(HANDLER_KEY))?;
    ignore_missing(classes.remove_tree(format!(r"CLSID\{SHELL_EXTENSION_CLSID}")))?;
    ignore_missing(classes.remove_tree(CLASS_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_key::TestKey;

    const CODEBASE: &str = "file:///C:/Program Files/File Converter/FileConverterExtension.dll";

    /// What `regasm /codebase` and SharpShell wrote for version 2.2.
    fn seed_managed_registration(classes: &Key) {
        classes
            .create(CLASS_NAME)
            .and_then(|key| key.create("CLSID"))
            .and_then(|key| key.set_string("", SHELL_EXTENSION_CLSID))
            .expect("ProgId");
        let class = classes
            .create(format!(r"CLSID\{SHELL_EXTENSION_CLSID}"))
            .expect("CLSID");
        class.set_string("", CLASS_NAME).expect("name");
        let server = class.create("InprocServer32").expect("server");
        let versions = ["1.2.0.0", "1.2.1.0"].map(|name| server.create(name).expect("version"));
        server.set_string("", "mscoree.dll").expect("mscoree");
        server.set_string("ThreadingModel", "Both").expect("model");
        for name in MANAGED_VALUES {
            server.set_string(name, CODEBASE).expect("managed value");
            for version in &versions {
                version.set_string(name, CODEBASE).expect("managed value");
            }
        }
        class
            .create("ProgId")
            .and_then(|key| key.set_string("", CLASS_NAME))
            .expect("ProgId");
        class
            .create(r"Implemented Categories\{62C8FE65-4EBB-45E7-B440-6E39B2CDBF29}")
            .expect("category");
        classes
            .create(HANDLER_KEY)
            .and_then(|key| key.set_string("", SHELL_EXTENSION_CLSID))
            .expect("handler");
    }

    fn subkeys(key: &Key) -> Vec<String> {
        key.keys().expect("subkeys").collect()
    }

    fn assert_native(classes: &Key, dll: &str) {
        let class = classes
            .open(format!(r"CLSID\{SHELL_EXTENSION_CLSID}"))
            .expect("CLSID");
        assert_eq!(subkeys(&class), ["InprocServer32"]);
        let server = class.open("InprocServer32").expect("server");
        assert!(subkeys(&server).is_empty());
        assert_eq!(server.get_string("").expect("dll"), dll);
        assert_eq!(
            server.get_string("ThreadingModel").expect("model"),
            "Apartment"
        );
        let values: Vec<String> = server.values().expect("values").map(|v| v.0).collect();
        assert_eq!(values.len(), 2, "{values:?}");
        assert!(classes.open(CLASS_NAME).is_err(), "ProgId left");
        assert_eq!(
            classes
                .open(HANDLER_KEY)
                .and_then(|key| key.get_string(""))
                .expect("handler"),
            SHELL_EXTENSION_CLSID.to_ascii_lowercase()
        );
    }

    fn assert_absent(classes: &Key) {
        for path in [
            format!(r"CLSID\{SHELL_EXTENSION_CLSID}"),
            HANDLER_KEY.to_owned(),
            CLASS_NAME.to_owned(),
        ] {
            assert!(classes.open(&path).is_err(), "{path}");
        }
    }

    #[test]
    fn clean_registration_round_trip() {
        let classes = TestKey::new("classes-clean");
        let dll = r"C:\Program Files\File Converter é\FileConverterExtension.dll";
        register_in(&classes, Path::new(dll)).expect("register");
        register_in(&classes, Path::new(dll)).expect("register again");
        assert_native(&classes, dll);

        unregister_in(&classes).expect("unregister");
        unregister_in(&classes).expect("unregister again");
        assert_absent(&classes);
    }

    #[test]
    fn replaces_the_managed_registration() {
        let classes = TestKey::new("classes-upgrade");
        seed_managed_registration(&classes);
        register_in(&classes, Path::new(r"C:\fc\ext.dll")).expect("register");
        assert_native(&classes, r"C:\fc\ext.dll");

        seed_managed_registration(&classes);
        unregister_in(&classes).expect("unregister");
        assert_absent(&classes);
    }

    #[test]
    fn a_relative_path_is_stored_as_a_full_path() {
        let classes = TestKey::new("classes-relative");
        register_in(&classes, Path::new("FileConverterExtension.dll")).expect("register");
        let full = std::env::current_dir()
            .expect("current directory")
            .join("FileConverterExtension.dll");
        assert_native(&classes, &full.to_string_lossy());
    }

    #[test]
    fn missing_extension_is_refused() {
        let result = register_shell_extension(Path::new(r"C:\no\such\extension.dll"));
        assert!(
            matches!(
                result,
                Err(RegistrationError::MissingExtension(_) | RegistrationError::NotElevated)
            ),
            "{result:?}"
        );
    }

    /// Writes to `HKLM`: run only in a disposable Wine prefix or a virtual
    /// machine, with `--ignored`.
    #[test]
    #[ignore = "modifies the machine registry"]
    fn machine_registration_round_trip() {
        let dir = crate::test_dir::TestDir::new("register");
        let dll = dir.join("FileConverterExtension.dll");
        std::fs::write(&dll, b"").expect("dll");
        let classes = machine_classes().expect("classes");
        assert!(
            classes
                .open(format!(r"CLSID\{SHELL_EXTENSION_CLSID}"))
                .is_err(),
            "refusing to overwrite an existing registration"
        );
        seed_managed_registration(&classes);

        register_shell_extension(&dll).expect("register");
        assert_native(&classes, &dll.to_string_lossy());
        unregister_shell_extension(&dll).expect("unregister");
        assert_absent(&classes);
    }
}
