//! `<ConversionPreset>` elements and the `<Presets>` import/export document.

use fc_core::{ConversionPreset, OutputType, PostConversionAction};
use roxmltree::Node;

use crate::error::Error;
use crate::xml::{self, Writer};

pub(crate) const ELEMENT: &str = "ConversionPreset";

/// Reads one preset element. Input types keep their spelling; lower-casing and
/// compatibility filtering belong to loading settings, not to this.
pub(crate) fn read(node: Node<'_, '_>, default_name: &str) -> Result<ConversionPreset, Error> {
    xml::check_type(node, ELEMENT)?;

    // Attributes come first whatever their position: the output type decides
    // which settings exist.
    let mut preset = ConversionPreset::default();
    preset.set_full_name(xml::attribute(node, "Name").unwrap_or(default_name));
    if let Some(name) = xml::attribute(node, "OutputType") {
        // The original throws while initialising defaults for `None`.
        let output = name
            .parse()
            .ok()
            .filter(|&output| output != OutputType::None)
            .ok_or_else(|| Error::value("OutputType", name))?;
        preset.set_output_type(output);
    }
    if let Some(flag) = xml::attribute(node, "IsDefaultSettings") {
        preset.is_default_settings = xml::parse_bool("IsDefaultSettings", flag)?;
    }

    let mut post_action = None;
    let mut template = None;
    let mut settings = Vec::new();
    for (name, child) in xml::elements(node) {
        match name {
            "InputTypes" => preset.input_types.push(xml::element_text(child)?),
            "InputPostConversionAction" if post_action.is_none() => {
                let text = xml::element_text(child)?;
                let action = PostConversionAction::from_name(&text)
                    .ok_or_else(|| Error::value("InputPostConversionAction", &text))?;
                post_action = Some(action);
            }
            "OutputFileNameTemplate" if template.is_none() => {
                template = Some(xml::element_text(child)?);
            }
            "Settings" => {
                settings.push((xml::attribute(child, "Key"), xml::attribute(child, "Value")));
            }
            _ => {}
        }
    }
    preset.post_action = post_action.unwrap_or_default();
    preset.output_file_name_template = template;

    for setting in settings {
        let (Some(key), Some(value)) = setting else {
            return Err(Error::IncompleteSetting);
        };
        let key = match key {
            "" => return Err(Error::IncompleteSetting),
            // Keys used by old versions.
            "Bitrate" => "AudioBitrate",
            "Encoding" => "AudioEncodingMode",
            key => key,
        };
        // Keys that do not exist for the output type are dropped.
        preset.settings.set(key, value);
    }

    Ok(preset)
}

/// Writes one preset element in the serialiser's member order.
pub(crate) fn write(writer: &mut Writer, preset: &ConversionPreset) -> Result<(), Error> {
    let full_name = preset.full_name();
    let attributes = [
        ("Name", full_name.as_str()),
        ("OutputType", preset.output_type().name()),
        (
            "IsDefaultSettings",
            if preset.is_default_settings {
                "true"
            } else {
                "false"
            },
        ),
    ];
    writer.element(ELEMENT, &attributes, true, |writer| {
        for input in &preset.input_types {
            writer.text("InputTypes", &[], input)?;
        }
        writer.text("InputPostConversionAction", &[], preset.post_action.name())?;
        for (key, value) in preset.settings.iter() {
            writer.element("Settings", &[("Key", key), ("Value", value)], false, |_| {
                Ok(())
            })?;
        }
        if let Some(template) = &preset.output_file_name_template {
            writer.text("OutputFileNameTemplate", &[], template)?;
        }
        Ok(())
    })
}

/// Reads an exported preset file.
///
/// As in the original, imported presets are neither migrated nor normalised:
/// input types are lower-cased and filtered the next time the settings are
/// loaded. A preset without a `Name` gets `default_name`, the localised
/// "New preset".
///
/// # Errors
///
/// When the text is not a well-formed `<Presets>` document or a value has the
/// wrong form.
pub fn read_presets(xml: &str, default_name: &str) -> Result<Vec<ConversionPreset>, Error> {
    let document = xml::parse(xml)?;
    let root = xml::root(&document, "Presets")?;
    xml::elements(root)
        .filter(|&(name, _)| name == ELEMENT)
        .map(|(_, node)| read(node, default_name))
        .collect()
}

/// The contents of an export file holding `presets`, names included in full.
///
/// # Errors
///
/// [`Error::Unwritable`] when a string holds a character XML cannot carry.
pub fn write_presets(presets: &[ConversionPreset]) -> Result<String, Error> {
    let mut writer = Writer::new();
    writer.root("Presets", &[], !presets.is_empty(), |writer| {
        presets.iter().try_for_each(|preset| write(writer, preset))
    })?;
    Ok(writer.finish())
}
