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

/// Which categories of the tree are collapsed.
///
/// All of them start expanded (the `TreeViewItem` style of
/// `SettingsWindow.xaml`). The original builds the items anew, expanded again,
/// whenever another node is selected or the output type of the preset changes:
/// `SettingsViewModel` then returns a new `InputCategories` sequence.
#[derive(Debug, Clone)]
pub struct Expansion<N> {
    shown: Option<(N, OutputType)>,
    collapsed: Vec<InputCategory>,
}

impl<N> Default for Expansion<N> {
    fn default() -> Self {
        Self {
            shown: None,
            collapsed: Vec::new(),
        }
    }
}

impl<N: PartialEq> Expansion<N> {
    /// Call before drawing, with the preset on show and its output type.
    pub fn show(&mut self, preset: Option<(N, OutputType)>) {
        if self.shown != preset {
            self.shown = preset;
            self.expand_all();
        }
    }

    pub fn expand_all(&mut self) {
        self.collapsed.clear();
    }

    pub fn is_expanded(&self, category: InputCategory) -> bool {
        !self.collapsed.contains(&category)
    }

    pub fn set_expanded(&mut self, category: InputCategory, expanded: bool) {
        self.collapsed.retain(|&other| other != category);
        if !expanded {
            self.collapsed.push(category);
        }
    }
}

/// A visible row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Category(Group),
    Extension(&'static str),
}

/// The rows of [`groups`], without the extensions of collapsed categories.
pub fn rows<N: PartialEq>(output: OutputType, expansion: &Expansion<N>) -> Vec<Row> {
    let mut rows = Vec::new();
    for group in groups(output) {
        let extensions = if expansion.is_expanded(group.category) {
            group.extensions.clone()
        } else {
            Vec::new()
        };
        rows.push(Row::Category(group));
        rows.extend(extensions.into_iter().map(Row::Extension));
    }
    rows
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

    fn count<N: PartialEq>(output: OutputType, expansion: &Expansion<N>) -> usize {
        rows(output, expansion).len()
    }

    #[test]
    fn categories_start_expanded_and_collapse_one_by_one() {
        let mut expansion = Expansion::default();
        expansion.show(Some((1, OutputType::Mp3)));
        // Two categories with 17 and 13 extensions.
        assert_eq!(count(OutputType::Mp3, &expansion), 32);

        expansion.set_expanded(InputCategory::Video, false);
        expansion.set_expanded(InputCategory::Video, false);
        assert!(!expansion.is_expanded(InputCategory::Video));
        let shown = rows(OutputType::Mp3, &expansion);
        assert_eq!(shown.len(), 15);
        assert!(matches!(&shown[0], Row::Category(g) if g.category == InputCategory::Video));
        // The collapsed category still stands for all of its extensions.
        assert!(matches!(&shown[0], Row::Category(g) if g.extensions.len() == 17));
        assert!(matches!(&shown[1], Row::Category(g) if g.category == InputCategory::Audio));

        expansion.set_expanded(InputCategory::Video, true);
        assert_eq!(count(OutputType::Mp3, &expansion), 32);
    }

    #[test]
    fn another_preset_or_output_type_expands_everything_again() {
        let mut expansion = Expansion::default();
        let collapse = |expansion: &mut Expansion<i32>| {
            expansion.set_expanded(InputCategory::Audio, false);
        };

        expansion.show(Some((1, OutputType::Mp3)));
        collapse(&mut expansion);
        // Redrawing the same preset keeps the state, as ticking a box does.
        expansion.show(Some((1, OutputType::Mp3)));
        assert!(!expansion.is_expanded(InputCategory::Audio));

        expansion.show(Some((2, OutputType::Mp3)));
        assert!(expansion.is_expanded(InputCategory::Audio));

        collapse(&mut expansion);
        expansion.show(Some((2, OutputType::Wav)));
        assert!(expansion.is_expanded(InputCategory::Audio));

        // A folder, or nothing, in between.
        collapse(&mut expansion);
        expansion.show(None);
        expansion.show(Some((2, OutputType::Wav)));
        assert!(expansion.is_expanded(InputCategory::Audio));

        collapse(&mut expansion);
        expansion.expand_all();
        assert!(expansion.is_expanded(InputCategory::Audio));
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
