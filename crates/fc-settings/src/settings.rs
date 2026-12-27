//! The `<Settings>` document.

use fc_core::{HardwareAcceleration, Settings};

use crate::culture;
use crate::error::Error;
use crate::preset;
use crate::xml::{self, Writer};

/// What loading takes from the running system.
#[derive(Debug, Clone, Copy)]
pub struct LoadContext<'a> {
    /// The operating system's UI culture, such as `nb-NO`.
    pub ui_culture: &'a str,
    /// Cultures with translations, in the order .NET enumerates them.
    pub supported_cultures: &'a [&'a str],
    /// The localised `DefaultPresetName` of a culture, used for a preset
    /// without a `Name`.
    pub default_preset_name: fn(culture: &str) -> &'static str,
}

impl<'a> LoadContext<'a> {
    /// A context whose unnamed presets get the English name.
    pub fn new(ui_culture: &'a str, supported_cultures: &'a [&'a str]) -> Self {
        Self {
            ui_culture,
            supported_cultures,
            default_preset_name: |_| "New preset",
        }
    }
}

/// Reads a settings document and applies the normalisation the original runs
/// after deserialising: the exit delay is clamped, input types are lower-cased
/// and filtered, and a missing language is detected. Migration is separate
/// ([`Settings::migrate`]).
///
/// A document without presets is accepted, although the original cannot load it
/// (DECISIONS V10).
///
/// # Errors
///
/// When the text is not a well-formed `<Settings>` document or any value has the
/// wrong form; the original rejects the whole file in both cases.
pub fn read_settings(xml: &str, context: &LoadContext<'_>) -> Result<Settings, Error> {
    let document = xml::parse(xml)?;
    let root = xml::root(&document, "Settings")?;
    xml::check_type(root, "Settings")?;

    let mut settings = Settings::default();
    if let Some(version) = xml::attribute(root, "SerializationVersion") {
        settings.serialization_version = xml::parse_int("SerializationVersion", version)?;
    }

    // For a scalar element only the first occurrence counts.
    let mut seen = Vec::new();
    for (name, node) in xml::elements(root) {
        if name == preset::ELEMENT {
            let culture = settings.language.as_deref().unwrap_or(context.ui_culture);
            let default_name = (context.default_preset_name)(culture);
            settings.presets.push(preset::read(node, default_name)?);
            continue;
        }
        if seen.contains(&name) {
            continue;
        }

        let text = || xml::element_text(node);
        match name {
            "ApplicationLanguageName" => {
                let language = text()?;
                if !language.is_empty() {
                    let canonical = culture::canonical_name(&language)
                        .ok_or_else(|| Error::value("ApplicationLanguageName", &language))?;
                    settings.language = Some(canonical);
                }
            }
            "ExitApplicationWhenConversionsFinished" => {
                settings.exit_when_conversions_finished =
                    xml::parse_bool("ExitApplicationWhenConversionsFinished", &text()?)?;
            }
            "DurationBetweenEndOfConversionsAndApplicationExit" => {
                settings.exit_delay_seconds = xml::parse_float(
                    "DurationBetweenEndOfConversionsAndApplicationExit",
                    &text()?,
                )?;
            }
            "MaximumNumberOfSimultaneousConversions" => {
                settings.max_simultaneous_conversions =
                    xml::parse_int("MaximumNumberOfSimultaneousConversions", &text()?)?;
            }
            "CheckUpgradeAtStartup" => {
                settings.check_upgrade_at_startup =
                    xml::parse_bool("CheckUpgradeAtStartup", &text()?)?;
            }
            "CopyFilesInClipboardAfterConversion" => {
                settings.copy_files_to_clipboard =
                    xml::parse_bool("CopyFilesInClipboardAfterConversion", &text()?)?;
            }
            "HardwareAccelerationMode" => {
                let mode = text()?;
                settings.hardware_acceleration = HardwareAcceleration::from_name(&mode)
                    .ok_or_else(|| Error::value("HardwareAccelerationMode", &mode))?;
            }
            _ => continue,
        }
        seen.push(name);
    }

    settings.finish_load(context.ui_culture, context.supported_cultures);
    Ok(settings)
}

/// The bytes the original writes for `settings`.
///
/// # Errors
///
/// [`Error::Unwritable`] when a string holds a character XML cannot carry.
pub fn write_settings(settings: &Settings) -> Result<String, Error> {
    fn flag(value: bool) -> &'static str {
        if value { "true" } else { "false" }
    }

    let version = settings.serialization_version.to_string();
    let mut writer = Writer::new();
    writer.root(
        "Settings",
        &[("SerializationVersion", &version)],
        true,
        |writer| {
            writer.text(
                "ApplicationLanguageName",
                &[],
                settings.language.as_deref().unwrap_or_default(),
            )?;
            writer.text(
                "ExitApplicationWhenConversionsFinished",
                &[],
                flag(settings.exit_when_conversions_finished),
            )?;
            writer.text(
                "DurationBetweenEndOfConversionsAndApplicationExit",
                &[],
                &xml::format_float(settings.exit_delay_seconds),
            )?;
            writer.text(
                "MaximumNumberOfSimultaneousConversions",
                &[],
                &settings.max_simultaneous_conversions.to_string(),
            )?;
            for conversion_preset in &settings.presets {
                preset::write(writer, conversion_preset)?;
            }
            writer.text(
                "CheckUpgradeAtStartup",
                &[],
                flag(settings.check_upgrade_at_startup),
            )?;
            writer.text(
                "CopyFilesInClipboardAfterConversion",
                &[],
                flag(settings.copy_files_to_clipboard),
            )?;
            writer.text(
                "HardwareAccelerationMode",
                &[],
                settings.hardware_acceleration.name(),
            )
        },
    )?;
    Ok(writer.finish())
}
