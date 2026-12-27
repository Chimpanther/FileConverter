//! Differential tests against behaviour recorded from the original C# code.

use std::path::PathBuf;

use fc_core::category::{COMPATIBLE_INPUT_EXTENSIONS, InputCategory, OfficeApp};
use fc_core::ffmpeg::{self, PlanInput};
use fc_core::progress::{LineEvent, ProgressParser};
use fc_core::route::{JobKind, job_kind};
use fc_core::template::{self, DateLocale, KnownFolders, LocalTime, TemplateContext};
use fc_core::{ConversionPreset, HardwareAcceleration, OutputType, Version, winpath};
use serde_json::{Value, json};

fn golden(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let cases: Vec<Value> = serde_json::from_str(&text).expect("golden JSON");
    assert!(!cases.is_empty(), "no cases in {name}");
    cases
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("missing '{key}' in {value}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().expect("string").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn output_type(value: &Value) -> OutputType {
    text(value, "output_type").parse().expect("output type")
}

/// Mirrors the oracle's preset construction.
fn preset(case: &Value) -> ConversionPreset {
    let inputs = strings(&case["inputs"]);
    let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    let mut preset = ConversionPreset::new("Test preset", output_type(case), &inputs);
    if let Some(settings) = case["settings"].as_object() {
        for (key, value) in settings {
            preset
                .settings
                .set(key, value.as_str().expect("string setting"));
        }
    }
    if let Some(template) = case["template"].as_str() {
        preset.output_file_name_template = Some(template.to_owned());
    }
    preset
}

/// Collects mismatches so one run reports all of them.
#[derive(Default)]
struct Report {
    compared: usize,
    differences: Vec<String>,
}

impl Report {
    fn check(&mut self, id: &str, expected: &Value, actual: &Value) {
        self.compared += 1;
        if expected != actual {
            self.differences.push(format!(
                "{id}\n  original: {expected}\n  rust:     {actual}"
            ));
        }
    }

    fn finish(self, label: &str) {
        println!(
            "{label}: {} compared, {} differences",
            self.compared,
            self.differences.len()
        );
        let shown: Vec<_> = self.differences.iter().take(25).cloned().collect();
        assert!(
            self.differences.is_empty(),
            "{label}: {} of {} differ\n{}",
            self.differences.len(),
            self.compared,
            shown.join("\n")
        );
    }
}

#[test]
fn categories_and_compatibility() {
    let case = &golden("classify")[0];
    let expected = &case["expected"];
    let mut report = Report::default();
    for (extension, info) in expected["extensions"].as_object().expect("object") {
        let category = InputCategory::of(extension);
        let office = OfficeApp::for_extension(extension).map_or("None", OfficeApp::name);
        let outputs: Vec<&str> = OutputType::ALL
            .iter()
            .filter(|o| category.accepts(**o))
            .map(|o| o.name())
            .collect();
        report.check(
            extension,
            info,
            &json!({"category": category.name(), "office": office, "outputs": outputs}),
        );
    }
    report.check(
        "list",
        &expected["compatible_inputs"],
        &json!(COMPATIBLE_INPUT_EXTENSIONS.as_slice()),
    );
    report.finish("classify");
}

#[test]
fn default_settings() {
    let mut report = Report::default();
    for case in golden("defaults") {
        let inputs = strings(&case["inputs"]);
        let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        for (name, expected) in case["expected"].as_object().expect("object") {
            let preset = ConversionPreset::new("x", name.parse().expect("type"), &inputs);
            let settings: Vec<[&str; 2]> = preset.settings.iter().map(|(k, v)| [k, v]).collect();
            report.check(
                &format!("{}/{name}", text(&case, "id")),
                expected,
                &json!({
                    "settings": settings,
                    "inputs": preset.input_types,
                    "template": preset.output_file_name_template,
                }),
            );
        }
    }
    report.finish("defaults");
}

fn array<const N: usize>(value: &Value) -> [String; N] {
    strings(value)
        .try_into()
        .unwrap_or_else(|v| panic!("expected {N} entries: {v:?}"))
}

fn locale(culture: &str) -> DateLocale {
    let cases = golden("locale");
    let data = &cases
        .iter()
        .find(|c| c["culture"] == culture)
        .unwrap_or_else(|| panic!("no locale data for {culture}"))["expected"];
    let s = |key: &str| text(data, key).to_owned();
    DateLocale {
        day_names: array(&data["day_names"]),
        abbreviated_day_names: array(&data["abbreviated_day_names"]),
        month_names: array(&data["month_names"]),
        abbreviated_month_names: array(&data["abbreviated_month_names"]),
        month_genitive_names: array(&data["month_genitive_names"]),
        abbreviated_month_genitive_names: array(&data["abbreviated_month_genitive_names"]),
        am: s("am"),
        pm: s("pm"),
        date_separator: s("date_separator"),
        time_separator: s("time_separator"),
        short_date: s("short_date"),
        long_date: s("long_date"),
        short_time: s("short_time"),
        long_time: s("long_time"),
        full_date_time: s("full_date_time"),
        month_day: s("month_day"),
        year_month: s("year_month"),
        era: s("era"),
    }
}

/// The oracle records the clock just before each call, to the second.
fn local_time(stamp: &str) -> LocalTime {
    let part = |range: std::ops::Range<usize>| stamp[range].parse::<u16>().expect("number");
    LocalTime {
        year: part(0..4),
        month: part(5..7) as u8,
        day: part(8..10) as u8,
        hour: part(11..13) as u8,
        minute: part(14..16) as u8,
        second: part(17..19) as u8,
        millisecond: 0,
        utc_offset_minutes: 0,
    }
}

#[test]
fn output_templates() {
    let mut report = Report::default();
    let mut skipped_clock = 0;
    for case in golden("template") {
        let id = text(&case, "id");
        let template = case["template"].as_str();
        let culture = case["culture"].as_str().unwrap_or("en-US");
        // Sub-second and time-zone output cannot be reproduced from the record.
        if template.is_some_and(|t| t.contains("fff") || t.contains("zz") || t.contains("(d:o)")) {
            skipped_clock += 1;
            continue;
        }

        let expected = &case["expected"];
        let now = expected["now"]
            .as_str()
            .map_or_else(|| local_time("2026-12-27T00:00:00"), local_time);
        let context = TemplateContext {
            folders: KnownFolders {
                documents: r"C:\users\root\Documents".into(),
                music: r"C:\users\root\Music".into(),
                videos: r"C:\users\root\Videos".into(),
                pictures: r"C:\users\root\Pictures".into(),
            },
            now,
            locale: locale(culture),
        };
        let result = template::output_path(
            text(&case, "input"),
            output_type(&case),
            template,
            case["index"].as_u64().unwrap_or(1) as usize,
            case["count"].as_u64().unwrap_or(1) as usize,
            &context,
        );
        let actual = match &result {
            Ok(path) => json!({"path": path, "valid": winpath::is_valid(path)}),
            Err(template::TemplateError::InvalidDateFormat(_)) => json!("FormatException"),
            Err(other) => json!(other.to_string()),
        };
        let expected = if expected["exception"].is_string() {
            expected["exception"].clone()
        } else {
            json!({"path": expected["path"], "valid": expected["valid"]})
        };
        report.check(id, &expected, &actual);
    }
    println!("skipped {skipped_clock} cases that depend on sub-second time or time zone");
    report.finish("template");
}

#[test]
fn path_inspection() {
    let mut report = Report::default();
    for case in golden("path_info") {
        let path = text(&case, "path");
        let expected = &case["expected"];
        let id = text(&case, "id");
        report.check(
            &format!("{id} valid {path:?}"),
            &expected["valid"],
            &json!(winpath::is_valid(path)),
        );
        let drive = winpath::drive_root(path).unwrap_or("");
        report.check(
            &format!("{id} drive {path:?}"),
            &expected["drive_letter"],
            &json!(drive),
        );
        report.check(
            &format!("{id} file name {path:?}"),
            &expected["file_name"],
            // The original takes everything after the last backslash.
            &json!(path.rsplit('\\').next()),
        );
    }
    report.finish("path_info");
}

#[test]
fn unique_names() {
    let mut report = Report::default();
    for case in golden("unique") {
        let files = strings(&case["files"]);
        let reserved = strings(&case["blacklist"]);
        // Existence checks on Windows ignore case.
        let result = winpath::unique_path(text(&case, "path"), &reserved, |candidate| {
            files.iter().any(|f| f.eq_ignore_ascii_case(candidate))
        });
        report.check(text(&case, "id"), &case["expected"]["name"], &json!(result));
    }
    report.finish("unique");
}

#[test]
fn job_routing() {
    let mut report = Report::default();
    for case in golden("factory") {
        let kind = job_kind(text(&case, "input"), output_type(&case));
        let name = match kind {
            Ok(JobKind::CdTrack) => "ConversionJob_ExtractCDA",
            Ok(JobKind::Office(OfficeApp::Word)) => "ConversionJob_Word",
            Ok(JobKind::Office(OfficeApp::Excel)) => "ConversionJob_Excel",
            Ok(JobKind::Office(OfficeApp::PowerPoint)) => "ConversionJob_PowerPoint",
            Ok(JobKind::Icon) => "ConversionJob_Ico",
            Ok(JobKind::Gif) => "ConversionJob_Gif",
            Ok(JobKind::ImageMagick) => "ConversionJob_ImageMagick",
            Ok(JobKind::Ffmpeg) => "ConversionJob_FFMPEG",
            Err(_) => "error",
        };
        report.check(text(&case, "id"), &case["expected"]["job"], &json!(name));
    }
    report.finish("factory");
}

fn hardware(case: &Value) -> HardwareAcceleration {
    HardwareAcceleration::from_name(case["hwaccel"].as_str().unwrap_or("Off")).expect("hwaccel")
}

#[test]
fn ffmpeg_command_lines() {
    let mut report = Report::default();
    for case in golden("ffmpeg") {
        let preset = preset(&case);
        let input = text(&case, "input");
        let output = text(&case, "output");
        let extension = winpath::extension_without_dot(input);
        let compatible = InputCategory::of(extension).accepts(preset.output_type());
        let palette = format!(r"%TEMP%\{}", ffmpeg::palette_file_name(input));

        let actual = if !compatible {
            json!({
                "state": "Failed",
                "error": "The input file type is not compatible with the selected output file type.",
                "passes": [],
            })
        } else {
            match ffmpeg::plan(
                &preset,
                PlanInput {
                    input,
                    output,
                    hardware: hardware(&case),
                    palette_path: &palette,
                },
            ) {
                Ok(plan) => json!({
                    "state": "Ready",
                    "error": "",
                    "passes": plan.passes.iter().map(|p| json!({
                        "name": p.name.text(),
                        "args": p.arguments,
                        "delete": p.delete_afterwards.clone().unwrap_or_default(),
                    })).collect::<Vec<_>>(),
                }),
                Err(_) => json!({
                    "state": "Failed",
                    "error": "Error during conversion job initialization.",
                    "passes": [],
                }),
            }
        };
        report.check(text(&case, "id"), &case["expected"], &actual);
    }
    report.finish("ffmpeg");
}

#[test]
fn ffmpeg_output_parsing() {
    let mut report = Report::default();
    for case in golden("parse") {
        let input = text(&case, "input");
        let output = text(&case, "output");
        let mut parser = ProgressParser::default();
        let mut progress = 0.0_f32;
        let mut error: Option<String> = None;
        let steps: Vec<(f32, bool, String)> = strings(&case["lines"])
            .iter()
            .map(|line| {
                match parser.line(line, input, output) {
                    LineEvent::Progress(value) => progress = value,
                    LineEvent::Error => {
                        error.get_or_insert_with(|| line.clone());
                    }
                    LineEvent::Nothing => {}
                }
                (progress, error.is_some(), error.clone().unwrap_or_default())
            })
            .collect();

        let expected = case["expected"]["steps"].as_array().expect("steps");
        assert_eq!(expected.len(), steps.len());
        for (index, (want, (progress, failed, message))) in expected.iter().zip(steps).enumerate() {
            let id = format!("{} line {index}", text(&case, "id"));
            let want_progress = want["progress"].as_f64().expect("progress") as f32;
            report.check(
                &id,
                &json!([
                    (want_progress * 1e4).round(),
                    want["state"] == "Failed",
                    want["error"]
                ]),
                &json!([(progress * 1e4).round(), failed, message]),
            );
        }
    }
    report.finish("parse");
}

#[test]
fn versions() {
    let mut report = Report::default();
    for case in golden("version") {
        let version = |key: &str| {
            let part = |i: usize| case[key][i].as_i64().expect("int") as i32;
            Version::new(part(0), part(1), part(2))
        };
        let (a, b) = (version("a"), version("b"));
        report.check(
            text(&case, "id"),
            &case["expected"],
            &json!({"compare": a.cmp(&b) as i32, "a": a.to_string(), "b": b.to_string()}),
        );
    }
    report.finish("version");
}

#[test]
fn line_splitting_handles_bare_carriage_returns() {
    let mut lines = Vec::new();
    let mut splitter = fc_core::progress::LineSplitter::default();
    splitter.feed(b"a\rb\r", |l| lines.push(l.to_owned()));
    splitter.feed(b"\nc\n\nd", |l| lines.push(l.to_owned()));
    splitter.finish(|l| lines.push(l.to_owned()));
    assert_eq!(lines, ["a", "b", "c", "", "d"]);
}
