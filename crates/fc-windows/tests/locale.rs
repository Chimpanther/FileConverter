//! `template_context` against the culture data .NET reported for the oracle
//! (`tests/golden/locale.json`).
#![cfg(windows)]

use fc_core::template::DateLocale;
use fc_engine::platform::Platform;
use fc_windows::WindowsPlatform;
use serde_json::Value;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden/locale.json"
);

fn fields(locale: &DateLocale) -> Vec<(&'static str, Value)> {
    let DateLocale {
        day_names,
        abbreviated_day_names,
        month_names,
        abbreviated_month_names,
        month_genitive_names,
        abbreviated_month_genitive_names,
        am,
        pm,
        date_separator,
        time_separator,
        short_date,
        long_date,
        short_time,
        long_time,
        full_date_time,
        month_day,
        year_month,
        era,
    } = locale;
    vec![
        ("day_names", day_names.to_vec().into()),
        (
            "abbreviated_day_names",
            abbreviated_day_names.to_vec().into(),
        ),
        ("month_names", month_names.to_vec().into()),
        (
            "abbreviated_month_names",
            abbreviated_month_names.to_vec().into(),
        ),
        ("month_genitive_names", month_genitive_names.to_vec().into()),
        (
            "abbreviated_month_genitive_names",
            abbreviated_month_genitive_names.to_vec().into(),
        ),
        ("am", am.as_str().into()),
        ("pm", pm.as_str().into()),
        ("date_separator", date_separator.as_str().into()),
        ("time_separator", time_separator.as_str().into()),
        ("short_date", short_date.as_str().into()),
        ("long_date", long_date.as_str().into()),
        ("short_time", short_time.as_str().into()),
        ("long_time", long_time.as_str().into()),
        ("full_date_time", full_date_time.as_str().into()),
        ("month_day", month_day.as_str().into()),
        ("year_month", year_month.as_str().into()),
        ("era", era.as_str().into()),
    ]
}

/// Every value that differs, as `culture field: windows / recorded`.
#[test]
fn locale_data_matches_the_recorded_cultures() {
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(GOLDEN).expect("golden file")).expect("JSON");
    assert!(!cases.is_empty());
    let mut differences = Vec::new();
    let mut compared = 0;
    for case in &cases {
        let culture = case["culture"].as_str().expect("culture");
        let locale = WindowsPlatform.template_context(culture).locale;
        for (name, actual) in fields(&locale) {
            compared += 1;
            let expected = &case["expected"][name];
            if actual != *expected {
                differences.push(format!("{culture} {name}: {actual} / {expected}"));
            }
        }
    }
    println!(
        "{compared} values compared, {} differ\n{}",
        differences.len(),
        differences.join("\n")
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
