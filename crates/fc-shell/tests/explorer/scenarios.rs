//! What is checked against the loaded DLL.

use std::ffi::{OsStr, OsString, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use FileConverterExtension::icon::{self, Icon};
use FileConverterExtension::menu;
use base64::Engine as _;
use serde_json::{Value, json};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{GetObjectW, HGDIOBJ};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, CMF_EXPLORE, CMF_NORMAL, GCS_HELPTEXTA, GCS_HELPTEXTW, GCS_VALIDATEW,
    GCS_VERBW, IContextMenu, IShellExtInit,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, HMENU, InsertMenuW, MF_BYPOSITION, MF_STRING,
};
use windows_core::{GUID, IUnknown, Interface, PSTR, w};
use windows_registry::CURRENT_USER;

use crate::host::{self, Extension, Line};
use crate::support::{golden_cases, split_command_line, strings};

const SETTINGS_KEY: &str = r"Software\FileConverter";
const FIRST_ID: u32 = 100;
const LAST_ID: u32 = 0x7FFF;
const LIST_NAME: &str = "file-converter-input-list.txt";
/// The folders of `C:\` the scenarios create: those of the recorded paths, so
/// that command lines have the recorded lengths, and one of their own.
const FOLDERS: [&str; 4] = [r"C:\m", r"C:\music", r"C:\my pictures", r"C:\fcs-test"];

// ---------------------------------------------------------------- running

#[derive(Default)]
struct Report {
    passed: usize,
    failed: Vec<String>,
}

impl Report {
    fn check(&mut self, name: &str, check: impl FnOnce()) {
        match catch_unwind(AssertUnwindSafe(check)) {
            Ok(()) => {
                println!("explorer::{name} ... ok");
                self.passed += 1;
            }
            Err(_) => {
                println!("explorer::{name} ... FAILED");
                self.failed.push(name.to_owned());
            }
        }
    }
}

pub fn run(arguments: &[OsString]) -> ExitCode {
    let has = |flag: &str| arguments.iter().any(|argument| argument == flag);
    let dll = arguments
        .iter()
        .find_map(|argument| argument.to_str()?.strip_prefix("--dll=").map(PathBuf::from))
        .unwrap_or_else(built_dll);
    println!("explorer: testing {}", dll.display());

    // SAFETY: called once, on the thread that uses the objects, like Explorer's
    // single-threaded apartment.
    unsafe { OleInitialize(None) }.expect("OLE");

    let extension = Extension::load(&dll);
    let mut report = Report::default();
    report.check("unloadable_when_unused", || {
        unloadable_when_unused(extension);
    });
    report.check("class_factory", || class_factory(extension));
    report.check("version_resource", || version_resource(&dll));
    report.check("decoding_matches_windows", decoding_matches_windows);
    report.check("default_only_adds_nothing", || {
        default_only_adds_nothing(extension);
    });
    report.check("items_that_are_not_files_are_refused", || {
        let (init, _) = new_menu(extension);
        // SAFETY: a valid data object; no folder or class key.
        let result = unsafe { init.Initialize(None, &host::empty_data_object(), None) };
        assert!(result.is_err(), "{result:?}");
    });

    if has("--ignored") || has("--include-ignored") {
        match Machine::new(extension) {
            Ok(machine) => scenarios(&machine, &mut report),
            Err(reason) => report.check("disposable_machine", || panic!("{reason}")),
        }
    } else {
        println!(
            "explorer: menu scenarios ignored (they write the registry and the user settings); \
             run with `-- --ignored` in a disposable Wine prefix or virtual machine"
        );
    }

    println!(
        "explorer result: {} passed, {} failed {:?}",
        report.passed,
        report.failed.len(),
        report.failed
    );
    if report.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The library cargo built along with this test: the newest one in the profile
/// folder.
fn built_dll() -> PathBuf {
    const NAME: &str = "FileConverterExtension.dll";
    fn collect(folder: &Path, depth: u32, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    collect(&path, depth - 1, found);
                }
            } else if entry.file_name() == OsStr::new(NAME) {
                found.push(path);
            }
        }
    }

    let executable = std::env::current_exe().expect("own path");
    let profile = executable
        .ancestors()
        .find(|folder| folder.join("build").is_dir())
        .expect("cargo profile folder");
    let mut found = Vec::new();
    collect(profile, 0, &mut found);
    collect(&profile.join("deps"), 0, &mut found);
    collect(&profile.join("build"), 3, &mut found);
    found
        .into_iter()
        .max_by_key(|path| path.metadata().and_then(|data| data.modified()).ok())
        .expect("FileConverterExtension.dll was not built")
}

// ---------------------------------------------------------------- COM basics

fn new_menu(extension: Extension) -> (IShellExtInit, IContextMenu) {
    // SAFETY: no outer object.
    let init: IShellExtInit =
        unsafe { extension.factory().CreateInstance(None::<&IUnknown>) }.expect("instance");
    let menu = init.cast().expect("IContextMenu");
    (init, menu)
}

fn unloadable_when_unused(extension: Extension) {
    assert_eq!(extension.can_unload_now(), S_OK);
    let factory = extension.factory();
    assert_eq!(extension.can_unload_now(), S_FALSE);
    drop(factory);
    let (init, menu) = new_menu(extension);
    drop(init);
    assert_eq!(extension.can_unload_now(), S_FALSE);
    drop(menu);
    assert_eq!(extension.can_unload_now(), S_OK);
}

fn class_factory(extension: Extension) {
    let other = GUID::from_u128(1);
    let error = extension
        .class_object::<IUnknown>(&other)
        .expect_err("unknown class");
    assert_eq!(error.code(), CLASS_E_CLASSNOTAVAILABLE);

    let factory = extension.factory();
    let outer: IUnknown = factory.cast().expect("IUnknown");
    // SAFETY: `outer` is a live object.
    let aggregated = unsafe { factory.CreateInstance::<_, IUnknown>(&outer) };
    assert_eq!(
        aggregated.expect_err("aggregation").code(),
        CLASS_E_NOAGGREGATION
    );
    // SAFETY: no outer object. The extension is not an `IClassFactory`.
    let wrong = unsafe {
        factory.CreateInstance::<_, windows::Win32::System::Com::IClassFactory>(None::<&IUnknown>)
    };
    assert!(wrong.is_err());

    // SAFETY: balanced locks.
    unsafe { factory.LockServer(true) }.expect("lock");
    drop((factory, outer));
    assert_eq!(extension.can_unload_now(), S_FALSE);
    // SAFETY: as above.
    unsafe { extension.factory().LockServer(false) }.expect("unlock");
    assert_eq!(extension.can_unload_now(), S_OK);
}

fn version_resource(dll: &Path) {
    let (version, product) = host::version_of(dll).expect("version resource");
    let expected = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        "0",
    ]
    .map(|part| part.parse::<u16>().expect("number"));
    assert_eq!(version, expected);
    assert_eq!(product, "FileConverterExtension");
}

fn default_only_adds_nothing(extension: Extension) {
    let (_, menu) = new_menu(extension);
    for flags in [CMF_DEFAULTONLY, CMF_DEFAULTONLY | CMF_EXPLORE] {
        let popup = Popup::new();
        // SAFETY: a live menu handle.
        let result = unsafe { menu.QueryContextMenu(popup.0, 0, FIRST_ID, LAST_ID, flags) };
        assert_eq!(result, S_OK);
        assert_eq!(host::read_menu(popup.0).len(), 0);
    }
}

// ---------------------------------------------------------------- the machine

struct Popup(HMENU);

impl Popup {
    fn new() -> Self {
        // SAFETY: no preconditions.
        Self(unsafe { CreatePopupMenu() }.expect("menu"))
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: created by `new`, destroyed once, submenus included.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// An installation and a user's files, removed again when dropped.
struct Machine {
    extension: Extension,
    /// Holds the stand-in executable.
    _installation: tempfile::TempDir,
    executable: PathBuf,
    settings: PathBuf,
}

/// A queried menu and the object behind it.
struct Shown {
    menu: IContextMenu,
    lines: Vec<Line>,
    used: i32,
    _popup: Popup,
}

/// What the stand-in application saw.
struct Launch {
    /// The command line after the program name, as UTF-16.
    units: Vec<u16>,
    arguments: Vec<String>,
    list: Option<Vec<u8>>,
}

impl Machine {
    fn new(extension: Extension) -> Result<Self, String> {
        if CURRENT_USER.open(SETTINGS_KEY).is_ok() {
            return Err(format!("refusing to run: HKCU\\{SETTINGS_KEY} exists"));
        }
        let settings = host::local_app_data()
            .join("FileConverter")
            .join("Settings.user.xml");
        if settings.exists() {
            return Err(format!("refusing to run: {} exists", settings.display()));
        }
        if std::env::temp_dir().join(LIST_NAME).exists() {
            return Err(format!(
                "refusing to run: {LIST_NAME} exists in the temp folder"
            ));
        }

        if let Some(folder) = FOLDERS.iter().find(|folder| Path::new(folder).exists()) {
            return Err(format!("refusing to run: {folder} exists"));
        }

        let root = tempfile::tempdir().expect("temporary folder");
        let application = root.path().join("app é");
        std::fs::create_dir_all(&application).expect("app folder");
        let executable = application.join("FileConverter.exe");
        std::fs::copy(std::env::current_exe().expect("own path"), &executable)
            .expect("stand-in executable");
        let machine = Self {
            extension,
            _installation: root,
            executable,
            settings,
        };
        machine.set_path(Some(&machine.executable.to_string_lossy()));
        Ok(machine)
    }

    fn set_path(&self, path: Option<&str>) {
        let key = CURRENT_USER.create(SETTINGS_KEY).expect("registry key");
        match path {
            Some(path) => key.set_string("Path", path).expect("Path"),
            None => {
                let _ = key.remove_value("Path");
            }
        }
    }

    fn set_icons(&self, value: Option<&str>) {
        let key = CURRENT_USER.create(SETTINGS_KEY).expect("registry key");
        match value {
            Some(value) => key.set_string("DisplayPresetIcons", value).expect("flag"),
            None => {
                let _ = key.remove_value("DisplayPresetIcons");
            }
        }
    }

    fn set_settings(&self, xml: Option<&str>) {
        std::fs::create_dir_all(self.settings.parent().expect("folder")).expect("user data");
        match xml {
            Some(xml) => std::fs::write(&self.settings, xml).expect("settings"),
            None => {
                let _ = std::fs::remove_file(&self.settings);
            }
        }
    }

    fn application_folder(&self) -> &Path {
        self.executable.parent().expect("folder")
    }

    /// Creates the item a recorded path names: a folder when it has no
    /// extension.
    fn create(&self, path: &str) -> String {
        assert!(
            FOLDERS.iter().any(|folder| path.starts_with(folder)),
            "{path}"
        );
        let item = Path::new(path);
        if item.extension().is_none() {
            std::fs::create_dir_all(item).expect("folder");
        } else {
            std::fs::create_dir_all(item.parent().expect("parent")).expect("folder");
            // An earlier case may have left the name in another case.
            let _ = std::fs::remove_file(item);
            std::fs::write(item, b"").expect("file");
        }
        path.to_owned()
    }

    fn show(&self, files: &[String]) -> Shown {
        self.show_object(&host::shell_data_object(files))
    }

    fn show_object(&self, data: &windows::Win32::System::Com::IDataObject) -> Shown {
        let (init, menu) = new_menu(self.extension);
        // SAFETY: a valid data object; no folder or class key.
        unsafe { init.Initialize(None, data, None) }.expect("Initialize");
        Self::query(menu, LAST_ID)
    }

    /// Asks for the menu below an item that was already there.
    fn query(menu: IContextMenu, last: u32) -> Shown {
        let popup = Popup::new();
        // SAFETY: a live menu and a static string.
        unsafe { InsertMenuW(popup.0, 0, MF_BYPOSITION | MF_STRING, 1, w!("Open")) }
            .expect("existing item");
        // SAFETY: a live menu handle.
        let result = unsafe { menu.QueryContextMenu(popup.0, 1, FIRST_ID, last, CMF_NORMAL) };
        let mut lines = host::read_menu(popup.0);
        assert_eq!(lines.remove(0).text, "Open");
        Shown {
            menu,
            lines,
            used: result.0,
            _popup: popup,
        }
    }

    fn record(&self) -> PathBuf {
        self.application_folder().join("record")
    }

    /// Invokes a command and waits for the application it starts. A list file
    /// must exist while the application runs and be gone after it exits.
    fn launch(&self, menu: &IContextMenu, offset: usize) -> Launch {
        let _ = std::fs::remove_file(self.record());
        host::invoke(menu, offset).expect("InvokeCommand");
        self.launched()
    }

    fn launched(&self) -> Launch {
        let record = self.record();
        let bytes = host::wait_for(|| std::fs::read(&record).ok()).expect("nothing was started");
        std::fs::remove_file(&record).expect("record");
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        let program: Vec<u16> = format!("\"{}\" ", self.executable.display())
            .encode_utf16()
            .collect();
        let units = units
            .strip_prefix(program.as_slice())
            .unwrap_or_else(|| panic!("{}", String::from_utf16_lossy(&units)))
            .to_vec();
        let arguments = split_command_line(&String::from_utf16_lossy(&units));

        let list = arguments
            .iter()
            .position(|argument| argument == "--input-files")
            .map(|position| {
                let list = PathBuf::from(&arguments[position + 1]);
                let copy = self.application_folder().join("record.list");
                let contents = std::fs::read(&copy).expect("list copy");
                std::fs::remove_file(copy).expect("list copy");
                assert!(list.exists(), "deleted while the application runs");
                std::fs::write(self.application_folder().join("release"), b"").expect("release");
                host::wait_for(|| (!list.exists()).then_some(()))
                    .expect("list file left after the application exited");
                contents
            });
        Launch {
            units,
            arguments,
            list,
        }
    }

    fn nothing_started(&self) -> bool {
        std::thread::sleep(Duration::from_millis(700));
        !self.record().exists()
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = CURRENT_USER.remove_tree(SETTINGS_KEY);
        let _ = std::fs::remove_file(&self.settings);
        let _ = std::fs::remove_dir(self.settings.parent().expect("folder"));
        for folder in FOLDERS {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

// ---------------------------------------------------------------- golden

fn shape(line: &Line) -> Value {
    if line.separator {
        return json!({ "separator": true });
    }
    let mut value = json!({
        "text": line.text, "enabled": line.enabled, "icon": line.bitmap.is_some(),
    });
    if !line.children.is_empty() {
        value["children"] = line.children.iter().map(shape).collect();
    }
    value
}

/// The recorded tree without what a native menu does not have.
fn recorded_shape(recorded: &Value) -> Value {
    let mut value = recorded.clone();
    if let Some(map) = value.as_object_mut() {
        map.remove("zero_width");
        map.remove("invoke");
        if let Some(children) = map.get("children") {
            let children = children.as_array().expect("children").iter();
            map["children"] = children.map(recorded_shape).collect();
        }
    }
    value
}

/// Visits the lines in command id order.
fn walk<'a>(lines: &'a [Line], offset: &mut usize, visit: &mut impl FnMut(usize, &'a Line)) {
    for line in lines {
        visit(*offset, line);
        *offset += 1;
        walk(&line.children, offset, visit);
    }
}

fn check_ids(shown: &Shown) {
    let mut count = 0;
    walk(&shown.lines, &mut count, &mut |offset, line| {
        if !line.separator {
            assert_eq!(
                line.id as usize,
                FIRST_ID as usize + offset,
                "{}",
                line.text
            );
        }
    });
    assert_eq!(shown.used, i32::try_from(count).expect("small"), "ids used");
}

/// The leaves the recorder clicked, with their command offsets.
fn clicked<'a>(
    lines: &[Line],
    recorded: &'a [Value],
    offset: &mut usize,
    found: &mut Vec<(usize, &'a Value)>,
) {
    for (line, recorded) in lines.iter().zip(recorded) {
        if !recorded["invoke"].is_null() {
            found.push((*offset, &recorded["invoke"]));
        }
        *offset += 1;
        if let Some(children) = recorded["children"].as_array() {
            clicked(&line.children, children, offset, found);
        }
    }
}

fn expected_list(files: &[String]) -> Vec<u8> {
    files
        .iter()
        .map(|file| format!("{file}\r\n"))
        .collect::<String>()
        .into_bytes()
}

/// The argument string, spacing included.
fn expected_arguments(name: &str, files: &[String], list: bool) -> String {
    let mut line = format!("--conversion-preset  \"{name}\"");
    if list {
        let path = std::env::temp_dir().join(LIST_NAME);
        line += &format!(" --input-files  \"{}\"", path.display());
    } else {
        for file in files {
            line += &format!(" \"{file}\"");
        }
    }
    line
}

fn golden(machine: &Machine, case: &Value) {
    let id = case["id"].as_str().expect("id");
    machine.set_settings(case["user_xml"].as_str());
    machine.set_icons(case["display_icons"].as_str());
    let files: Vec<String> = strings(&case["files"])
        .iter()
        .map(|file| machine.create(file))
        .collect();
    let shown = machine.show(&files);
    let expected = &case["expected"];

    // The recorder raced with the deletion of the list and has only its own
    // exception; the list is what matters for this case.
    if expected.get("exception").is_some() {
        let launch = machine.launch(&shown.menu, 1);
        assert_eq!(
            String::from_utf16_lossy(&launch.units),
            expected_arguments("To Mp3", &files, true),
            "{id}"
        );
        assert_eq!(launch.list, Some(expected_list(&files)), "{id}");
        return;
    }

    if expected["can_show"] == json!(false) {
        assert!(shown.lines.is_empty(), "{id}: {:?}", shown.lines);
        assert_eq!(shown.used, 0, "{id}");
        return;
    }
    let items = expected["items"].as_array().expect("items");
    let actual: Vec<Value> = shown.lines.iter().map(shape).collect();
    let wanted: Vec<Value> = items.iter().map(recorded_shape).collect();
    assert_eq!(actual, wanted, "{id}");
    check_ids(&shown);

    let mut leaves = Vec::new();
    clicked(&shown.lines, items, &mut 0, &mut leaves);
    for (offset, recorded) in leaves {
        let launch = machine.launch(&shown.menu, offset);
        let line = String::from_utf16_lossy(&launch.units);
        let arguments: Vec<String> = strings(&recorded["args"])
            .iter()
            .map(|argument| {
                let list = std::env::temp_dir().join(LIST_NAME);
                argument.replace(&format!(r"%TEMP%\{LIST_NAME}"), &list.to_string_lossy())
            })
            .collect();
        assert_eq!(launch.arguments, arguments, "{id}: {line}");

        let listed = recorded.get("list_name").is_some();
        assert_eq!(launch.list.is_some(), listed, "{id}");
        if listed {
            assert_eq!(
                launch.list.as_deref(),
                Some(&expected_list(&files)[..]),
                "{id}"
            );
        }
        if let Some(bytes) = recorded["list_bytes"].as_str() {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(bytes)
                .expect("base64");
            assert_eq!(launch.list, Some(bytes), "{id}");
        }

        // Exact spacing. A preset name ending in a backslash swallows the next
        // quote, so its name is not recoverable from the recorded arguments.
        if arguments.first().is_some_and(|a| a == "--settings") {
            assert_eq!(line, "--settings", "{id}");
        } else {
            let name = if arguments.len() == 2 {
                r"Back\slash\"
            } else {
                &arguments[1]
            };
            assert_eq!(line, expected_arguments(name, &files, listed), "{id}");
        }
    }
}

// ---------------------------------------------------------------- beyond golden

fn preset(name: &str, inputs: &[&str]) -> String {
    let inputs: String = inputs
        .iter()
        .map(|input| format!("<InputTypes>{input}</InputTypes>"))
        .collect();
    format!(r#"<ConversionPreset Name="{name}" OutputType="Mp3">{inputs}</ConversionPreset>"#)
}

fn document(presets: &[String]) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><Settings SerializationVersion="4">{}</Settings>"#,
        presets.concat()
    )
}

fn texts(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

fn root_items(shown: &Shown) -> &[Line] {
    assert_eq!(texts(&shown.lines), [menu::ROOT_LABEL]);
    &shown.lines[0].children
}

/// The settings used by the scenarios that only need some menu.
fn simple() -> String {
    document(&[
        preset("To Mp3", &["wav"]),
        preset("Ünï 🎵/Deep &amp; &lt;x&gt;/To Ogg", &["wav", "mp4"]),
    ])
}

fn same_names_launch_their_own_preset(machine: &Machine) {
    machine.set_settings(Some(&document(&[
        preset("A/x", &["wav"]),
        preset("B/x", &["wav"]),
        preset("x", &["wav"]),
        preset("a//hidden", &["wav"]),
        preset("no inputs", &[]),
    ])));
    let file = machine.create(r"C:\fcs-test\s\a.wav");
    let shown = machine.show(std::slice::from_ref(&file));
    let items = root_items(&shown);
    assert_eq!(
        texts(items),
        ["A", "B", "x", "", menu::CONFIGURE_PRESETS_LABEL]
    );
    assert_eq!(
        (texts(&items[0].children), texts(&items[1].children)),
        (vec!["x"], vec!["x"])
    );
    check_ids(&shown);
    // Offsets: root 0, A 1, x 2, B 3, x 4, x 5.
    for (offset, name) in [(2, "A/x"), (4, "B/x"), (5, "x")] {
        let launch = machine.launch(&shown.menu, offset);
        assert_eq!(launch.arguments, ["--conversion-preset", name, &file]);
    }
}

fn unicode_folders(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let file = machine.create(r"C:\fcs-test\ü 🎵\ß.wav");
    let shown = machine.show(std::slice::from_ref(&file));
    let items = root_items(&shown);
    assert_eq!(
        texts(items),
        ["To Mp3", "Ünï 🎵", "", menu::CONFIGURE_PRESETS_LABEL]
    );
    assert_eq!(texts(&items[1].children), ["Deep & <x>"]);
    // Offsets: root 0, To Mp3 1, folder 2, folder 3, To Ogg 4.
    let launch = machine.launch(&shown.menu, 4);
    assert_eq!(
        launch.arguments,
        ["--conversion-preset", "Ünï 🎵/Deep & <x>/To Ogg", &file]
    );
}

fn commands_that_do_nothing(machine: &Machine) {
    machine.set_settings(Some(&document(&[
        preset("f/wav only", &["wav"]),
        preset("both", &["wav", "mp4"]),
    ])));
    let files = [
        machine.create(r"C:\fcs-test\n\a.wav"),
        machine.create(r"C:\fcs-test\n\b.mp4"),
    ];
    let shown = machine.show(&files);
    let items = root_items(&shown);
    assert!(!items[0].children[0].enabled);
    let _ = std::fs::remove_file(machine.record());
    // Root, folder, disabled preset, separator.
    for offset in [0, 1, 2, 4] {
        host::invoke(&shown.menu, offset).expect("accepted");
    }
    for offset in [6, 1000, 0xFFFF] {
        let error = host::invoke(&shown.menu, offset).expect_err("out of range");
        assert_eq!(error.code(), E_FAIL, "{offset}");
    }
    let verb = b"open\0";
    let error = host::invoke(&shown.menu, verb.as_ptr().expose_provenance()).expect_err("verb");
    assert_eq!(error.code(), E_FAIL);
    assert!(machine.nothing_started());
}

fn command_strings(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let shown = machine.show(&[machine.create(r"C:\fcs-test\c\a.wav")]);
    let ask = |offset: usize, kind: u32| {
        let mut buffer = [0xAAAA_u16; 8];
        // SAFETY: the buffer holds 8 units, more bytes than that.
        let result = unsafe {
            shown
                .menu
                .GetCommandString(offset, kind, None, PSTR(buffer.as_mut_ptr().cast()), 8)
        };
        (result.map_err(|error| error.code()), buffer[0])
    };
    assert_eq!(ask(0, GCS_HELPTEXTW), (Ok(()), 0));
    assert_eq!(ask(0, GCS_VERBW), (Ok(()), 0));
    assert_eq!(ask(0, GCS_HELPTEXTA), (Ok(()), 0xAA00));
    assert_eq!(ask(0, GCS_VALIDATEW), (Ok(()), 0xAAAA));
    assert_eq!(ask(1, GCS_HELPTEXTW), (Err(E_FAIL), 0xAAAA));
}

fn command_ids_stay_in_range(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let data = host::shell_data_object(&[machine.create(r"C:\fcs-test\r\a.wav")]);
    let shown = machine.show_object(&data);
    let all = shown.used;
    // The same object again gives the same menu.
    let again = Machine::query(shown.menu.clone(), LAST_ID);
    assert_eq!(again.used, all);
    assert_eq!(shape(&again.lines[0]), shape(&shown.lines[0]));

    let few = Machine::query(shown.menu.clone(), FIRST_ID + 2);
    assert_eq!(few.used, 3);
    assert_eq!(texts(root_items(&few)), ["To Mp3", "Ünï 🎵"]);
    assert!(root_items(&few)[1].children.is_empty());
}

fn default_settings_when_the_user_has_none(machine: &Machine) {
    let original = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../Application/FileConverter/Settings.default.xml");
    let defaults = std::fs::read_to_string(&original).expect("Settings.default.xml");
    let installed = machine.application_folder().join("Settings.default.xml");
    std::fs::write(&installed, &defaults).expect("defaults");

    let references = fc_settings::preset_references(&defaults).expect("defaults");
    let wanted = menu::build(&references, &["wav".to_owned()]).expect("menu");
    let file = machine.create(r"C:\fcs-test\d\a.wav");

    machine.set_settings(None);
    let fresh = machine.show(std::slice::from_ref(&file));
    assert_eq!(root_items(&fresh).len(), wanted.len());
    assert!(root_items(&fresh).len() > 2);
    check_ids(&fresh);

    machine.set_settings(Some("<Settings><broken"));
    let corrupt = machine.show(std::slice::from_ref(&file));
    assert_eq!(shape(&corrupt.lines[0]), shape(&fresh.lines[0]));

    std::fs::remove_file(installed).expect("remove");
    let nothing = machine.show(std::slice::from_ref(&file));
    assert!(nothing.lines.is_empty());
    assert_eq!(nothing.used, E_FAIL.0);
}

fn missing_application_is_reported(machine: &Machine) {
    const UNKNOWN: &str = "Can't retrieve the file converter executable path. \
                           You should try to reinstall the application.";
    machine.set_settings(Some(&simple()));
    let file = machine.create(r"C:\fcs-test\m2\a.wav");
    let gone = r"C:\no such folder\FileConverter.exe";
    let not_found = format!(
        "Can't find the file converter executable ({gone}). \
         You should try to reinstall the application."
    );

    for (path, message) in [
        (None, UNKNOWN),
        (Some(""), UNKNOWN),
        (Some(gone), not_found.as_str()),
    ] {
        machine.set_path(path);
        let shown = machine.show(std::slice::from_ref(&file));
        let _ = std::fs::remove_file(machine.record());
        // To Mp3, then "Configure presets...".
        for offset in [1, shown.used as usize - 1] {
            let (result, seen) = host::with_message_box(|| host::invoke(&shown.menu, offset));
            result.expect("handled");
            assert_eq!(seen, Some((String::new(), message.to_owned())), "{path:?}");
        }
        assert!(machine.nothing_started());
    }
    machine.set_path(Some(&machine.executable.to_string_lossy()));
}

fn missing_registry_key_means_no_menu(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let file = machine.create(r"C:\fcs-test\k\a.wav");
    let before = machine.show(std::slice::from_ref(&file));
    CURRENT_USER.remove_tree(SETTINGS_KEY).expect("remove key");

    let after = machine.show(std::slice::from_ref(&file));
    assert!(after.lines.is_empty());
    assert_eq!(after.used, E_FAIL.0);
    let error = host::invoke(&before.menu, 1).expect_err("no key");
    assert_eq!(error.code(), E_FAIL);
    assert!(machine.nothing_started());
    machine.set_path(Some(&machine.executable.to_string_lossy()));
}

/// Paths the shell of the test system need not be able to open: longer than
/// `MAX_PATH` (DECISIONS V8) and with an unpaired surrogate.
fn unusual_paths_arrive_unchanged(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let long = format!(r"C:\long\{}\{}.wav", "d".repeat(200), "f".repeat(200));
    let long: Vec<u16> = long.encode_utf16().collect();
    let mut lone: Vec<u16> = r"C:\lone\".encode_utf16().collect();
    lone.push(0xD800);
    lone.extend(".wav".encode_utf16());

    let data = host::drop_data_object(&[long.clone(), lone.clone()]);
    let shown = machine.show_object(&data);
    let launch = machine.launch(&shown.menu, 1);
    let mut wanted: Vec<u16> = "--conversion-preset  \"To Mp3\"".encode_utf16().collect();
    for path in [long, lone] {
        wanted.extend(" \"".encode_utf16());
        wanted.extend(path);
        wanted.extend("\"".encode_utf16());
    }
    assert_eq!(launch.units, wanted);
}

fn taken_list_names_are_skipped(machine: &Machine) {
    machine.set_settings(Some(&simple()));
    let files: Vec<Vec<u16>> = (0..100)
        .map(|i| {
            format!(r"C:\many\{}{i}.wav", "n".repeat(90))
                .encode_utf16()
                .collect()
        })
        .collect();
    let taken = std::env::temp_dir().join(LIST_NAME);
    std::fs::write(&taken, b"someone else's").expect("list");

    let shown = machine.show_object(&host::drop_data_object(&files));
    let launch = machine.launch(&shown.menu, 1);
    let second = std::env::temp_dir().join("file-converter-input-list-1.txt");
    assert_eq!(launch.arguments[3], second.to_string_lossy());
    assert_eq!(
        launch.list.map(|list| list.len()),
        Some(files.iter().map(|f| f.len() + 2).sum())
    );
    assert_eq!(std::fs::read(&taken).expect("list"), b"someone else's");
    std::fs::remove_file(taken).expect("remove");
}

const ICON_NAMES: [(Icon, &str); 4] = [
    (Icon::Application, "ApplicationIcon"),
    (Icon::Folder, "FolderIcon"),
    (Icon::Preset, "PresetIcon"),
    (Icon::Settings, "SettingsIcon"),
];

/// The decoded pixels against what Windows draws from the original `.ico`
/// files, at the sizes they hold.
fn decoding_matches_windows() {
    for (icon, name) in ICON_NAMES {
        let original = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../Application/FileConverterExtension/Resources/{name}.ico"
        ));
        for size in [16, 24, 32, 48] {
            let ours = icon::decode(icon.file(), size).expect("decoded");
            assert_eq!((ours.width, ours.height), (size, size), "{name}");
            let on_black = host::draw_icon(&original, size, 0);
            let on_white = host::draw_icon(&original, size, 0x00FF_FFFF);
            // An icon without alpha channel leaves the alpha byte alone, and
            // its transparent pixels show the background.
            let has_alpha = on_black.iter().any(|pixel| pixel >> 24 != 0);
            let mut largest = 0;
            for ((&drawn, &white), &pixel) in on_black.iter().zip(&on_white).zip(&ours.pixels) {
                if has_alpha {
                    let pairs = drawn.to_le_bytes().into_iter().zip(pixel.to_le_bytes());
                    largest = pairs.map(|(a, b)| a.abs_diff(b)).fold(largest, u8::max);
                } else if drawn != white {
                    assert_eq!(pixel, 0, "{name} {size}: transparent");
                } else {
                    assert_eq!(pixel, drawn | 0xFF00_0000, "{name} {size}: opaque");
                }
            }
            println!(
                "explorer: {name} {size}: alpha channel {has_alpha}, \
                 largest difference to DrawIconEx {largest}"
            );
            assert!(largest <= 2, "{name} {size}: {largest}");
        }
    }
}

/// The menu bitmaps hold the decoded pixels and are released with the object.
fn icons(machine: &Machine) {
    machine.set_settings(Some(&document(&[preset("folder/p", &["wav"])])));
    machine.set_icons(Some("True"));
    let file = machine.create(r"C:\fcs-test\i\a.wav");
    let shown = machine.show(std::slice::from_ref(&file));
    let size = host::small_icon_size();
    let root = &shown.lines[0];
    let folder = &root.children[0];
    let bitmaps = [
        root.bitmap,
        folder.bitmap,
        folder.children[0].bitmap,
        root.children[2].bitmap,
    ];
    for ((icon, name), bitmap) in ICON_NAMES.into_iter().zip(bitmaps) {
        let bitmap = bitmap.unwrap_or_else(|| panic!("{name} has no bitmap"));
        let wanted = icon::decode(icon.file(), size).expect("decoded");
        let (width, height, pixels) = host::bitmap_pixels(bitmap);
        assert_eq!((width, height), (wanted.width, wanted.height), "{name}");
        assert_eq!(pixels, wanted.pixels, "{name}");
    }

    // The object owns its bitmaps.
    let kept = root.bitmap.expect("bitmap");
    drop(shown);
    // SAFETY: asking about a handle that no longer exists is harmless.
    let size = unsafe { GetObjectW(HGDIOBJ(kept.0), 0, None::<*mut c_void>) };
    assert_eq!(size, 0, "bitmap left behind");
    machine.set_icons(None);
}

type Scenario = fn(&Machine);

fn scenarios(machine: &Machine, report: &mut Report) {
    let cases = golden_cases();
    for case in &cases {
        let id = case["id"].as_str().expect("id");
        report.check(&format!("golden::{id}"), || golden(machine, case));
    }
    machine.set_icons(None);

    let extra: [(&str, Scenario); 11] = [
        (
            "same_names_launch_their_own_preset",
            same_names_launch_their_own_preset,
        ),
        ("unicode_folders", unicode_folders),
        ("commands_that_do_nothing", commands_that_do_nothing),
        ("command_strings", command_strings),
        ("command_ids_stay_in_range", command_ids_stay_in_range),
        (
            "default_settings_when_the_user_has_none",
            default_settings_when_the_user_has_none,
        ),
        (
            "missing_application_is_reported",
            missing_application_is_reported,
        ),
        (
            "missing_registry_key_means_no_menu",
            missing_registry_key_means_no_menu,
        ),
        (
            "unusual_paths_arrive_unchanged",
            unusual_paths_arrive_unchanged,
        ),
        ("taken_list_names_are_skipped", taken_list_names_are_skipped),
        ("icons", icons),
    ];
    for (name, scenario) in extra {
        report.check(name, || scenario(machine));
    }

    // A list file was used above, and the thread that deletes it runs code of
    // the DLL.
    report.check("stays_loaded_after_a_list_launch", || {
        assert_eq!(machine.extension.can_unload_now(), S_FALSE);
    });
}
