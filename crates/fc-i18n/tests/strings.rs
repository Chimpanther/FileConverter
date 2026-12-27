//! Expected texts are copied by hand from the original `.resx` files.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fc_core::settings::detect_language;
use fc_core::{
    HardwareAcceleration, InputCategory, OutputType, PostConversionAction, Version,
    VideoEncodingSpeed,
};
use fc_i18n::{Key, LANGUAGE_NAMES, LANGUAGES, Language, Strings, english, language_label};

fn resources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("resources")
}

fn originals() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Application/FileConverter/Properties")
}

fn resx_names(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".resx"))
        .collect()
}

#[test]
fn resources_are_byte_identical_to_the_original_files() {
    if !originals().exists() {
        eprintln!("skipped: the original sources are no longer in the tree");
        return;
    }

    let names = resx_names(&originals());
    assert_eq!(names.len(), 29);
    assert_eq!(resx_names(&resources()), names);
    for name in names {
        let original = fs::read(originals().join(&name)).unwrap();
        let copy = fs::read(resources().join(&name)).unwrap();
        assert!(original == copy, "{name} differs from the original");
    }
}

/// `Resources.Designer.cs` is the list of keys the C# code can ask for.
#[test]
fn keys_are_exactly_the_properties_of_the_original_resource_class() {
    let designer = originals().join("Resources.Designer.cs");
    if !designer.exists() {
        eprintln!("skipped: the original sources are no longer in the tree");
        return;
    }

    let source = fs::read_to_string(designer).unwrap();
    let properties: BTreeSet<&str> = source
        .split("ResourceManager.GetString(\"")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0)
        .collect();
    let keys: BTreeSet<&str> = Key::ALL.iter().map(|key| key.name()).collect();
    assert_eq!(keys, properties);
}

#[test]
fn every_key_resolves_for_neutral_and_for_every_language() {
    assert_eq!(Key::ALL.len(), 161);
    let neutral = Strings::for_culture("");
    for key in Key::ALL {
        assert!(!neutral.get(key).is_empty(), "{}", key.name());
        assert_eq!(Key::from_name(key.name()), Some(key));
        for language in LANGUAGES {
            // Only the two known blank translations may be empty.
            let text = Strings::for_culture(language.name).get(key);
            let blank = matches!(
                (language.name, key),
                ("cs-CZ", Key::Close) | ("ko-KR", Key::ApplicationWillTerminateInMultipleSeconds)
            );
            assert_eq!(text.is_empty(), blank, "{} {}", language.name, key.name());
        }
    }
    assert_eq!(Key::from_name("about"), None);
    assert_eq!(Key::from_name("OuputFileNameTemplateSample"), None);
}

#[test]
fn neutral_is_not_the_english_culture() {
    let neutral = Strings::default();
    let english = Strings::for_culture("en");
    assert_eq!(
        neutral.get(Key::ErrorFailedToLaunchFFMPEG),
        "Fail to launch ffmpeg."
    );
    assert_eq!(
        english.get(Key::ErrorFailedToLaunchFFMPEG),
        "Failed to launch ffmpeg."
    );
    // Missing from `Resources.en.resx`.
    assert_eq!(
        english.get(Key::DefaultFolderName),
        neutral.get(Key::DefaultFolderName)
    );
}

#[test]
fn lookup_falls_back_from_specific_to_parent_to_neutral() {
    let done = |culture| Strings::for_culture(culture).get(Key::ConversionStateDone);
    assert_eq!(done("fr-FR"), "Réussi");
    assert_eq!(done("FR-fr"), "Réussi");
    assert_eq!(done("en-US"), "Done");
    // There are no `fr` resources, so a sibling of `fr-FR` gets the neutral text.
    assert_eq!(done("fr-CA"), "Done");
    assert_eq!(done("nb-NO"), "Done");
    assert_eq!(done("sr-Latn-RS"), "Gotovo");
    assert_eq!(done("ja-JP"), done("ja-jp"));
    assert_ne!(done("ja-JP"), "Done");

    assert_eq!(
        format!("{:?}", Strings::for_culture("ru-RU")),
        r#"["ru-RU", "ru"]"#
    );
    assert_eq!(format!("{:?}", Strings::for_culture("en-GB")), r#"["en"]"#);
    assert_eq!(
        format!("{:?}", Strings::for_culture("zh-CN")),
        r#"["zh-CN"]"#
    );
    assert_eq!(format!("{:?}", Strings::for_culture("")), "[]");
}

#[test]
fn a_misspelled_resource_name_falls_back_to_neutral() {
    // de-DE has `OuputFileNameTemplateSample`.
    assert_eq!(
        Strings::for_culture("de-DE").get(Key::OutputFileNameTemplateSample),
        r"C:\Music\Artist\Album\Song.wav"
    );
    assert_eq!(
        Strings::for_culture("fr-FR").get(Key::OutputFileNameTemplateSample),
        r"C:\Musique\Artiste\Album\Chanson.wav"
    );
}

#[test]
fn texts_that_reach_the_disk_keep_their_exact_characters() {
    let archives = |culture| Strings::for_culture(culture).get(Key::ConversionArchives);
    assert_eq!(archives(""), "Conversion Archives");
    assert_eq!(archives("de-DE"), "Umwandlungsarchiv");
    // A Cyrillic letter inside the Latin word, as in the original file.
    assert_eq!(archives("sr-Latn"), "Arhiva konverzaci\u{0458}a");

    for language in LANGUAGES {
        let strings = Strings::for_culture(language.name);
        for key in [
            Key::ConversionArchives,
            Key::DefaultPresetName,
            Key::DefaultFolderName,
            Key::OutputFileNameTemplateSample,
        ] {
            let text = strings.get(key);
            assert!(!text.contains(['\r', '\n']), "{} {text:?}", language.name);
        }
    }
}

#[test]
fn urdu_is_offered_but_shows_the_neutral_strings() {
    let urdu = Strings::for_culture("ur");
    assert!(Language::find("ur").is_some());
    for key in Key::ALL {
        assert_eq!(urdu.get(key), Strings::default().get(key));
    }
}

/// `replace("{0}", ..)` equals `string.Format` only while no other brace
/// syntax exists.
#[test]
fn braces_appear_only_as_the_known_placeholders() {
    for culture in LANGUAGE_NAMES.into_iter().chain([""]) {
        let strings = Strings::for_culture(culture);
        for key in Key::ALL {
            let text = strings.get(key);
            if !text.contains(['{', '}']) {
                continue;
            }

            let rest = match (culture, key) {
                (
                    _,
                    Key::ApplicationWillTerminateInMultipleSeconds
                    | Key::ErrorUnsupportedOutputFormat
                    | Key::ErrorFailToReadCDDrive,
                ) => text.replace("{0}", ""),
                // Never formatted by the original.
                ("ar-EG", Key::ApplicationWillTerminateInOneSecond) => text.replace("{1}", ""),
                _ => text.to_owned(),
            };
            assert!(!rest.contains(['{', '}']), "{culture} {}", key.name());
        }
    }
}

#[test]
fn placeholders_are_filled() {
    let french = Strings::for_culture("fr-FR");
    assert_eq!(
        french.exit_countdown(3.9),
        "L'application se fermera automatiquement dans 3 secondes."
    );
    assert_eq!(
        french.exit_countdown(1.5),
        "L'application se fermera automatiquement dans 1 seconde."
    );
    let neutral = Strings::default();
    assert_eq!(
        neutral.unsupported_output_format(OutputType::Mp3),
        "Unsupported output format 'Mp3'."
    );
    assert_eq!(
        neutral.cannot_read_cd_drive('D'),
        "Fail to read cd drive 'D'."
    );
}

#[test]
fn countdown_thresholds_follow_the_original() {
    let strings = Strings::default();
    let terminating = "The application is terminating.";
    assert_eq!(
        strings.exit_countdown(2.0),
        "The application will automatically terminate in 2 seconds."
    );
    assert_eq!(strings.exit_countdown(0.9), terminating);
    assert_eq!(strings.exit_countdown(-3.0), terminating);
    assert_eq!(strings.exit_countdown(f32::NAN), "");
}

#[test]
fn broken_translations_are_preserved() {
    assert_eq!(
        Strings::for_culture("fa-IR").exit_countdown(5.0),
        "برنامه در 0 ثانیه بسته خواهد شد"
    );
    assert_eq!(Strings::for_culture("ko-KR").exit_countdown(5.0), "");
    assert_eq!(
        Strings::for_culture("ar-EG").exit_countdown(1.0),
        "البرنامج سوف ينتهي تلقائيا في {1} ثانية"
    );
    assert_eq!(Strings::for_culture("cs-CZ").get(Key::Close), "");
}

#[test]
fn enum_values_are_localized_under_the_original_key_names() {
    let neutral = Strings::default();
    // `{TypeName}{Value}Name` with spaces removed (`ObjectToLocalizedString`).
    let by_name = |name: String| neutral.get(Key::from_name(&name.replace(' ', "")).unwrap());

    for category in [
        InputCategory::Audio,
        InputCategory::Video,
        InputCategory::Image,
        InputCategory::AnimatedImage,
        InputCategory::Document,
        InputCategory::Misc,
    ] {
        let name = format!("String{}Name", category.name());
        assert_eq!(neutral.category(category), by_name(name));
    }
    for &action in PostConversionAction::ALL {
        let name = format!("InputPostConversionAction{}Name", action.name());
        assert_eq!(neutral.post_conversion_action(action), by_name(name));
    }
    for &speed in VideoEncodingSpeed::ALL {
        let name = format!("VideoEncodingSpeed{}Name", speed.name());
        assert_eq!(neutral.video_encoding_speed(speed), by_name(name));
    }
    for &mode in HardwareAcceleration::ALL {
        let name = format!("HardwareAccelerationMode{}Name", mode.name());
        assert_eq!(neutral.hardware_acceleration(mode), by_name(name));
    }
}

#[test]
fn change_log_header_joins_the_licence_lines() {
    let header = Strings::default().change_log_header();
    assert!(header.starts_with("**This program is free software**.\nYou can redistribute it"));
    assert!(header.ends_with("for more details.\n\n"));
}

#[test]
fn languages_are_the_resource_cultures_in_name_order() {
    let mut expected: Vec<String> = resx_names(&resources())
        .iter()
        .filter_map(|name| {
            let culture = name.strip_suffix(".resx")?.split_once('.')?.1;
            Some(culture.replace("ja-jp", "ja-JP"))
        })
        .collect();
    expected.sort_by_key(|name| name.to_ascii_lowercase());

    assert_eq!(LANGUAGE_NAMES.to_vec(), expected);
    assert_eq!(LANGUAGE_NAMES.len(), 28);
}

#[test]
fn language_labels_start_with_a_capital() {
    let label = |name| Language::find(name).unwrap().display_name();
    assert_eq!(label("cs-CZ"), "Čeština (Česko)");
    assert_eq!(label("fr-fr"), "Français (France)");
    assert_eq!(label("ru"), "Русский");
    assert_eq!(label("ja-JP"), "日本語 (日本)");

    assert_eq!(language_label("xx", ""), "xx");
    assert_eq!(language_label("xx", "é"), "É");
    assert_eq!(language_label("xx", "ßa"), "ßa");
}

#[test]
fn language_detection_matches_exact_then_parent() {
    assert_eq!(detect_language("fr-FR", &LANGUAGE_NAMES), "fr-FR");
    assert_eq!(detect_language("en-US", &LANGUAGE_NAMES), "en");
    assert_eq!(detect_language("fr-CA", &LANGUAGE_NAMES), "en");
    assert_eq!(detect_language("ru-BY", &LANGUAGE_NAMES), "ru");
    assert_eq!(detect_language("ur-PK", &LANGUAGE_NAMES), "ur");
}

#[test]
fn hard_coded_english_formats() {
    assert_eq!(
        english::window_title(Version::new(3, 0, 0)),
        "File Converter v3.0"
    );
    assert_eq!(
        english::with_error_code("Invalid format.", 0x0B),
        "Invalid format. (code 0xB)"
    );

    let duration = english::duration_in_seconds;
    assert_eq!(duration(0.0, "."), "0 second");
    assert_eq!(duration(1.0, "."), "1 second");
    assert_eq!(duration(f64::from(1.9_f32), ","), "1,9 second");
    assert_eq!(duration(2.0, "."), "2 seconds");
    assert_eq!(duration(0.1 + 0.2, ","), "0,3 second");
    assert_eq!(duration(0.25, "."), "0.3 second");

    assert_eq!(english::editor::bitrate(190.0), "190 kbit/s");
    assert_eq!(english::editor::bitrate(12.5), "13 kbit/s");
}
