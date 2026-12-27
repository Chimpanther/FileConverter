//! Loading settings the way the original starts up (`SettingsService.cs`).

use std::error::Error as _;
use std::path::PathBuf;

use fc_core::{ConversionPreset, Settings};
use fc_i18n::{Key, LANGUAGE_NAMES, Strings, english};
use fc_settings::{LoadContext, LoadError, SettingsStore, read_settings, read_text};

/// An error with its causes, on one line.
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The localised name of presets that have none.
pub fn default_preset_name(culture: &str) -> &'static str {
    Strings::for_culture(culture).get(Key::DefaultPresetName)
}

/// What loading takes from the running system.
pub fn load_context(ui_culture: &str) -> LoadContext<'_> {
    LoadContext {
        default_preset_name,
        ..LoadContext::new(ui_culture, &LANGUAGE_NAMES)
    }
}

/// The type name .NET prints in the "Fail to save" message.
const SETTINGS_TYPE: &str = "FileConverter.Settings";
pub const PRESET_LIST_TYPE: &str =
    "System.Collections.Generic.List`1[FileConverter.ConversionPreset]";

/// Loads the user's settings, asking whether to delete an unreadable file.
/// `None` means the application has no settings and every problem has been
/// passed to `report`.
pub fn load_settings(
    store: &SettingsStore,
    context: &LoadContext<'_>,
    mut delete_corrupt: impl FnMut() -> bool,
    mut report: impl FnMut(String),
) -> Option<Settings> {
    loop {
        match store.load(context) {
            Ok(settings) => return Some(settings),
            Err(LoadError::CorruptUserSettings(_)) => {
                if !delete_corrupt() {
                    return None;
                }
                if let Err(error) = store.delete_user_settings() {
                    report(chain(&error));
                    return None;
                }
            }
            // The original reports the failed save and keeps the settings.
            Err(LoadError::Save(error)) => {
                report(english::cant_save(SETTINGS_TYPE, chain(&error)));
                let mut settings = read_text(&store.user_settings_path())
                    .and_then(|text| read_settings(&text, context))
                    .ok()?;
                settings.migrate();
                return Some(settings);
            }
            Err(error) => {
                report(load_failure(&error));
                return None;
            }
        }
    }
}

fn load_failure(error: &LoadError) -> String {
    match error {
        LoadError::MissingDefaultSettings { path } => {
            english::default_settings_missing(path.display())
        }
        LoadError::InvalidDefaultSettings(cause) => {
            english::cant_load_default_settings(chain(cause))
        }
        _ => chain(error),
    }
}

/// `--post-install-init`. Returns `false` where the original also reports that
/// the initialisation failed.
pub fn post_install(
    store: &SettingsStore,
    context: &LoadContext<'_>,
    mut report: impl FnMut(String),
) -> bool {
    match store.post_install(context) {
        Ok(()) => true,
        Err(LoadError::Save(error)) => {
            // The original ignores a serialisation failure, but copying the
            // file failing was fatal.
            let fatal = error
                .source()
                .is_some_and(|cause| cause.is::<std::io::Error>());
            report(english::cant_save(SETTINGS_TYPE, chain(&error)));
            !fatal
        }
        Err(error) => {
            report(load_failure(&error));
            false
        }
    }
}

/// Writes an export file, returning the original's message on failure.
pub fn export_presets(path: &std::path::Path, presets: &[ConversionPreset]) -> Result<(), String> {
    fc_settings::export_presets(path, presets)
        .map_err(|error| english::cant_save(PRESET_LIST_TYPE, chain(&error)))
}

/// The export dialog's file name with `.xml` appended unless the extension is
/// exactly that.
pub fn export_path(chosen: PathBuf) -> PathBuf {
    let text = chosen.to_string_lossy();
    if fc_core::winpath::extension(&text) == ".xml" {
        return chosen;
    }
    let mut name = chosen.into_os_string();
    name.push(".xml");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fc_core::OutputType;

    use super::*;

    struct Directory(PathBuf);

    impl Directory {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("fc-app-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("app")).expect("temporary folder");
            fs::create_dir_all(path.join("user")).expect("temporary folder");
            Self(path)
        }

        fn store(&self) -> SettingsStore {
            SettingsStore::new(self.0.join("user"), self.0.join("app"))
        }

        fn write_defaults(&self) {
            let mut settings = Settings::default();
            settings
                .presets
                .push(ConversionPreset::new("a", OutputType::Mp3, &["wav"]));
            let xml = fc_settings::write_settings(&settings).expect("serialisable");
            fs::write(self.store().default_settings_path(), xml).expect("writable");
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn answering_yes_deletes_the_corrupt_file_and_loads_the_defaults() {
        let directory = Directory::new("yes");
        directory.write_defaults();
        let store = directory.store();
        fs::write(store.user_settings_path(), "<broken").expect("writable");
        let mut asked = 0;
        let settings = load_settings(
            &store,
            &load_context("nb-NO"),
            || {
                asked += 1;
                true
            },
            |message| panic!("{message}"),
        );
        assert_eq!(asked, 1);
        assert_eq!(settings.expect("defaults").presets.len(), 1);
        assert!(!store.user_settings_path().exists());
    }

    #[test]
    fn answering_no_leaves_the_file_and_gives_no_settings() {
        let directory = Directory::new("no");
        directory.write_defaults();
        let store = directory.store();
        fs::write(store.user_settings_path(), "<broken").expect("writable");
        let settings = load_settings(&store, &load_context("en"), || false, |m| panic!("{m}"));
        assert_eq!(settings, None);
        assert!(store.user_settings_path().exists());
    }

    #[test]
    fn missing_defaults_are_reported() {
        let directory = Directory::new("missing");
        let store = directory.store();
        let mut messages = Vec::new();
        let settings = load_settings(
            &store,
            &load_context("en"),
            || panic!("nothing to ask"),
            |message| messages.push(message),
        );
        assert_eq!(settings, None);
        assert!(messages[0].starts_with("Default settings not found at path "));
        assert!(!post_install(&store, &load_context("en"), |_| {}));
    }

    #[test]
    fn post_install_writes_the_user_file() {
        let directory = Directory::new("post");
        directory.write_defaults();
        let store = directory.store();
        assert!(post_install(&store, &load_context("en"), |m| panic!("{m}")));
        assert!(store.user_settings_path().is_file());
    }

    #[test]
    fn export_names_end_in_lower_case_xml() {
        for (chosen, expected) in [
            ("C:\\a\\presets", "C:\\a\\presets.xml"),
            ("C:\\a\\presets.XML", "C:\\a\\presets.XML.xml"),
            ("C:\\a\\presets.xml", "C:\\a\\presets.xml"),
            ("C:\\a.xml\\b", "C:\\a.xml\\b.xml"),
        ] {
            assert_eq!(export_path(chosen.into()), PathBuf::from(expected));
        }
    }
}
