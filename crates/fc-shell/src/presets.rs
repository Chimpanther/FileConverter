//! What the menu reads before it is shown
//! (`FileConverterExtension.cs`: `LoadExtensionSettingsIfNecessary`,
//! `DisplayPresetIcons`).

use std::path::Path;

use fc_core::dotnet;
use fc_settings::{PresetReference, preset_references, read_text};

const USER_SETTINGS: &str = "Settings.user.xml";
const DEFAULT_SETTINGS: &str = "Settings.default.xml";

/// The user's presets, or those of `Settings.default.xml` next to the
/// executable when the user's file is missing or unreadable. `None` when
/// neither can be read.
pub fn load(
    user_data_dir: Option<&Path>,
    executable: Option<&str>,
) -> Option<Vec<PresetReference>> {
    let read = |path: &Path| preset_references(&read_text(path).ok()?).ok();
    user_data_dir
        .and_then(|directory| read(&directory.join(USER_SETTINGS)))
        .or_else(|| {
            let executable = executable.filter(|path| !path.is_empty())?;
            read(&Path::new(executable).parent()?.join(DEFAULT_SETTINGS))
        })
}

/// Whether the hidden `DisplayPresetIcons` registry string asks for icons next
/// to the presets (`bool.TryParse`).
pub fn display_preset_icons(value: &str) -> bool {
    let value = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    dotnet::parse_bool(value) == Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(name: &str) -> String {
        format!(
            r#"<Settings SerializationVersion="4"><ConversionPreset Name="{name}" OutputType="Mp3"><InputTypes>wav</InputTypes></ConversionPreset></Settings>"#
        )
    }

    fn names(presets: Option<Vec<PresetReference>>) -> Option<Vec<String>> {
        presets.map(|presets| presets.into_iter().map(|p| p.full_name).collect())
    }

    #[test]
    fn user_file_first_then_the_defaults_beside_the_executable() {
        let directory = tempfile::tempdir().expect("directory");
        let user = directory.path().join("user");
        let application = directory.path().join("app");
        std::fs::create_dir_all(&user).expect("user");
        std::fs::create_dir_all(&application).expect("app");
        let executable = application.join("FileConverter.exe");
        let executable = executable.to_str().expect("UTF-8 path");
        let load = |executable| names(load(Some(&user), executable));

        assert_eq!(load(Some(executable)), None);
        std::fs::write(application.join(DEFAULT_SETTINGS), document("default")).expect("write");
        assert_eq!(load(Some(executable)), Some(vec!["default".into()]));
        assert_eq!(load(None), None);
        assert_eq!(load(Some("")), None);

        std::fs::write(user.join(USER_SETTINGS), "<Settings><broken").expect("write");
        assert_eq!(load(Some(executable)), Some(vec!["default".into()]));
        std::fs::write(user.join(USER_SETTINGS), document("mine")).expect("write");
        assert_eq!(load(Some(executable)), Some(vec!["mine".into()]));
        assert_eq!(load(None), Some(vec!["mine".into()]));
    }

    #[test]
    fn icons_only_for_true() {
        for text in ["true", "True", " TRUE\0", "tRuE\r\n"] {
            assert!(display_preset_icons(text), "{text:?}");
        }
        for text in ["", "1", "yes", "false", "truee"] {
            assert!(!display_preset_icons(text), "{text:?}");
        }
    }
}
