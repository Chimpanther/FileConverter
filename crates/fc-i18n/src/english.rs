//! Text the original hard-codes in English, whatever the application language.
//!
//! Spelling and grammar are the original's.

use std::fmt::Display;

use fc_core::Version;

/// Product name: the Explorer menu entry and the window titles.
pub const APPLICATION_NAME: &str = "File Converter";

/// Title of every window (`ApplicationVersionToApplicationName.cs`).
pub fn window_title(version: Version) -> String {
    format!("{APPLICATION_NAME} v{version}")
}

/// Copyright line of the About tab (`SettingsWindow.xaml`).
pub const COPYRIGHT: &str = "Copyright @ 2026, Adrien Allard. All right reserved.";

/// Strings of the Explorer context menu and its error boxes
/// (`FileConverterExtension.cs`).
pub mod explorer {
    use std::fmt::Display;

    pub const CONFIGURE_PRESETS: &str = "Configure presets...";
    pub const EXECUTABLE_PATH_UNKNOWN: &str = "Can't retrieve the file converter executable path. \
         You should try to reinstall the application.";

    pub fn executable_not_found(path: impl Display) -> String {
        format!(
            "Can't find the file converter executable ({path}). You should try to reinstall the \
             application."
        )
    }
}

/// Validation messages of the preset editor (`PresetNode.cs`).
pub mod validation {
    pub const NAME_EMPTY: &str = "The preset name can't be empty.";
    pub const NAME_CONTAINS_SEMICOLON: &str = "The preset name can't contains the character ';'.";
    pub const NAME_CONTAINS_SLASH: &str = "The preset name can't contains the character '/'.";
    pub const NAME_ALREADY_USED: &str = "The preset name is already used.";

    pub const TEMPLATE_EMPTY_RESULT: &str =
        "The output filename template must produce a non empty result.";
    pub const TEMPLATE_WITHOUT_ROOT: &str = "The output filename template must define a root \
         (for example c:\\, use (p) to use the input file path).";
    pub const FILE_NAME_EMPTY: &str =
        "The output file name must not be empty (use (f) to use the name of the input file).";
    pub const DIRECTORY_NAME_EMPTY: &str = "The output directory name must not be empty \
         (use (d0), (d1), ... to use the name of the parent directories of the input file).";
    pub const TEMPLATE_INVALID: &str = "The output filename template is invalid";

    pub fn file_name_contains(character: char) -> String {
        format!("The output file name must not contains the character '{character}'.")
    }

    pub fn directory_name_contains(character: char) -> String {
        format!("The output directory name must not contains the character '{character}'.")
    }
}

/// Preset import and export dialogs (`SettingsViewModel.cs`).
pub const IMPORT_DIALOG_TITLE: &str = "Import presets";
pub const EXPORT_DIALOG_TITLE: &str = "Export selected preset or folder";
/// Name part of the dialog filter `Preset file (*.xml)|*.xml`.
pub const PRESET_FILE_FILTER_NAME: &str = "Preset file (*.xml)";
pub const PRESET_FILE_FILTER_PATTERN: &str = "*.xml";
pub const IMPORT_FILE_MISSING: &str = "File does not exists.";

/// Labels of the preset editors that have no resource
/// (`ConversionPresetTemplates.xaml`).
pub mod editor {
    pub const WAV_8_BITS: &str = "8-bits";
    pub const WAV_16_BITS: &str = "16-bits";
    pub const WAV_24_BITS: &str = "24-bits";
    pub const WAV_32_BITS: &str = "32-bits";
    pub const MP3_VBR: &str = "VBR";
    pub const MP3_CBR: &str = "CBR";
    pub const CODEC_XVID: &str = "(Xvid)";
    pub const CODEC_MP3: &str = "(Mp3)";
    pub const CODEC_H264: &str = "(H.264)";
    pub const CODEC_AAC: &str = "(AAC)";
    pub const CODEC_THEORA: &str = "(theora)";
    pub const CODEC_VORBIS: &str = "(vorbis)";
    pub const CODEC_VP9: &str = "(vp9)";
    pub const CODEC_OGG_VORBIS: &str = "(Ogg vorbis)";

    /// Value of a bitrate slider (`BitrateToString.cs`, format `0`).
    pub fn bitrate(kilobits_per_second: f64) -> String {
        format!("{} kbit/s", kilobits_per_second.round())
    }
}

/// The exit delay next to its slider (`DoubleToTimeString.cs`, format `0.#`).
///
/// The number is formatted in the application language, hence the separator.
pub fn duration_in_seconds(seconds: f64, decimal_separator: &str) -> String {
    let tenths = (seconds * 10.0).round() / 10.0;
    let number = tenths.to_string().replace('.', decimal_separator);
    let plural = if seconds >= 2.0 { "s" } else { "" };
    format!("{number} second{plural}")
}

/// Title of the error message boxes (`Debug.cs`).
pub const ERROR_BOX_TITLE: &str = "Error";

/// An error message that sets the exit code (`Debug.cs`).
pub fn with_error_code(message: impl Display, code: u32) -> String {
    format!("{message} (code 0x{code:X})")
}

/// The only job error that has no resource (`ConversionJob_ExtractCDA.cs`).
pub const CD_EJECTED: &str = "The CD has been ejected.";

/// Errors of the command line and start-up (`Application.xaml.cs`).
pub const POST_INSTALL_FAILED: &str = "Failed to execute post install initialization.";
pub const INVALID_FORMAT: &str = "Invalid format.";
pub const CANT_LOAD_SETTINGS: &str = "Can't load File Converter settings. The application will \
     now shutdown, if you want to fix the problem yourself please edit or delete the file: \
     C:\\Users\\UserName\\AppData\\Local\\FileConverter\\Settings.user.xml.";
pub const INVALID_INSTALLER_PATH: &str = "Invalid installer path.";

pub fn register_extension_failed(path: impl Display) -> String {
    format!("Failed to register shell extension {path}.")
}

pub fn unregister_extension_failed(path: impl Display) -> String {
    format!("Failed to unregister shell extension {path}.")
}

pub fn cant_read_input_files_list(error: impl Display) -> String {
    format!("Can't read input files list: {error}")
}

pub fn unknown_argument(argument: impl Display) -> String {
    format!("Unknown application argument: '--{argument}'.")
}

pub fn invalid_conversion_preset(name: impl Display) -> String {
    format!("Invalid conversion preset '{name}'.")
}

pub fn installer_not_found(path: impl Display) -> String {
    format!("Can't find upgrade installer ({path}). Try to restart the application.")
}

/// Extension registration (`Helpers.cs`).
pub const REGISTER_NEEDS_ADMINISTRATOR: &str =
    "File Converter needs administrator privileges to register the shell extension.";
pub const UNREGISTER_NEEDS_ADMINISTRATOR: &str =
    "File Converter needs administrator privileges to unregister the shell extension.";

pub fn extension_missing(path: impl Display) -> String {
    format!("Shell extension {path} does not exists.")
}

pub fn extension_failed_to_register(path: impl Display) -> String {
    format!("{path} failed to register.")
}

pub fn extension_failed_to_uninstall(path: impl Display) -> String {
    format!("{path} failed to uninstall.")
}

/// Settings and `Registry.xml` errors (`SettingsService.cs`, `XmlHelpers.cs`,
/// `Registry.cs`).
pub fn cant_load_default_settings(error: impl Display) -> String {
    format!("Fail to load file converter default settings. {error}")
}

pub fn default_settings_missing(path: impl Display) -> String {
    format!(
        "Default settings not found at path {path}. You should try to reinstall the application."
    )
}

/// `type_name` is what .NET prints for the saved type, for example
/// `FileConverter.Settings`.
pub fn cant_save(type_name: &str, error: impl Display) -> String {
    format!(
        "Fail to save asset of type '{type_name}'. The following exception was raised:\n {error}"
    )
}

pub fn cant_convert_registry_value(error: impl Display) -> String {
    format!("Can't convert registry value: {error}.")
}

pub fn cant_save_registry(error: impl Display) -> String {
    format!("Fail to save registry. {error}")
}

pub fn cant_load_registry(error: impl Display) -> String {
    format!("Fail to load registry. {error}")
}

/// Conversion queue errors (`ConversionService.cs`).
pub const JOB_EXECUTION_FAILED: &str = "Fail to execute conversion job.";

pub fn conversion_failure(error: impl Display) -> String {
    format!("Failure during conversion: {error}")
}

/// Update errors (`UpgradeService.cs`).
pub const CHANGE_LOG_FAILED: &str = "Error while retrieving change log.";
pub const UPGRADE_DOWNLOAD_FAILED: &str = "Failed to download the new File Converter upgrade. \
     You should try again or download it manually.";
