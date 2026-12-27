//! The "Input formats" tree of the settings window (`InputExtension.cs` and
//! `InputExtensionCategory.cs`).

use fc_core::category::COMPATIBLE_INPUT_EXTENSIONS;
use fc_core::{ConversionPreset, InputCategory, OutputType};

/// A category and its extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub category: InputCategory,
    pub extensions: Vec<&'static str>,
}

/// The tri-state of a category's check box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Unchecked,
    Checked,
    Mixed,
}

/// The categories in order of first appearance that can produce `output`.
pub fn groups(output: OutputType) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for extension in COMPATIBLE_INPUT_EXTENSIONS {
        let category = InputCategory::of(extension);
        match groups.iter_mut().find(|group| group.category == category) {
            Some(group) => group.extensions.push(extension),
            None => groups.push(Group {
                category,
                extensions: vec![extension],
            }),
        }
    }
    groups.retain(|group| group.category.accepts(output));
    groups
}

pub fn is_checked(preset: &ConversionPreset, extension: &str) -> bool {
    preset.input_types.iter().any(|input| input == extension)
}

/// Adds an extension at the end, or removes its first occurrence.
pub fn set_checked(preset: &mut ConversionPreset, extension: &str, checked: bool) {
    let position = preset
        .input_types
        .iter()
        .position(|input| input == extension);
    match (checked, position) {
        (true, None) => preset.input_types.push(extension.to_owned()),
        (false, Some(position)) => {
            preset.input_types.remove(position);
        }
        _ => {}
    }
}

pub fn category_state(preset: &ConversionPreset, group: &Group) -> CheckState {
    let checked = group
        .extensions
        .iter()
        .filter(|extension| is_checked(preset, extension))
        .count();
    match checked {
        0 => CheckState::Unchecked,
        n if n == group.extensions.len() => CheckState::Checked,
        _ => CheckState::Mixed,
    }
}

/// A click: an unchecked category is checked entirely, anything else is
/// cleared.
pub fn toggle_category(preset: &mut ConversionPreset, group: &Group) {
    let check = category_state(preset, group) == CheckState::Unchecked;
    for extension in &group.extensions {
        set_checked(preset, extension, check);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_follow_the_output_type() {
        let names = |output| -> Vec<_> {
            groups(output)
                .into_iter()
                .map(|group| (group.category.name(), group.extensions.len()))
                .collect()
        };
        assert_eq!(names(OutputType::Mp3), [("Video", 17), ("Audio", 13)]);
        assert_eq!(names(OutputType::Pdf), [("Image", 21), ("Document", 10)]);
        assert_eq!(
            names(OutputType::Gif),
            [("Video", 17), ("Image", 21), ("Animated Image", 1)]
        );
        assert!(
            groups(OutputType::Png)
                .iter()
                .all(|group| !group.extensions.contains(&"xcf"))
        );
    }

    #[test]
    fn a_category_toggles_between_all_and_none() {
        let mut preset = ConversionPreset::new("x", OutputType::Png, &["xcf", "gif"]);
        let image = &groups(OutputType::Png)[0];
        assert_eq!(category_state(&preset, image), CheckState::Unchecked);
        set_checked(&mut preset, "png", true);
        set_checked(&mut preset, "png", true);
        assert_eq!(category_state(&preset, image), CheckState::Mixed);
        toggle_category(&mut preset, image);
        assert_eq!(preset.input_types, ["xcf", "gif"]);
        toggle_category(&mut preset, image);
        assert_eq!(category_state(&preset, image), CheckState::Checked);
        toggle_category(&mut preset, image);
        assert_eq!(preset.input_types, ["xcf", "gif"]);
    }
}
