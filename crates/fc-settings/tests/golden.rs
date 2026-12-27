//! Differential tests against the original C# code.
//!
//! `../../tests/golden/` was recorded by `tests/oracle`; `golden/probe.json` by
//! `probe/record.sh`. Every case is compared; the cases that are expected to
//! differ are listed with the reason, and a listed case that stops differing
//! fails the test too.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fc_settings::{
    LoadContext, LoadError, Registry, SettingsStore, decode, preset_references, read_presets,
    read_settings, read_version_file, write_presets, write_settings,
};
use serde_json::{Value, json};

/// The cultures the oracle installed translations for.
const CULTURES: [&str; 28] = [
    "ar-EG", "cs-CZ", "de-DE", "el-GR", "en", "es-ES", "fa-IR", "fr-FR", "he-IL", "hi-IN", "hu-HU",
    "id-ID", "it-IT", "ja-JP", "ko-KR", "pl-PL", "pt-BR", "pt-PT", "ru", "ru-RU", "sr-Cyrl",
    "sr-Latn", "sv-SE", "tr-TR", "ur", "vi-VN", "zh-CN", "zh-TW",
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cases(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let cases: Vec<Value> = serde_json::from_str(&text).expect("golden JSON");
    assert!(!cases.is_empty(), "no cases in {}", path.display());
    cases
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("missing '{key}' in {value}"))
}

fn bytes(value: &Value) -> Value {
    value.as_str().map_or(Value::Null, |encoded| {
        let bytes = STANDARD.decode(encoded).expect("base64");
        Value::from(String::from_utf8(bytes).expect("the original writes UTF-8"))
    })
}

fn file(path: &Path) -> Value {
    fs::read(path).map_or(Value::Null, |bytes| {
        Value::from(String::from_utf8(bytes).expect("UTF-8"))
    })
}

/// Collects results so one run reports every mismatch.
struct Report {
    expected_to_differ: &'static [(&'static str, &'static str)],
    compared: usize,
    divergences: Vec<String>,
    differences: Vec<String>,
}

impl Report {
    fn new(expected_to_differ: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            expected_to_differ,
            compared: 0,
            divergences: Vec::new(),
            differences: Vec::new(),
        }
    }

    fn check(&mut self, id: &str, original: &Value, port: &Value) {
        self.compared += 1;
        let listed = self.expected_to_differ.iter().find(|(case, _)| *case == id);
        match (listed, original == port) {
            (None, true) => {}
            (Some((_, reason)), false) => self.divergences.push(format!("{id}: {reason}")),
            (Some(_), true) => self
                .differences
                .push(format!("{id}: listed as divergent but identical")),
            (None, false) => {
                let (original, port) = (original.to_string(), port.to_string());
                // Show both from shortly before the first difference.
                let same = original
                    .chars()
                    .zip(port.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                let excerpt = |s: &str| -> String {
                    s.chars().skip(same.saturating_sub(40)).take(160).collect()
                };
                self.differences.push(format!(
                    "{id} (at {same})\n  original: {}\n  port:     {}",
                    excerpt(&original),
                    excerpt(&port)
                ));
            }
        }
    }

    fn finish(self, label: &str) {
        println!(
            "{label}: {} compared, {} identical, {} intended divergences, {} differences",
            self.compared,
            self.compared - self.divergences.len() - self.differences.len(),
            self.divergences.len(),
            self.differences.len()
        );
        for divergence in &self.divergences {
            println!("  divergence {divergence}");
        }
        assert!(
            self.differences.is_empty(),
            "{label}:\n{}",
            self.differences.join("\n")
        );
        assert_eq!(
            self.divergences.len(),
            self.expected_to_differ.len(),
            "{label}: a listed divergence has no case"
        );
    }
}

/// A user and an application folder, as the oracle sets them up.
struct Install {
    _root: tempfile::TempDir,
    store: SettingsStore,
}

fn install(case: &Value) -> Install {
    let root = tempfile::tempdir().expect("temporary folder");
    let user = root.path().join("user");
    let application = root.path().join("application");
    fs::create_dir_all(&user).expect("user folder");
    fs::create_dir_all(&application).expect("application folder");
    fs::copy(
        repository().join("Application/FileConverter/Settings.default.xml"),
        application.join("Settings.default.xml"),
    )
    .expect("default settings");
    let store = SettingsStore::new(user, application);
    if let Some(xml) = case["user_xml"].as_str() {
        fs::write(store.user_settings_path(), xml).expect("user settings");
    }
    Install { _root: root, store }
}

const V10: &str = "a settings file without presets loads (DECISIONS V10)";

#[test]
fn load() {
    let mut report = Report::new(&[
        ("load/empty", V10),
        ("load/duration-high", V10),
        ("load/duration-negative", V10),
        ("load/bool-numeric", V10),
        ("load/language-nosatellite", V10),
        ("load/language-empty", V10),
        ("load/culture-fr-FR", V10),
        ("load/culture-fr-CA", V10),
        ("load/culture-nb-NO", V10),
        ("load/culture-pt-BR", V10),
        ("load/culture-zh-HK", V10),
        ("load/culture-ru-RU", V10),
        ("load/culture-sr-Cyrl-RS", V10),
        ("load/culture-en-US", V10),
        ("load/culture-ja-JP", V10),
        ("load/culture-ur-PK", V10),
        (
            "load/language-unknown",
            "also has no presets (V10); any well-formed tag is a culture on Windows 10",
        ),
    ]);

    for case in cases(&repository().join("tests/golden/load.json")) {
        let install = install(&case);
        let context = LoadContext::new(case["culture"].as_str().unwrap_or("en-US"), &CULTURES);
        let loaded = install.store.load(&context);
        let prompted = matches!(loaded, Err(LoadError::CorruptUserSettings(_)));
        let settings = loaded.ok();
        let dump = settings
            .as_ref()
            .map(|s| write_settings(s).expect("loaded settings serialise"));

        let expected = &case["expected"];
        report.check(
            text(&case, "id"),
            &json!({
                "loaded": expected["loaded"],
                "dump": bytes(&expected["dump"]),
                "language": expected["language"],
                "user_file_after": bytes(&expected["user_file_after"]),
                "prompted": expected["prompted"],
            }),
            &json!({
                "loaded": settings.is_some(),
                "dump": dump,
                "language": settings.as_ref().and_then(|s| s.language.clone()),
                "user_file_after": file(&install.store.user_settings_path()),
                "prompted": prompted,
            }),
        );
    }
    report.finish("load");
}

#[test]
fn post_install() {
    let mut report = Report::new(&[(
        "post_install/globals",
        "the user file has no presets, so the original deletes it and loses the \
         user's options; the port loads it and keeps them (V10)",
    )]);

    for case in cases(&repository().join("tests/golden/post_install.json")) {
        let install = install(&case);
        let context = LoadContext::new("en-US", &CULTURES);
        // The original loads first; the oracle answers "no" to its question.
        let _ = install.store.load(&context);
        let ok = install.store.post_install(&context).is_ok();

        report.check(
            text(&case, "id"),
            &json!({
                "ok": case["expected"]["ok"],
                "user_file_after": bytes(&case["expected"]["user_file_after"]),
            }),
            &json!({"ok": ok, "user_file_after": file(&install.store.user_settings_path())}),
        );
    }
    report.finish("post_install");
}

/// The one difference in `post_install/globals` is the two options V10 keeps.
#[test]
fn post_install_keeps_the_options_of_a_file_without_presets() {
    let all = cases(&repository().join("tests/golden/post_install.json"));
    let case = all
        .iter()
        .find(|case| case["id"] == "post_install/globals")
        .expect("case");
    let install = install(case);
    let context = LoadContext::new("en-US", &CULTURES);
    install.store.post_install(&context).expect("post install");

    let original = bytes(&case["expected"]["user_file_after"]);
    let expected = original
        .as_str()
        .expect("text")
        .replace(
            "<MaximumNumberOfSimultaneousConversions>2<",
            "<MaximumNumberOfSimultaneousConversions>3<",
        )
        .replace(
            "<CheckUpgradeAtStartup>true<",
            "<CheckUpgradeAtStartup>false<",
        );
    assert_eq!(file(&install.store.user_settings_path()), expected);
}

/// What the port does with one probe document, in the probe's result shape.
fn run_probe(case: &Value) -> Value {
    fn written(result: Result<String, fc_settings::Error>) -> Value {
        match result {
            Ok(output) => json!({"ok": true, "output": output}),
            Err(_) => json!({"ok": false}),
        }
    }

    let input = STANDARD.decode(text(case, "input")).expect("base64");
    let xml = decode(&input);
    match text(case, "kind") {
        "settings" => {
            let culture = case["culture"].as_str().unwrap_or("en-US");
            let context = LoadContext::new(culture, &CULTURES);
            written(read_settings(&xml, &context).and_then(|s| write_settings(&s)))
        }
        "presets" => written(read_presets(&xml, "New preset").and_then(|p| write_presets(&p))),
        "registry" => written(Registry::from_xml(&xml).and_then(|r| r.to_xml())),
        "version" => match read_version_file(&xml) {
            Ok(file) => json!({
                "ok": true,
                "latest": [file.latest.major, file.latest.minor, file.latest.patch],
                "url": file.url,
            }),
            Err(_) => json!({"ok": false}),
        },
        "refs" => match preset_references(&xml) {
            Ok(references) => json!({
                "ok": true,
                "refs": references
                    .iter()
                    .map(|r| json!({"name": r.full_name, "inputs": r.input_types}))
                    .collect::<Vec<_>>(),
            }),
            Err(_) => json!({"ok": false}),
        },
        other => panic!("unknown kind {other}"),
    }
}

/// The recorded result, reduced to what the port is compared on.
fn recorded(expected: &Value) -> Value {
    if expected["ok"] == false {
        // Exception types have no counterpart.
        return json!({"ok": false});
    }
    let mut result = expected.clone();
    if result.get("output").is_some() {
        result["output"] = bytes(&expected["output"]);
    }
    let references = result.get_mut("refs").and_then(Value::as_array_mut);
    for reference in references.into_iter().flatten() {
        // The original has null where the port has an empty value (V9).
        if reference["name"].is_null() {
            reference["name"] = json!("");
        }
        if reference["inputs"].is_null() {
            reference["inputs"] = json!([]);
        }
    }
    result
}

#[test]
fn probe() {
    let mut report = Report::new(&[
        ("settings/empty-pair", V10),
        ("settings/empty-self-closing", V10),
        (
            "settings/language-3",
            "'xx-ZZ': Windows 10 accepts any well-formed tag; Wine does not",
        ),
        (
            "settings/language-15",
            "'ZH-HANT-tw': Wine renames it to zh-TW; the port keeps zh-Hant-TW",
        ),
        (
            "settings/language-20",
            "'iv' is well-formed; the invariant culture's code is not special-cased",
        ),
    ]);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/probe.json");
    for case in cases(&path) {
        report.check(
            text(&case, "id"),
            &recorded(&case["expected"]),
            &run_probe(&case),
        );
    }
    report.finish("probe");
}
