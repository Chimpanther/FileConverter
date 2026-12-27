//! The menu model and command lines against `tests/golden/menu.json`, recorded
//! from the original `FileConverterExtension.cs`.

mod support;

use FileConverterExtension::menu::{self, Item};
use FileConverterExtension::{command, presets};
use base64::Engine as _;
use fc_settings::preset_references;
use serde_json::{Value, json};
use support::{golden_cases, split_command_line, strings};

const LIST_PATH: &str = r"%TEMP%\file-converter-input-list.txt";

struct Case<'a> {
    paths: &'a [Vec<u16>],
    /// Full names of the entries in order, which the original encoded as the
    /// number of zero-width spaces after a label.
    order: Vec<&'a str>,
    preset_icons: bool,
}

/// What the original extension would have started.
fn launch(case: &Case<'_>, item: &Item<'_>) -> Value {
    let line = match item {
        Item::ConfigurePresets => command::SETTINGS_ARGUMENT.encode_utf16().collect(),
        Item::Preset { full_name, .. } => command::inline_arguments(full_name, case.paths)
            .unwrap_or_else(|| {
                let list: Vec<u16> = LIST_PATH.encode_utf16().collect();
                command::list_arguments(full_name, &list)
            }),
        _ => unreachable!("only leaves are invoked"),
    };
    let args = split_command_line(&String::from_utf16(&line).expect("UTF-16"));
    let listed = args.iter().any(|argument| argument == "--input-files");
    let mut launch = json!({ "args": args });
    if listed {
        launch["list_name"] = json!("file-converter-input-list.txt");
        let contents = command::list_contents(case.paths);
        launch["list_bytes"] = json!(base64::engine::general_purpose::STANDARD.encode(contents));
    }
    launch
}

/// The menu in the shape the recorder wrote. `recorded` says which leaves it
/// clicked.
fn dump(case: &Case<'_>, item: &Item<'_>, recorded: &Value) -> Value {
    let node = |text: &str, zero_width: usize, enabled: bool, icon: bool| json!({ "text": text, "zero_width": zero_width, "enabled": enabled, "icon": icon });
    let mut result = match item {
        Item::Separator => return json!({ "separator": true }),
        Item::Folder { label, items } => {
            let mut folder = node(label, 0, true, true);
            folder["children"] = dump_all(case, items, &recorded["children"]);
            return folder;
        }
        Item::Preset {
            label,
            full_name,
            enabled,
        } => {
            let position = case.order.iter().position(|name| name == full_name);
            let position = position.expect("entry") + 1;
            node(label, position, *enabled, case.preset_icons)
        }
        Item::ConfigurePresets => node(menu::CONFIGURE_PRESETS_LABEL, 0, true, true),
    };
    result["invoke"] = if recorded["invoke"].is_null() {
        Value::Null
    } else {
        launch(case, item)
    };
    result
}

fn dump_all(case: &Case<'_>, items: &[Item<'_>], recorded: &Value) -> Value {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| dump(case, item, &recorded[index]))
        .collect()
}

/// Drops what depends on the recorder's machine: the length of its command line
/// (which includes its own path) and list contents it was too late to read.
fn normalize(recorded: &mut Value) {
    match recorded {
        Value::Object(map) => {
            map.remove("raw_length");
            map.values_mut().for_each(normalize);
        }
        Value::Array(items) => items.iter_mut().for_each(normalize),
        _ => {}
    }
}

fn forget_unread_lists(actual: &mut Value, recorded: &Value) {
    match actual {
        Value::Object(map) => {
            if map.contains_key("list_bytes") && recorded.get("list_bytes").is_none() {
                map.remove("list_bytes");
            }
            for (key, value) in map {
                forget_unread_lists(value, &recorded[key.as_str()]);
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter_mut().enumerate() {
                forget_unread_lists(value, &recorded[index]);
            }
        }
        _ => {}
    }
}

#[test]
fn matches_the_original_extension() {
    let cases = golden_cases();
    let mut compared = 0;
    let mut recorder_failures = Vec::new();
    let mut lists_compared = 0;
    for case in &cases {
        let id = case["id"].as_str().expect("id");
        let mut expected = case["expected"].clone();
        let references =
            preset_references(case["user_xml"].as_str().expect("xml")).expect("settings");
        let files = strings(&case["files"]);
        let paths: Vec<Vec<u16>> = files.iter().map(|f| f.encode_utf16().collect()).collect();
        let extensions = menu::selected_extensions(&files);
        let items = menu::build(&references, &extensions);

        // The recorder sometimes read the list file while the extension was
        // deleting it, and then recorded its own exception.
        if expected.get("exception").is_some() {
            recorder_failures.push(id);
            assert_eq!(command::inline_arguments("To Mp3", &paths), None, "{id}");
            continue;
        }

        let actual = match &items {
            None => json!({ "can_show": false }),
            Some(items) => {
                let flag = case["display_icons"].as_str();
                let case = Case {
                    paths: &paths,
                    order: menu::entries(&references, &extensions)
                        .iter()
                        .map(|entry| entry.full_name)
                        .collect(),
                    preset_icons: flag.is_some_and(presets::display_preset_icons),
                };
                let recorded = &expected["items"][0]["children"];
                json!({ "can_show": true, "items": [{
                    "text": menu::ROOT_LABEL, "zero_width": 0, "enabled": true, "icon": true,
                    "children": dump_all(&case, items, recorded),
                }] })
            }
        };
        normalize(&mut expected);
        let mut actual = actual;
        forget_unread_lists(&mut actual, &expected);
        lists_compared += usize::from(expected.to_string().contains("list_bytes"));
        assert_eq!(actual, expected, "{id}");
        compared += 1;
    }
    println!(
        "compared {compared} of {} cases, {lists_compared} list file(s) byte for byte; \
         recorder failures: {recorder_failures:?}",
        cases.len()
    );
    assert_eq!(cases.len(), 21);
    assert_eq!(recorder_failures, ["menu/many-160"]);
    assert_eq!(lists_compared, 1);
}

#[test]
fn command_line_splitting_follows_the_c_rules() {
    assert_eq!(
        split_command_line(r#"--conversion-preset  "Back\slash\" "C:\m\a.wav""#),
        ["--conversion-preset", r#"Back\slash" C:\m\a.wav"#]
    );
    assert_eq!(
        split_command_line(r#"a "b c" d\\"e f" "g""h" """#),
        ["a", "b c", r"d\e f", "g\"h", ""]
    );
}
