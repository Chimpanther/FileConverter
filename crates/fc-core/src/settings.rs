//! Application settings (`Settings.cs` and `SettingsService*.cs`).

use crate::preset::{ConversionPreset, HardwareAcceleration, keys};

/// Current settings schema version.
pub const SERIALIZATION_VERSION: i32 = 4;

/// Persisted application settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub serialization_version: i32,
    /// Culture name such as `en` or `nb-NO`; `None` until detected.
    pub language: Option<String>,
    pub exit_when_conversions_finished: bool,
    /// Seconds before auto exit, clamped to 0..=10 on load.
    pub exit_delay_seconds: f32,
    /// `0` or less means half the logical processors.
    pub max_simultaneous_conversions: i32,
    pub presets: Vec<ConversionPreset>,
    pub check_upgrade_at_startup: bool,
    pub copy_files_to_clipboard: bool,
    pub hardware_acceleration: HardwareAcceleration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            serialization_version: SERIALIZATION_VERSION,
            language: None,
            exit_when_conversions_finished: false,
            exit_delay_seconds: 3.0,
            max_simultaneous_conversions: 0,
            presets: Vec::new(),
            check_upgrade_at_startup: true,
            copy_files_to_clipboard: false,
            hardware_acceleration: HardwareAcceleration::Off,
        }
    }
}

impl Settings {
    /// The first preset with exactly this full name.
    pub fn preset(&self, full_name: &str) -> Option<&ConversionPreset> {
        self.presets
            .iter()
            .find(|preset| preset.full_name() == full_name)
    }

    /// Appends the presets of `other` whose full name is not already present.
    /// Scalar settings are not merged.
    pub fn merge(&mut self, other: Settings) {
        for preset in other.presets {
            if self.preset(&preset.full_name()).is_none() {
                self.presets.push(preset);
            }
        }
    }

    /// Normalisation applied after reading a settings file.
    pub fn finish_load(&mut self, ui_culture: &str, supported_cultures: &[&str]) {
        // Written this way so that NaN survives, as with .NET Math.Min/Max.
        if self.exit_delay_seconds > 10.0 {
            self.exit_delay_seconds = 10.0;
        } else if self.exit_delay_seconds < 0.0 {
            self.exit_delay_seconds = 0.0;
        }

        for preset in &mut self.presets {
            preset.normalize_input_types();
        }

        if self.language.is_none() {
            self.language = Some(detect_language(ui_culture, supported_cultures).to_owned());
        }
    }

    /// Upgrades presets written by older versions and stamps the current
    /// version. Returns `true` when the file needs to be saved again.
    pub fn migrate(&mut self) -> bool {
        let version = self.serialization_version;
        if version == SERIALIZATION_VERSION {
            return false;
        }

        for preset in &mut self.presets {
            if version <= 2 {
                let renamed = match preset.settings.get(keys::VIDEO_ENCODING_SPEED) {
                    Some("Ultra Fast") => Some("UltraFast"),
                    Some("Super Fast") => Some("SuperFast"),
                    Some("Very Fast") => Some("VeryFast"),
                    Some("Very Slow") => Some("VerySlow"),
                    _ => None,
                };
                if let Some(speed) = renamed {
                    preset.settings.set(keys::VIDEO_ENCODING_SPEED, speed);
                }
            }

            if version <= 3 {
                for key in [keys::IMAGE_SCALE, keys::VIDEO_SCALE] {
                    if let Some(scale) = preset.settings.get(key) {
                        let repaired = scale.replace(',', ".");
                        preset.settings.set(key, repaired);
                    }
                }
            }
        }

        self.serialization_version = SERIALIZATION_VERSION;
        true
    }

    /// The post-installation merge: keep the user's own presets, replace the
    /// shipped ones with the current `defaults`.
    pub fn post_install(user: Option<Settings>, defaults: Settings) -> Settings {
        match user {
            None => defaults,
            Some(mut user) => {
                user.migrate();
                user.presets.retain(|preset| !preset.is_default_settings);
                user.merge(defaults);
                user
            }
        }
    }
}

/// Exact match of the UI culture, else its direct parent, else `en`.
///
/// The parent of `fr-CA` is `fr`, so it does not match the shipped `fr-FR`.
pub fn detect_language<'a>(ui_culture: &str, supported_cultures: &[&'a str]) -> &'a str {
    let parent = parent_culture(ui_culture);
    supported_cultures
        .iter()
        .find(|culture| culture.eq_ignore_ascii_case(ui_culture))
        .or_else(|| {
            supported_cultures
                .iter()
                .find(|culture| culture.eq_ignore_ascii_case(parent))
        })
        .copied()
        .unwrap_or("en")
}

/// Parent culture name following the .NET hierarchy.
pub fn parent_culture(culture: &str) -> &str {
    let lower = culture.to_ascii_lowercase();
    match lower.as_str() {
        // Chinese regions roll up to the script neutral cultures.
        "zh-cn" | "zh-sg" => "zh-Hans",
        "zh-tw" | "zh-hk" | "zh-mo" => "zh-Hant",
        _ => culture.rsplit_once('-').map_or("", |(parent, _)| parent),
    }
}
