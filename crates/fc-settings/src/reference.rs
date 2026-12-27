//! The Explorer extension's reduced view of the settings file
//! (`ConversionPresetReference.cs`).

use crate::error::Error;
use crate::preset;
use crate::xml;

/// What the context menu needs to know about a preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetReference {
    /// `folder/sub/name`; empty when the preset has no `Name`.
    pub full_name: String,
    /// Exactly as written, without lower-casing or filtering.
    pub input_types: Vec<String>,
}

/// Reads the presets of a settings document the way the Explorer extension
/// does: only names and input types, with no migration or normalisation, and
/// indifferent to values that would make the application reject the file.
///
/// A preset without input types has an empty list (DECISIONS V9).
///
/// # Errors
///
/// When the text is not well-formed XML with a `<Settings>` root.
pub fn preset_references(xml: &str) -> Result<Vec<PresetReference>, Error> {
    let document = xml::parse(xml)?;
    let root = xml::root(&document, "Settings")?;
    xml::elements(root)
        .filter(|&(name, _)| name == preset::ELEMENT)
        .map(|(_, node)| {
            let input_types = xml::elements(node)
                .filter(|&(name, _)| name == "InputTypes")
                .map(|(_, input)| xml::element_text(input))
                .collect::<Result<_, _>>()?;
            Ok(PresetReference {
                full_name: xml::attribute(node, "Name").unwrap_or_default().to_owned(),
                input_types,
            })
        })
        .collect()
}
