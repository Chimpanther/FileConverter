//! The state behind the settings window (`SettingsViewModel.cs`).
//!
//! The original creates its view model once per process. Closing the window
//! reloads the settings from disk but leaves the view model holding the old
//! object, so a window opened again still shows the earlier edits, and its
//! Save writes the reloaded settings: the new edits are lost. That is
//! reproduced here (the owner decides whether to fix it).

use fc_core::{ConversionPreset, Settings};

use crate::preset_tree::{DropPosition, NodeId, PresetTree, SampleContext};

/// The range of the exit delay slider in tenths of a second.
pub const EXIT_DELAY_STEPS: u16 = 100;
/// The ends of the simultaneous conversions slider.
pub const CONCURRENCY_RANGE: (f32, f32) = (1.0, 16.0);

#[derive(Debug, Clone)]
pub struct SettingsSession {
    pub tree: PresetTree,
    /// The application options the window edits. Its preset list is not used;
    /// the tree holds the presets.
    pub options: Settings,
    selected: Option<NodeId>,
    /// Whether Save still writes what this window shows.
    attached: bool,
}

impl SettingsSession {
    pub fn new(settings: &Settings, samples: &SampleContext) -> Self {
        Self {
            tree: PresetTree::new(&settings.presets, samples),
            options: settings.clone(),
            selected: None,
            attached: true,
        }
    }

    pub fn selected(&self) -> Option<NodeId> {
        self.selected
    }

    /// Selects a node; its folders are opened.
    pub fn select(&mut self, node: Option<NodeId>) {
        if let Some(node) = node {
            self.tree.reveal(node);
        }
        self.selected = node;
    }

    pub fn selected_preset(&self) -> Option<&ConversionPreset> {
        self.tree.preset(self.selected?)
    }

    pub fn selected_preset_mut(&mut self) -> Option<&mut ConversionPreset> {
        self.tree.preset_mut(self.selected?)
    }

    pub fn can_duplicate(&self) -> bool {
        self.selected_preset().is_some()
    }

    /// Export and Delete need a selection.
    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    pub fn new_folder(&mut self, default_name: &str, samples: &SampleContext) {
        self.selected = Some(self.tree.new_folder(self.selected, default_name, samples));
    }

    pub fn new_preset(&mut self, default_name: &str, samples: &SampleContext) {
        self.selected = Some(self.tree.new_preset(self.selected, default_name, samples));
    }

    pub fn duplicate(&mut self, default_name: &str, samples: &SampleContext) {
        if let Some(copy) = self
            .selected
            .and_then(|node| self.tree.duplicate(node, default_name, samples))
        {
            self.selected = Some(copy);
        }
    }

    /// Removes the selected node without asking.
    pub fn delete(&mut self) {
        if let Some(node) = self.selected.take() {
            self.tree.remove(node);
        }
    }

    /// Moves a dragged node and selects it.
    pub fn drop_node(
        &mut self,
        source: NodeId,
        target: NodeId,
        position: DropPosition,
        samples: &SampleContext,
    ) {
        if self.tree.move_node(source, target, position, samples) {
            self.selected = Some(source);
        }
    }

    /// What Export writes; empty without a selection.
    pub fn exported_presets(&self) -> Vec<ConversionPreset> {
        self.selected
            .map(|node| self.tree.presets_under(node))
            .unwrap_or_default()
    }

    pub fn import(&mut self, presets: Vec<ConversionPreset>, samples: &SampleContext) {
        if let Some(node) = self.tree.import(presets, samples) {
            self.selected = Some(node);
        }
    }

    /// The window was closed: the settings were reloaded behind its back.
    pub fn detach(&mut self) {
        self.attached = false;
    }

    /// Puts what Save writes into `current`, the settings of the application.
    pub fn apply(&self, current: &mut Settings) {
        if !self.attached {
            return;
        }
        current.clone_from(&self.options);
        current.presets = self.tree.presets_under(PresetTree::ROOT);
    }

    /// The value the concurrency slider shows. A stored 0 shows as 1.
    pub fn concurrency_position(&self) -> f32 {
        let (low, high) = CONCURRENCY_RANGE;
        (self.options.max_simultaneous_conversions as f32).clamp(low, high)
    }

    /// The slider does not snap; the value is rounded half to even.
    pub fn set_concurrency(&mut self, value: f32) {
        let (low, high) = CONCURRENCY_RANGE;
        self.options.max_simultaneous_conversions = value.clamp(low, high).round_ties_even() as i32;
    }

    /// Sets the exit delay from the slider's position in tenths of a second.
    pub fn set_exit_delay(&mut self, tenths: u16) {
        self.options.exit_delay_seconds = (f64::from(tenths.min(EXIT_DELAY_STEPS)) * 0.1) as f32;
    }
}

#[cfg(test)]
mod tests {
    use fc_core::OutputType;

    use super::*;
    use crate::preset_tree::tests::samples;

    fn settings() -> Settings {
        Settings {
            presets: vec![ConversionPreset::new("a", OutputType::Mp3, &["wav"])],
            ..Settings::default()
        }
    }

    #[test]
    fn save_writes_the_tree_and_the_options() {
        let samples = samples();
        let mut current = settings();
        let mut session = SettingsSession::new(&current, &samples);
        session.new_folder("New folder", &samples);
        session.new_preset("New preset", &samples);
        session.options.copy_files_to_clipboard = true;
        session.apply(&mut current);
        let names: Vec<_> = current
            .presets
            .iter()
            .map(ConversionPreset::full_name)
            .collect();
        assert_eq!(names, ["New folder/New preset", "a"]);
        assert!(current.copy_files_to_clipboard);
    }

    #[test]
    fn edits_made_after_the_window_was_closed_once_are_not_saved() {
        let samples = samples();
        let mut current = settings();
        let mut session = SettingsSession::new(&current, &samples);
        session.detach();
        session.new_preset("New preset", &samples);
        session.options.check_upgrade_at_startup = false;
        session.apply(&mut current);
        assert_eq!(current, settings());
        assert!(session.selected_preset().is_some());
    }

    #[test]
    fn commands_follow_the_selection() {
        let samples = samples();
        let mut session = SettingsSession::new(&settings(), &samples);
        assert!(!session.has_selection() && !session.can_duplicate());
        assert!(session.exported_presets().is_empty());
        session.new_folder("New folder", &samples);
        assert!(session.has_selection() && !session.can_duplicate());
        session.delete();
        assert!(!session.has_selection());
        assert_eq!(session.tree.rows().len(), 1);
    }

    #[test]
    fn sliders_convert_like_the_original() {
        let mut session = SettingsSession::new(&settings(), &samples());
        assert_eq!(session.concurrency_position(), 1.0);
        session.set_concurrency(2.5);
        assert_eq!(session.options.max_simultaneous_conversions, 2);
        session.set_concurrency(40.0);
        assert_eq!(session.options.max_simultaneous_conversions, 16);
        session.set_exit_delay(3);
        assert_eq!(session.options.exit_delay_seconds, 0.3);
    }
}
