//! Which presets the menu offers and how they are arranged
//! (`FileConverterExtension.cs`: `CanShowMenu`, `RefreshPresetList`,
//! `CreateMenu`).

use fc_core::{dotnet, winpath};
use fc_settings::PresetReference;

/// Label of the single item added to Explorer's menu.
pub const ROOT_LABEL: &str = "File Converter";
/// Label of the last item of the submenu.
pub const CONFIGURE_PRESETS_LABEL: &str = "Configure presets...";

/// Folder levels a preset may have. A deeper one is not shown, so that a
/// hostile name cannot overflow the stack of the process hosting the menu
/// (DECISIONS V20).
const MAXIMUM_FOLDER_DEPTH: usize = 256;

/// The distinct lower-case extensions of the selection, without dots, in order
/// of first appearance. Items without an extension do not count.
pub fn selected_extensions<I>(paths: I) -> Vec<String>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    let mut extensions = Vec::new();
    for path in paths {
        let extension = winpath::extension_without_dot(path.as_ref());
        if extension.is_empty() {
            continue;
        }
        let extension = dotnet::to_lower_invariant(extension);
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    extensions
}

/// A preset that accepts at least one of the selected extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    /// `folder/sub/name`, the identity `--conversion-preset` takes.
    pub full_name: &'a str,
    /// Whether it accepts all of them.
    pub enabled: bool,
}

/// The offered presets, ordered by first appearance over (extension, preset).
///
/// Presets with the same full name share one entry, whose matches add up. As in
/// the original, two of them matching the same extension therefore disable the
/// entry.
pub fn entries<'a>(presets: &'a [PresetReference], extensions: &[String]) -> Vec<Entry<'a>> {
    let mut matches: Vec<(&str, usize)> = Vec::new();
    for extension in extensions {
        for preset in presets
            .iter()
            .filter(|preset| preset.input_types.contains(extension))
        {
            match matches
                .iter_mut()
                .find(|(name, _)| *name == preset.full_name)
            {
                Some((_, count)) => *count += 1,
                None => matches.push((&preset.full_name, 1)),
            }
        }
    }
    matches
        .into_iter()
        .map(|(full_name, count)| Entry {
            full_name,
            enabled: count == extensions.len(),
        })
        .collect()
}

/// One line of the "File Converter" submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item<'a> {
    Folder {
        label: &'a str,
        items: Vec<Item<'a>>,
    },
    Preset {
        label: &'a str,
        full_name: &'a str,
        enabled: bool,
    },
    Separator,
    ConfigurePresets,
}

/// The items under [`ROOT_LABEL`], or `None` when the selection gets no menu.
///
/// A preset with an empty folder name (`a//b`, `/b`) is left out. The original
/// throws on it and shows no menu at all (DECISIONS V19).
pub fn build<'a>(presets: &'a [PresetReference], extensions: &[String]) -> Option<Vec<Item<'a>>> {
    let entries = entries(presets, extensions);
    if entries.is_empty() {
        return None;
    }

    let mut items = Vec::new();
    for Entry { full_name, enabled } in entries {
        let mut folders: Vec<&str> = full_name.split('/').collect();
        let label = folders.pop().unwrap_or_default();
        if folders.len() > MAXIMUM_FOLDER_DEPTH || folders.contains(&"") {
            continue;
        }
        insert(
            &mut items,
            &folders,
            Item::Preset {
                label,
                full_name,
                enabled,
            },
        );
    }

    if !items.is_empty() {
        items.push(Item::Separator);
    }
    items.push(Item::ConfigurePresets);
    Some(items)
}

/// Puts `leaf` at the end of the folder `folders`, creating what is missing at
/// the position reached so far.
fn insert<'a>(items: &mut Vec<Item<'a>>, folders: &[&'a str], leaf: Item<'a>) {
    let Some((&folder, rest)) = folders.split_first() else {
        items.push(leaf);
        return;
    };
    let found = items.iter().position(
        |item| matches!(item, Item::Folder { label, .. } if same_folder_name(label, folder)),
    );
    let index = found.unwrap_or_else(|| {
        items.push(Item::Folder {
            label: folder,
            items: Vec::new(),
        });
        items.len() - 1
    });
    if let Some(Item::Folder { items, .. }) = items.get_mut(index) {
        insert(items, rest, leaf);
    }
}

/// `ToolStripItemCollection.Find`: same length, equal ignoring case.
fn same_folder_name(a: &str, b: &str) -> bool {
    a.encode_utf16().count() == b.encode_utf16().count()
        && dotnet::to_upper_invariant(a) == dotnet::to_upper_invariant(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(full_name: &str, input_types: &[&str]) -> PresetReference {
        PresetReference {
            full_name: full_name.to_owned(),
            input_types: input_types.iter().map(|&t| t.to_owned()).collect(),
        }
    }

    fn labels<'a>(items: &[Item<'a>]) -> Vec<&'a str> {
        items
            .iter()
            .map(|item| match item {
                Item::Folder { label, .. } | Item::Preset { label, .. } => *label,
                Item::Separator => "-",
                Item::ConfigurePresets => "configure",
            })
            .collect()
    }

    #[test]
    fn extensions_keep_order_and_ignore_items_without_one() {
        let paths = [
            r"C:\a\x.MP3",
            r"C:\a.b\folder",
            r"C:\a\album.wav",
            r"C:\a\y.mp3",
            r"C:\a\trailing.",
            r"C:\a\.flac",
        ];
        assert_eq!(selected_extensions(paths), ["mp3", "wav", "flac"]);
    }

    #[test]
    fn input_types_are_compared_exactly() {
        let presets = [preset("p", &["MP3"])];
        assert_eq!(build(&presets, &["mp3".into()]), None);
    }

    #[test]
    fn same_full_name_adds_up_and_disables() {
        let presets = [preset("p", &["a"]), preset("p", &["a"])];
        assert_eq!(
            entries(&presets, &["a".into()]),
            [Entry {
                full_name: "p",
                enabled: false
            }]
        );
    }

    #[test]
    fn same_label_in_different_folders_stays_two_presets() {
        let presets = [preset("a/x", &["e"]), preset("b/x", &["e"])];
        let items = build(&presets, &["e".into()]).expect("menu");
        let names: Vec<&str> = items
            .iter()
            .filter_map(|item| match item {
                Item::Folder { items, .. } => match items.first() {
                    Some(Item::Preset { full_name, .. }) => Some(*full_name),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(names, ["a/x", "b/x"]);
    }

    #[test]
    fn folders_merge_ignoring_case_under_the_first_spelling() {
        let presets = [
            preset("Été/a", &["e"]),
            preset("b", &["e"]),
            preset("ÉTÉ/c", &["e"]),
        ];
        let items = build(&presets, &["e".into()]).expect("menu");
        assert_eq!(labels(&items), ["Été", "b", "-", "configure"]);
    }

    #[test]
    fn empty_and_excessive_folders_hide_only_that_preset() {
        let deep = "f/".repeat(MAXIMUM_FOLDER_DEPTH + 1) + "p";
        let presets = [
            preset("a//b", &["e"]),
            preset("/b", &["e"]),
            preset(&deep, &["e"]),
            preset("ok/", &["e"]),
        ];
        let items = build(&presets, &["e".into()]).expect("menu");
        assert_eq!(labels(&items), ["ok", "-", "configure"]);

        let only_bad = [preset("/b", &["e"])];
        let items = build(&only_bad, &["e".into()]).expect("menu");
        assert_eq!(labels(&items), ["configure"]);
    }

    #[test]
    fn preset_without_input_types_is_not_shown() {
        let presets = [preset("none", &[]), preset("p", &["e"])];
        let items = build(&presets, &["e".into()]).expect("menu");
        assert_eq!(labels(&items), ["p", "-", "configure"]);
    }
}
