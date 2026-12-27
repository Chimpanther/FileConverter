//! The preset tree of the settings window (`PresetNode.cs`, the tree commands
//! of `SettingsViewModel.cs` and the drag and drop of
//! `SettingsWindow.xaml.cs`).

use fc_core::template::TemplateContext;
use fc_core::{ConversionPreset, OutputType, template, winpath};
use fc_i18n::english::validation;

/// A node of one [`PresetTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

impl NodeId {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Debug, Clone)]
enum Kind {
    Folder {
        name: String,
        children: Vec<NodeId>,
        expanded: bool,
    },
    Preset(Box<ConversionPreset>),
}

#[derive(Debug, Clone)]
struct Node {
    parent: Option<NodeId>,
    kind: Kind,
    /// The red background. Like the original it is only re-evaluated when the
    /// node is renamed or its row is rebuilt, so it can be stale.
    highlighted: bool,
}

/// Where a dragged node lands relative to the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    /// As the first child of the target folder.
    In,
    After,
}

impl DropPosition {
    /// The zone under the pointer; `fraction` is its height within the row.
    pub fn at(is_folder: bool, expanded: bool, fraction: f32) -> Self {
        match (is_folder, expanded) {
            (true, false) if fraction < 1.0 / 3.0 => Self::Before,
            (true, false) if fraction < 2.0 / 3.0 => Self::In,
            (true, false) => Self::After,
            _ if fraction < 0.5 => Self::Before,
            (true, true) => Self::In,
            _ => Self::After,
        }
    }
}

/// One visible row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    pub id: NodeId,
    pub depth: usize,
    pub is_folder: bool,
    pub expanded: bool,
    pub name: String,
    pub highlighted: bool,
}

/// The row Page Down or Page Up moves to from `current`: as many rows further as
/// fit in a page of the given height, and at least one.
pub fn page_target(heights: &[f32], current: usize, down: bool, page: f32) -> usize {
    let mut rest = page;
    let mut target = current;
    loop {
        let next = if down {
            Some(target + 1).filter(|&next| next < heights.len())
        } else {
            target.checked_sub(1)
        };
        match next {
            Some(next) if target == current || heights[next] <= rest => {
                rest -= heights[next];
                target = next;
            }
            _ => return target,
        }
    }
}

/// What validating an output template needs.
#[derive(Debug, Clone)]
pub struct SampleContext {
    /// The localised `OutputFileNameTemplateSample`.
    pub input: String,
    pub template: TemplateContext,
}

impl SampleContext {
    /// The output path the template gives for the sample input, the second of
    /// three files; `None` when it cannot be generated.
    pub fn output_path(&self, output: OutputType, template: Option<&str>) -> Option<String> {
        template::output_path(&self.input, output, template, 1, 3, &self.template).ok()
    }

    /// Why a preset's output template is not acceptable.
    pub fn template_error(&self, preset: &ConversionPreset) -> Option<String> {
        let template = preset.output_file_name_template.as_deref();
        // An invalid date format crashed the original here (DECISIONS V17).
        let Some(path) = self.output_path(preset.output_type(), template) else {
            return Some(validation::TEMPLATE_INVALID.to_owned());
        };
        path_error(&path)
    }
}

/// .NET Framework's `Path.GetInvalidPathChars`, in its order.
fn invalid_path_chars() -> impl Iterator<Item = char> {
    ['"', '<', '>', '|', '\0']
        .into_iter()
        .chain((1..32_u8).map(char::from))
}

/// .NET Framework's `Path.GetInvalidFileNameChars`, in its order.
fn invalid_file_name_chars() -> impl Iterator<Item = char> {
    invalid_path_chars().chain([':', '*', '?', '\\', '/'])
}

/// The diagnosis of `PresetNode.Validate` for a generated path.
fn path_error(path: &str) -> Option<String> {
    if path.is_empty() {
        return Some(validation::TEMPLATE_EMPTY_RESULT.to_owned());
    }
    if winpath::is_valid(path) {
        return None;
    }
    if winpath::drive_root(path).is_none() {
        return Some(validation::TEMPLATE_WITHOUT_ROOT.to_owned());
    }
    let name = path.rsplit('\\').next().unwrap_or("");
    if let Some(bad) = invalid_file_name_chars().find(|&c| name.contains(c)) {
        return Some(validation::file_name_contains(bad));
    }
    // Everything between the three characters of a drive root and the name.
    let length = path.chars().count() - name.chars().count();
    let directories: String = path.chars().take(length).skip(3).collect();
    if directories.is_empty() {
        return Some(validation::DIRECTORY_NAME_EMPTY.to_owned());
    }
    if let Some(bad) = invalid_path_chars().find(|&c| directories.contains(c)) {
        return Some(validation::directory_name_contains(bad));
    }
    if directories.split('\\').any(str::is_empty) {
        return Some(validation::DIRECTORY_NAME_EMPTY.to_owned());
    }
    Some(validation::TEMPLATE_INVALID.to_owned())
}

/// The presets arranged in folders, in menu order.
#[derive(Debug, Clone)]
pub struct PresetTree {
    nodes: Vec<Node>,
}

impl PresetTree {
    /// The invisible root folder.
    pub const ROOT: NodeId = NodeId(0);

    /// Folders are created on first use; all start expanded.
    pub fn new(presets: &[ConversionPreset], samples: &SampleContext) -> Self {
        let mut tree = Self {
            nodes: vec![Node {
                parent: None,
                kind: Kind::Folder {
                    name: String::new(),
                    children: Vec::new(),
                    expanded: true,
                },
                highlighted: false,
            }],
        };
        for preset in presets {
            tree.append(preset.clone());
        }
        tree.refresh_highlights(Self::ROOT, samples);
        tree
    }

    /// Adds `preset` at the end of its folder path and returns the first
    /// folder that had to be created, and the preset's node.
    fn append(&mut self, preset: ConversionPreset) -> (Option<NodeId>, NodeId) {
        let mut parent = Self::ROOT;
        let mut first_created = None;
        for folder in &preset.folders {
            let existing = self
                .children(parent)
                .iter()
                .copied()
                .find(|&child| self.is_folder(child) && self.name(child) == folder);
            parent = existing.unwrap_or_else(|| {
                let at = self.children(parent).len();
                let id = self.insert(parent, at, folder_kind(folder.clone()));
                first_created.get_or_insert(id);
                id
            });
        }
        let at = self.children(parent).len();
        let id = self.insert(parent, at, Kind::Preset(Box::new(preset)));
        (first_created, id)
    }

    fn insert(&mut self, parent: NodeId, index: usize, kind: Kind) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            parent: Some(parent),
            kind,
            highlighted: false,
        });
        if let Some(children) = self.children_mut(parent) {
            children.insert(index, id);
        }
        id
    }

    fn children_mut(&mut self, id: NodeId) -> Option<&mut Vec<NodeId>> {
        match &mut self.nodes[id.0].kind {
            Kind::Folder { children, .. } => Some(children),
            Kind::Preset(_) => None,
        }
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        match &self.nodes[id.0].kind {
            Kind::Folder { children, .. } => children,
            Kind::Preset(_) => &[],
        }
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.0].parent
    }

    pub fn is_folder(&self, id: NodeId) -> bool {
        matches!(self.nodes[id.0].kind, Kind::Folder { .. })
    }

    pub fn is_expanded(&self, id: NodeId) -> bool {
        matches!(self.nodes[id.0].kind, Kind::Folder { expanded: true, .. })
    }

    pub fn set_expanded(&mut self, id: NodeId, value: bool) {
        if let Kind::Folder { expanded, .. } = &mut self.nodes[id.0].kind {
            *expanded = value;
        }
    }

    pub fn name(&self, id: NodeId) -> &str {
        match &self.nodes[id.0].kind {
            Kind::Folder { name, .. } => name,
            Kind::Preset(preset) => &preset.name,
        }
    }

    pub fn set_name(&mut self, id: NodeId, value: &str, samples: &SampleContext) {
        match &mut self.nodes[id.0].kind {
            Kind::Folder { name, .. } => value.clone_into(name),
            Kind::Preset(preset) => value.clone_into(&mut preset.name),
        }
        self.nodes[id.0].highlighted = self.error(id, samples).is_some();
    }

    pub fn preset(&self, id: NodeId) -> Option<&ConversionPreset> {
        match &self.nodes[id.0].kind {
            Kind::Preset(preset) => Some(preset),
            Kind::Folder { .. } => None,
        }
    }

    pub fn preset_mut(&mut self, id: NodeId) -> Option<&mut ConversionPreset> {
        match &mut self.nodes[id.0].kind {
            Kind::Preset(preset) => Some(preset),
            Kind::Folder { .. } => None,
        }
    }

    /// The name rules: not empty, no `;` or `/`, unique among siblings.
    pub fn name_error(&self, id: NodeId) -> Option<&'static str> {
        let name = self.name(id);
        if name.is_empty() {
            return Some(validation::NAME_EMPTY);
        }
        if name.contains(';') {
            return Some(validation::NAME_CONTAINS_SEMICOLON);
        }
        if name.contains('/') {
            return Some(validation::NAME_CONTAINS_SLASH);
        }
        let parent = self.parent(id)?;
        let same = self
            .children(parent)
            .iter()
            .filter(|&&sibling| self.name(sibling) == name)
            .count();
        (same > 1).then_some(validation::NAME_ALREADY_USED)
    }

    /// The first rule the node breaks.
    pub fn error(&self, id: NodeId, samples: &SampleContext) -> Option<String> {
        self.parent(id)?;
        if let Some(error) = self.name_error(id) {
            return Some(error.to_owned());
        }
        self.preset(id)
            .and_then(|preset| samples.template_error(preset))
    }

    /// Whether any node is invalid, which disables Save.
    pub fn has_errors(&self, samples: &SampleContext) -> bool {
        self.descendants(Self::ROOT)
            .into_iter()
            .any(|id| self.error(id, samples).is_some())
    }

    /// Re-evaluates the red backgrounds of a subtree, as rebuilding its rows
    /// does.
    pub fn refresh_highlights(&mut self, id: NodeId, samples: &SampleContext) {
        for node in std::iter::once(id).chain(self.descendants(id)) {
            self.nodes[node.0].highlighted = self.error(node, samples).is_some();
        }
    }

    /// Every node below `id`, depth first in menu order.
    fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut pending: Vec<NodeId> = self.children(id).iter().rev().copied().collect();
        while let Some(node) = pending.pop() {
            found.push(node);
            pending.extend(self.children(node).iter().rev().copied());
        }
        found
    }

    /// The rows currently visible.
    pub fn rows(&self) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        let mut pending: Vec<(NodeId, usize)> = self
            .children(Self::ROOT)
            .iter()
            .rev()
            .map(|&id| (id, 0))
            .collect();
        while let Some((id, depth)) = pending.pop() {
            let expanded = self.is_expanded(id);
            rows.push(TreeRow {
                id,
                depth,
                is_folder: self.is_folder(id),
                expanded,
                name: self.name(id).to_owned(),
                highlighted: self.nodes[id.0].highlighted,
            });
            if expanded {
                pending.extend(
                    self.children(id)
                        .iter()
                        .rev()
                        .map(|&child| (child, depth + 1)),
                );
            }
        }
        rows
    }

    /// Opens every folder above `id`.
    pub fn reveal(&mut self, id: NodeId) {
        let mut current = self.parent(id);
        while let Some(folder) = current {
            self.set_expanded(folder, true);
            current = self.parent(folder);
        }
    }

    /// Where "New" and "Duplicate" insert: inside the selected folder at the
    /// top, after the selected preset, or at the top of the root.
    fn insertion_point(&self, selected: Option<NodeId>) -> (NodeId, usize) {
        let parent = match selected {
            Some(id) if self.is_folder(id) => id,
            Some(id) => self.parent(id).unwrap_or(Self::ROOT),
            None => Self::ROOT,
        };
        let index = selected
            .and_then(|id| self.children(parent).iter().position(|&child| child == id))
            .map_or(0, |index| index + 1);
        (parent, index)
    }

    /// `base`, else `base (2)`, ... unused among the siblings of the same kind.
    fn unused_name(&self, parent: NodeId, base: &str, folder: bool) -> String {
        let taken = |name: &str| {
            self.children(parent)
                .iter()
                .any(|&child| self.is_folder(child) == folder && self.name(child) == name)
        };
        let mut name = base.to_owned();
        let mut index = 1_u32;
        while taken(&name) {
            index += 1;
            name = format!("{base} ({index})");
        }
        name
    }

    pub fn new_folder(
        &mut self,
        selected: Option<NodeId>,
        base: &str,
        samples: &SampleContext,
    ) -> NodeId {
        let (parent, index) = self.insertion_point(selected);
        let name = self.unused_name(parent, base, true);
        self.add(parent, index, folder_kind(name), samples)
    }

    /// A new MKV preset without input types.
    pub fn new_preset(
        &mut self,
        selected: Option<NodeId>,
        base: &str,
        samples: &SampleContext,
    ) -> NodeId {
        let (parent, index) = self.insertion_point(selected);
        let name = self.unused_name(parent, base, false);
        let preset = ConversionPreset::new(name, OutputType::Mkv, &[]);
        self.add(parent, index, Kind::Preset(Box::new(preset)), samples)
    }

    /// A copy of the selected preset under a default name; `None` unless a
    /// preset is selected.
    pub fn duplicate(
        &mut self,
        selected: NodeId,
        base: &str,
        samples: &SampleContext,
    ) -> Option<NodeId> {
        let (parent, index) = self.insertion_point(Some(selected));
        let name = self.unused_name(parent, base, false);
        let copy = self.preset(selected)?.duplicate(name);
        Some(self.add(parent, index, Kind::Preset(Box::new(copy)), samples))
    }

    fn add(&mut self, parent: NodeId, index: usize, kind: Kind, samples: &SampleContext) -> NodeId {
        let id = self.insert(parent, index, kind);
        self.refresh_highlights(id, samples);
        self.reveal(id);
        id
    }

    /// Removes a node and everything below it.
    pub fn remove(&mut self, id: NodeId) {
        let Some(parent) = self.parent(id) else {
            return;
        };
        if let Some(children) = self.children_mut(parent) {
            children.retain(|&child| child != id);
        }
        self.nodes[id.0].parent = None;
    }

    /// A node cannot be dropped on itself or inside itself.
    pub fn can_drop(&self, source: NodeId, target: NodeId) -> bool {
        let mut current = Some(target);
        while let Some(node) = current {
            if node == source {
                return false;
            }
            current = self.parent(node);
        }
        true
    }

    /// Moves `source`; returns whether it did. Name collisions are not checked.
    pub fn move_node(
        &mut self,
        source: NodeId,
        target: NodeId,
        position: DropPosition,
        samples: &SampleContext,
    ) -> bool {
        let into = position == DropPosition::In;
        if !self.can_drop(source, target) || (into && !self.is_folder(target)) {
            return false;
        }
        let (Some(_), Some(target_parent)) = (self.parent(source), self.parent(target)) else {
            return false;
        };
        self.remove(source);
        let (parent, index) = if into {
            (target, 0)
        } else {
            let at = self
                .children(target_parent)
                .iter()
                .position(|&child| child == target)
                .unwrap_or(0);
            let after = usize::from(position == DropPosition::After);
            (target_parent, at + after)
        };
        if let Some(children) = self.children_mut(parent) {
            children.insert(index, source);
        }
        self.nodes[source.0].parent = Some(parent);
        self.refresh_highlights(source, samples);
        self.reveal(source);
        true
    }

    /// Folder names from the root down to the parent of `id`.
    fn folder_names(&self, id: NodeId) -> Vec<String> {
        let mut names = Vec::new();
        let mut current = self.parent(id);
        while let Some(folder) = current {
            let name = self.name(folder);
            if !name.is_empty() {
                names.push(name.to_owned());
            }
            current = self.parent(folder);
        }
        names.reverse();
        names
    }

    /// The presets at or below `id` in menu order, with their folder paths.
    /// Folders without presets do not survive this.
    pub fn presets_under(&self, id: NodeId) -> Vec<ConversionPreset> {
        std::iter::once(id)
            .chain(self.descendants(id))
            .filter_map(|node| {
                let mut preset = self.preset(node)?.clone();
                preset.folders = self.folder_names(node);
                Some(preset)
            })
            .collect()
    }

    /// Appends imported presets and returns the node to select: the first
    /// folder created, else the first preset.
    pub fn import(
        &mut self,
        presets: Vec<ConversionPreset>,
        samples: &SampleContext,
    ) -> Option<NodeId> {
        let mut selection = None;
        for preset in presets {
            let (created, node) = self.append(preset);
            selection.get_or_insert(created.unwrap_or(node));
            self.refresh_highlights(created.unwrap_or(node), samples);
        }
        if let Some(id) = selection {
            self.reveal(id);
        }
        selection
    }
}

fn folder_kind(name: String) -> Kind {
    Kind::Folder {
        name,
        children: Vec::new(),
        expanded: true,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use fc_core::template::{DateLocale, KnownFolders, LocalTime};

    use super::*;

    pub(crate) fn samples() -> SampleContext {
        SampleContext {
            input: r"C:\Music\Artist\Album\Song.wav".into(),
            template: TemplateContext {
                folders: KnownFolders {
                    documents: r"C:\Users\me\Documents".into(),
                    music: r"C:\Users\me\Music".into(),
                    videos: r"C:\Users\me\Videos".into(),
                    pictures: r"C:\Users\me\Pictures".into(),
                },
                now: LocalTime {
                    year: 2026,
                    month: 12,
                    day: 27,
                    hour: 1,
                    minute: 2,
                    second: 3,
                    millisecond: 0,
                    utc_offset_minutes: 0,
                },
                locale: DateLocale::invariant(),
            },
        }
    }

    fn preset(full_name: &str) -> ConversionPreset {
        let mut preset = ConversionPreset::new("x", OutputType::Mp3, &["wav"]);
        preset.set_full_name(full_name);
        preset
    }

    fn tree(names: &[&str]) -> PresetTree {
        let presets: Vec<_> = names.iter().map(|name| preset(name)).collect();
        PresetTree::new(&presets, &samples())
    }

    /// The tree as indented lines, folders marked with `/`.
    fn outline(tree: &PresetTree) -> Vec<String> {
        tree.rows()
            .iter()
            .map(|row| {
                let mark = if row.is_folder { "/" } else { "" };
                format!("{}{}{mark}", "  ".repeat(row.depth), row.name)
            })
            .collect()
    }

    fn find(tree: &PresetTree, name: &str) -> NodeId {
        tree.rows()
            .into_iter()
            .find(|row| row.name == name)
            .expect("node exists")
            .id
    }

    fn full_names(presets: &[ConversionPreset]) -> Vec<String> {
        presets.iter().map(ConversionPreset::full_name).collect()
    }

    #[test]
    fn paging_moves_by_what_fits_and_at_least_one_row() {
        let heights = [34.0, 25.0, 25.0, 25.0, 34.0];
        assert_eq!(page_target(&heights, 0, true, 60.0), 2);
        assert_eq!(page_target(&heights, 4, false, 60.0), 2);
        assert_eq!(page_target(&heights, 1, true, 1000.0), 4);
        assert_eq!(page_target(&heights, 1, true, 0.0), 2);
        assert_eq!(page_target(&heights, 4, true, 60.0), 4);
        assert_eq!(page_target(&heights, 0, false, 60.0), 0);
    }

    #[test]
    fn folders_and_presets_keep_the_file_order() {
        let tree = tree(&["a", "F/b", "c", "F/G/d", "F/e"]);
        assert_eq!(
            outline(&tree),
            ["a", "F/", "  b", "  G/", "    d", "  e", "c"]
        );
        assert_eq!(
            full_names(&tree.presets_under(PresetTree::ROOT)),
            ["a", "F/b", "F/G/d", "F/e", "c"]
        );
        assert_eq!(full_names(&tree.presets_under(find(&tree, "G"))), ["F/G/d"]);
    }

    #[test]
    fn new_nodes_go_after_the_preset_or_first_in_the_folder() {
        let samples = samples();
        let mut tree = tree(&["a", "F/b", "c"]);
        tree.new_preset(None, "New preset", &samples);
        tree.new_preset(Some(find(&tree, "a")), "New preset", &samples);
        tree.new_folder(Some(find(&tree, "F")), "New folder", &samples);
        tree.new_folder(Some(find(&tree, "F")), "New folder", &samples);
        assert_eq!(
            outline(&tree),
            [
                "New preset",
                "a",
                "New preset (2)",
                "F/",
                "  New folder (2)/",
                "  New folder/",
                "  b",
                "c"
            ]
        );
    }

    #[test]
    fn duplicating_copies_the_settings_but_not_the_name_or_action() {
        let samples = samples();
        let mut tree = tree(&["a"]);
        let a = find(&tree, "a");
        let source = tree.preset_mut(a).expect("preset");
        source.post_action = fc_core::PostConversionAction::Delete;
        source.settings.set("AudioBitrate", "115");
        let copy = tree.duplicate(a, "New preset", &samples).expect("preset");
        let copy = tree.preset(copy).expect("preset");
        assert_eq!(copy.name, "New preset");
        assert_eq!(copy.input_types, ["wav"]);
        assert_eq!(copy.settings.get("AudioBitrate"), Some("115"));
        assert_eq!(copy.post_action, fc_core::PostConversionAction::None);
        assert_eq!(tree.duplicate(PresetTree::ROOT, "x", &samples), None);
    }

    #[test]
    fn removing_a_folder_removes_its_subtree() {
        let mut tree = tree(&["a", "F/b", "F/G/c"]);
        tree.remove(find(&tree, "F"));
        assert_eq!(outline(&tree), ["a"]);
    }

    #[test]
    fn drop_zones_depend_on_the_target() {
        use DropPosition::{After, Before, In};
        assert_eq!(DropPosition::at(false, false, 0.4), Before);
        assert_eq!(DropPosition::at(false, false, 0.6), After);
        assert_eq!(DropPosition::at(true, true, 0.4), Before);
        assert_eq!(DropPosition::at(true, true, 0.9), In);
        assert_eq!(DropPosition::at(true, false, 0.2), Before);
        assert_eq!(DropPosition::at(true, false, 0.5), In);
        assert_eq!(DropPosition::at(true, false, 0.8), After);
    }

    #[test]
    fn nodes_move_before_into_and_after_targets() {
        let samples = samples();
        let mut tree = tree(&["a", "F/b", "c"]);
        let (a, b, c, f) = (
            find(&tree, "a"),
            find(&tree, "b"),
            find(&tree, "c"),
            find(&tree, "F"),
        );
        assert!(tree.move_node(c, a, DropPosition::Before, &samples));
        assert!(tree.move_node(a, f, DropPosition::In, &samples));
        assert!(tree.move_node(c, b, DropPosition::After, &samples));
        assert_eq!(outline(&tree), ["F/", "  a", "  b", "  c"]);
        assert!(!tree.move_node(f, b, DropPosition::After, &samples));
        assert!(!tree.move_node(f, f, DropPosition::In, &samples));
        assert!(!tree.move_node(a, b, DropPosition::In, &samples));
    }

    #[test]
    fn names_are_validated_among_siblings_of_both_kinds() {
        let samples = samples();
        let mut tree = tree(&["a", "F/b", "c"]);
        let c = find(&tree, "c");
        assert!(!tree.has_errors(&samples));
        for (name, error) in [
            ("", validation::NAME_EMPTY),
            ("x;y", validation::NAME_CONTAINS_SEMICOLON),
            ("x/y", validation::NAME_CONTAINS_SLASH),
            ("a", validation::NAME_ALREADY_USED),
            ("F", validation::NAME_ALREADY_USED),
        ] {
            tree.set_name(c, name, &samples);
            assert_eq!(tree.name_error(c), Some(error), "{name}");
            assert!(tree.has_errors(&samples));
        }
    }

    #[test]
    fn the_red_background_of_the_other_duplicate_is_stale() {
        let samples = samples();
        let mut tree = tree(&["a", "c"]);
        let (a, c) = (find(&tree, "a"), find(&tree, "c"));
        tree.set_name(c, "a", &samples);
        let highlighted: Vec<_> = tree.rows().iter().map(|row| row.highlighted).collect();
        assert_eq!(highlighted, [false, true]);
        assert!(tree.name_error(a).is_some());
        tree.refresh_highlights(PresetTree::ROOT, &samples);
        assert!(tree.rows().iter().all(|row| row.highlighted));
    }

    #[test]
    fn templates_are_diagnosed_like_the_original() {
        let samples = samples();
        let error = |template: &str| {
            let mut preset = preset("x");
            preset.output_file_name_template = Some(template.to_owned());
            samples.template_error(&preset)
        };
        assert_eq!(error(""), None);
        assert_eq!(error("(p)(f)"), None);
        assert_eq!(
            error("(f)").as_deref(),
            Some(validation::TEMPLATE_WITHOUT_ROOT)
        );
        assert_eq!(error(r"c:\a*b"), Some(validation::file_name_contains('*')));
        assert_eq!(
            error(r"c:\.hidden").as_deref(),
            Some(validation::DIRECTORY_NAME_EMPTY)
        );
        assert_eq!(
            error(r"c:\a<b\x"),
            Some(validation::directory_name_contains('<'))
        );
        assert_eq!(
            error(r"c:\a\\x").as_deref(),
            Some(validation::DIRECTORY_NAME_EMPTY)
        );
        // Any folder ends the list with an empty name, so a bad file name
        // below a folder is reported as an empty folder name.
        assert_eq!(
            error(r"c:\a\.hidden").as_deref(),
            Some(validation::DIRECTORY_NAME_EMPTY)
        );
        // An unterminated date token stays text.
        assert_eq!(
            error(r"(p)(d:abc"),
            Some(validation::file_name_contains(':'))
        );
        assert_eq!(
            error(r"(p)(d:%)").as_deref(),
            Some(validation::TEMPLATE_INVALID)
        );
    }

    #[test]
    fn imported_presets_are_appended_to_existing_folders() {
        let samples = samples();
        let mut tree = tree(&["F/a"]);
        let selected = tree.import(vec![preset("F/b"), preset("G/c")], &samples);
        assert_eq!(selected, Some(find(&tree, "b")));
        assert_eq!(outline(&tree), ["F/", "  a", "  b", "G/", "  c"]);
        let selected = tree.import(vec![preset("H/d")], &samples);
        assert_eq!(selected, Some(find(&tree, "H")));
    }
}
