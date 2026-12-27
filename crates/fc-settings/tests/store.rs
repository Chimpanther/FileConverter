//! The flows on disk, in disposable folders.

use std::fs;
use std::path::{Path, PathBuf};

use fc_core::{ConversionPreset, OutputType, Settings};
use fc_settings::{
    Error, LoadContext, LoadError, Registry, SettingsStore, export_presets, import_presets,
    preset_references, read_presets, read_settings, read_text, write_presets, write_settings,
};

const CULTURES: [&str; 2] = ["en", "fr-FR"];

fn context() -> LoadContext<'static> {
    LoadContext::new("en-US", &CULTURES)
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn shipped_defaults() -> String {
    read_text(&repository().join("Application/FileConverter/Settings.default.xml"))
        .expect("shipped defaults")
}

/// An empty user folder (not yet created) and an application folder with the
/// shipped defaults.
fn store() -> (tempfile::TempDir, SettingsStore) {
    let root = tempfile::tempdir().expect("temporary folder");
    let application = root.path().join("application Ω");
    fs::create_dir_all(&application).expect("application folder");
    fs::write(application.join("Settings.default.xml"), shipped_defaults()).expect("defaults");
    let store = SettingsStore::new(root.path().join("user æ"), application);
    (root, store)
}

fn write_user(store: &SettingsStore, xml: &str) {
    let path = store.user_settings_path();
    fs::create_dir_all(path.parent().expect("parent")).expect("user folder");
    fs::write(path, xml).expect("user settings");
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn the_shipped_defaults_keep_their_presets_through_a_round_trip() {
    let source = shipped_defaults();
    let settings = read_settings(&source, &context()).expect("defaults load");
    assert_eq!(settings.presets.len(), 76);

    let written = write_settings(&settings).expect("serialise");
    assert_eq!(
        read_settings(&written, &context()).expect("reload"),
        settings
    );

    // Every preset element of the shipped file is reproduced line for line;
    // only the order of the global options changes.
    let preset_lines = |text: &str| -> Vec<String> {
        let mut inside = false;
        let mut lines = Vec::new();
        for line in text.lines() {
            inside |= line.trim_start().starts_with("<ConversionPreset ");
            if inside {
                lines.push(line.trim().to_owned());
            }
            inside &= line.trim() != "</ConversionPreset>";
        }
        lines
    };
    assert_eq!(preset_lines(&written), preset_lines(&source));

    let references = preset_references(&source).expect("references");
    assert_eq!(references.len(), 76);
    for (reference, preset) in references.iter().zip(&settings.presets) {
        assert_eq!(reference.full_name, preset.full_name());
        assert_eq!(reference.input_types, preset.input_types);
    }
}

#[test]
fn the_preset_samples_round_trip() {
    let mut samples = 0;
    for entry in fs::read_dir(repository().join("PresetSamples")).expect("samples") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|extension| extension != "xml") {
            continue;
        }
        let presets = import_presets(&path, "New preset").expect("sample imports");
        assert_eq!(presets.len(), 1, "{}", path.display());
        let exported = write_presets(&presets).expect("serialise");
        assert_eq!(
            read_presets(&exported, "New preset").expect("reimport"),
            presets
        );
        samples += 1;
    }
    assert_eq!(samples, 3);
}

#[test]
fn export_and_import_keep_full_names_and_order() {
    let (root, _) = store();
    let path = root.path().join("out é.xml");
    let presets = vec![
        ConversionPreset::new("To Mp3", OutputType::Mp3, &["wav"]),
        {
            let mut nested = ConversionPreset::new("x", OutputType::Png, &["bmp"]);
            nested.set_full_name("Images/Small/x");
            nested
        },
    ];
    export_presets(&path, &presets).expect("export");
    assert_eq!(
        import_presets(&path, "New preset").expect("import"),
        presets
    );
}

#[test]
fn without_a_user_file_the_defaults_load_and_nothing_is_written() {
    let (_root, store) = store();
    let settings = store.load(&context()).expect("defaults");
    assert_eq!(settings.presets.len(), 76);
    assert!(!store.user_settings_path().exists());
}

#[test]
fn a_corrupt_user_file_is_reported_and_left_alone() {
    let (_root, store) = store();
    write_user(&store, "<Settings><oops");

    let error = store.load(&context()).expect_err("corrupt");
    assert!(matches!(
        error,
        LoadError::CorruptUserSettings(Error::File { .. })
    ));
    assert_eq!(
        fs::read_to_string(store.user_settings_path()).expect("file"),
        "<Settings><oops"
    );

    // The user answers yes.
    store.delete_user_settings().expect("delete");
    store.delete_user_settings().expect("deleting nothing");
    assert_eq!(store.load(&context()).expect("defaults").presets.len(), 76);
}

#[test]
fn missing_and_broken_defaults_are_told_apart() {
    let root = tempfile::tempdir().expect("temporary folder");
    let store = SettingsStore::new(root.path().join("user"), root.path());
    assert!(matches!(
        store.load(&context()),
        Err(LoadError::MissingDefaultSettings { .. })
    ));
    fs::write(store.default_settings_path(), "<Nope/>").expect("defaults");
    assert!(matches!(
        store.load(&context()),
        Err(LoadError::InvalidDefaultSettings(_))
    ));

    // Post-installation changes nothing then, not even a corrupt user file.
    write_user(&store, "junk");
    assert!(store.post_install(&context()).is_err());
    assert_eq!(
        fs::read_to_string(store.user_settings_path()).expect("file"),
        "junk"
    );
}

#[test]
fn saving_replaces_the_file_and_leaves_no_temporary() {
    let (_root, store) = store();
    let mut settings = store.load(&context()).expect("defaults");
    store
        .save(&settings)
        .expect("first save creates the folder");
    settings.max_simultaneous_conversions = 5;
    store.save(&settings).expect("second save replaces");

    assert_eq!(store.load(&context()).expect("reload"), settings);
    let folder = store.user_settings_path();
    let folder = folder.parent().expect("parent");
    assert_eq!(file_names(folder), ["Settings.user.xml"]);
}

#[test]
fn a_save_that_cannot_serialise_keeps_the_previous_file() {
    let (_root, store) = store();
    let mut settings = store.load(&context()).expect("defaults");
    store.save(&settings).expect("save");
    let before = fs::read(store.user_settings_path()).expect("file");

    settings.presets[0].name = "bad\u{1}".to_owned();
    assert!(matches!(
        store.save(&settings),
        Err(Error::Unwritable('\u{1}'))
    ));
    assert_eq!(fs::read(store.user_settings_path()).expect("file"), before);
}

#[test]
fn a_save_that_cannot_replace_reports_and_cleans_up() {
    let (_root, store) = store();
    // A folder where the file belongs cannot be replaced by it.
    fs::create_dir_all(store.user_settings_path().join("child")).expect("folder");

    let result = store.save(&Settings::default());
    assert!(matches!(result, Err(Error::Io { .. })));
    let folder = store.user_settings_path();
    let folder = folder.parent().expect("parent");
    assert_eq!(file_names(folder), ["Settings.user.xml"]);
}

#[test]
fn an_old_file_is_migrated_and_saved_at_once() {
    let (_root, store) = store();
    write_user(
        &store,
        r#"<Settings SerializationVersion="3"><ConversionPreset Name="I" OutputType="Jpg">
           <InputTypes>PNG</InputTypes><Settings Key="ImageScale" Value="0,5" />
           </ConversionPreset></Settings>"#,
    );
    let settings = store.load(&context()).expect("load");
    assert_eq!(settings.serialization_version, 4);
    let saved = fs::read_to_string(store.user_settings_path()).expect("file");
    assert!(saved.contains(r#"<Settings Key="ImageScale" Value="0.5" />"#));
    assert!(saved.contains("<InputTypes>png</InputTypes>"));
}

#[test]
fn the_explorer_view_falls_back_to_the_defaults() {
    let (_root, store) = store();
    assert_eq!(store.preset_references().expect("defaults").len(), 76);

    write_user(&store, "<Settings><oops");
    assert_eq!(store.preset_references().expect("defaults").len(), 76);

    // Values the application rejects do not matter here.
    write_user(
        &store,
        r#"<Settings><CheckUpgradeAtStartup>True</CheckUpgradeAtStartup>
           <ConversionPreset Name="Mine" OutputType="Nope" /></Settings>"#,
    );
    let references = store.preset_references().expect("user file");
    assert_eq!(references.len(), 1);
    assert_eq!(references[0].full_name, "Mine");
    assert!(references[0].input_types.is_empty());

    fs::remove_file(store.default_settings_path()).expect("remove");
    write_user(&store, "junk");
    assert!(store.preset_references().is_err());
}

#[test]
fn the_registry_file_is_saved_and_loaded() {
    let (_root, store) = store();
    assert_eq!(store.load_registry().expect("none"), Registry::default());

    let mut registry = Registry::default();
    registry.set_last_update_check_date(133_000_000_000_000_000);
    registry.set_import_initial_folder(r"C:\Users\Zoë\Documents");
    registry.set_last_update_check_date(133_000_000_000_000_001);
    store.save_registry(&registry).expect("save");

    let loaded = store.load_registry().expect("load");
    assert_eq!(loaded, registry);
    assert_eq!(
        loaded.last_update_check_date(),
        Some(133_000_000_000_000_001)
    );
    assert_eq!(
        loaded.import_initial_folder(),
        Some(r"C:\Users\Zoë\Documents")
    );
    assert_eq!(loaded.get("Absent"), None);

    fs::write(store.registry_path(), "<Registry").expect("corrupt");
    assert!(store.load_registry().is_err());
}

/// The Explorer extension reads the settings inside `explorer.exe`, so no input
/// may panic or exhaust the stack.
#[test]
fn damaged_documents_are_rejected_without_crashing() {
    let source = r#"<?xml version="1.0"?><Settings a="&amp;"><ApplicationLanguageName>e<![CDATA[n]]><!--c-->
        </ApplicationLanguageName><ConversionPreset Name="a/b" OutputType="Mp3"><InputTypes>&#x41;é</InputTypes>
        <Settings Key="AudioBitrate" Value="1"/></ConversionPreset><Entry Key="k">v<x/></Entry></Settings>"#;
    let read_all = |text: &str| {
        let _ = read_settings(text, &context());
        let _ = preset_references(text);
        let _ = read_presets(text, "n");
        let _ = Registry::from_xml(text);
        let _ = fc_settings::read_version_file(text);
    };

    for (index, _) in source.char_indices() {
        read_all(&source[..index]);
        read_all(&source[index..]);
        for replacement in ["<", ">", "&", "\"", "/", "]]>", "\u{1}"] {
            let mut damaged = source.to_owned();
            damaged.insert_str(index, replacement);
            read_all(&damaged);
        }
    }

    let depth = 200_000;
    let deep = format!(
        "<Settings>{}{}</Settings>",
        "<a>".repeat(depth),
        "</a>".repeat(depth)
    );
    assert!(preset_references(&deep).expect("well-formed").is_empty());
}
