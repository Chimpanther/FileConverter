//! The settings window: it draws [`SettingsSession`] and turns input into its
//! commands.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use fc_core::{
    APP_VERSION, HardwareAcceleration, InputCategory, OfficeApp, OutputType, PostConversionAction,
};
use fc_engine::platform::Platform as _;
use fc_i18n::{Key, LANGUAGES, Language, Strings, english};
use fc_windows::WindowsPlatform;
use slint::{CloseRequestResponse, ComponentHandle as _, Timer, VecModel};

use super::{App, ui, widgets, with_app};
use crate::editor::{self, Field, FieldId, OUTPUT_CHOICES, Step};
use crate::format::NumberStyle;
use crate::input_types::{self, CheckState, Expansion};
use crate::navigation::Page;
use crate::preset_tree::{DropPosition, NodeId, PresetTree, SampleContext, page_target};
use crate::session::{CONCURRENCY_RANGE, EXIT_DELAY_STEPS, SettingsSession};
use crate::startup::{self, chain};

const FOLDER_HEIGHT: f32 = 34.0;
const PRESET_HEIGHT: f32 = 25.0;
const INDENT: f32 = 19.0;

/// The pages behind the links and buttons, in the order the window numbers
/// them.
const PAGES: [&str; 9] = [
    "https://github.com/Tichau/FileConverter/wiki/How-to-create-a-new-custom-preset%3F",
    "https://github.com/Tichau/FileConverter/wiki/Output-file-path-template",
    "https://github.com/Tichau/FileConverter/wiki/Input-file-post-conversion-actions",
    "https://ffmpeg.org/ffmpeg.html",
    "https://www.paypal.com/cgi-bin/webscr?cmd=_donations&business=3BDWQTYTTA3D8&item_name=File+Converter+Donations&currency_code=EUR",
    "https://github.com/Tichau/FileConverter/?from=about",
    "https://github.com/Tichau/FileConverter/issues?from=about",
    "https://github.com/Tichau/FileConverter/wiki?from=about",
    "https://file-converter.io?from=about",
];

/// A dragged node and where it would land.
#[derive(Clone, Copy)]
struct Drag {
    source: NodeId,
    target: Option<(NodeId, DropPosition)>,
}

struct View {
    window: ui::SettingsWindow,
    /// The language of the fixed texts, as when the window was opened.
    strings: Strings,
    rows: Rc<VecModel<ui::PresetRow>>,
    fields: Rc<VecModel<ui::FieldData>>,
    inputs: Rc<VecModel<ui::InputRow>>,
    /// The option rows on screen, to leave unchanged ones alone.
    shown_fields: RefCell<Vec<Field>>,
    /// What the rows of the input type tree stand for.
    input_rows: RefCell<Vec<input_types::Row>>,
    expansion: RefCell<Expansion<NodeId>>,
    drag: Cell<Option<Drag>>,
    unavailable_office: [Option<OfficeApp>; 3],
}

/// The open window.
#[derive(Clone)]
pub struct SettingsView(Rc<View>);

impl SettingsView {
    pub fn hide(&self) {
        let _ = self.0.window.hide();
    }
}

fn view(app: &App) -> Option<SettingsView> {
    app.windows.borrow().settings.clone()
}

fn samples(app: &App) -> SampleContext {
    SampleContext {
        input: app
            .strings()
            .get(Key::OutputFileNameTemplateSample)
            .to_owned(),
        template: WindowsPlatform.template_context(&app.culture()),
    }
}

fn texts(strings: &Strings) -> ui::SettingsText {
    let text = |key| slint::SharedString::from(strings.get(key));
    ui::SettingsText {
        heading: text(Key::Settings),
        tab_presets: text(Key::ConversionPresets),
        tab_application: text(Key::Application),
        tab_about: text(Key::About),
        save: text(Key::Save),
        help: text(Key::Help),
        no_preset: text(Key::NoPresetSelected),
        folder: text(Key::PresetFolder),
        folder_name: text(Key::PresetFolderName),
        preset: text(Key::Preset),
        preset_name: text(Key::PresetName),
        output_format: text(Key::OutputFormat),
        input_formats: text(Key::InputFormats),
        file_name_template: text(Key::FileNameTemplate),
        template_help: text(Key::OutputFilePathTemplateHelp),
        input_example: text(Key::InputExample),
        output_example: text(Key::OutputExample),
        action_title: text(Key::ActionWhenConversionSucceedTitle),
        action_tip: text(Key::ActionWhenConversionSucceedDescription),
        menu_new_folder: text(Key::CreateANewFolder),
        menu_new_preset: text(Key::AddNewPreset),
        menu_duplicate: text(Key::DuplicatePreset),
        menu_import: text(Key::ImportPresets),
        menu_export: text(Key::ExportSelectedPresets),
        menu_delete: text(Key::RemoveSelectedPreset),
        language: text(Key::Language),
        concurrency: text(Key::MaximumNumberOfSimultaneousConversions),
        exit_when_finished: text(Key::AutomaticallyExitWhenAllConversionsFinished),
        exit_delay: text(Key::ExitWaitingDuration),
        check_updates: text(Key::AutomaticallyCheckForUpdates),
        clipboard: text(Key::CopyFilesInClipboardAfterConversion),
        hardware: text(Key::HardwareAccelerationMode),
        version: english::window_title(APP_VERSION).into(),
        see_change_log: text(Key::SeeChangeLog),
        donate_description: text(Key::DonateDescription),
        donate: text(Key::DonateButtonTitle),
        github_tip: text(Key::GitHubButtonDescription),
        issues_tip: text(Key::IssueButtonDescription),
        documentation_tip: text(Key::DocumentationButtonDescription),
        website_tip: text(Key::WebsiteButtonDescription),
        copyright: english::COPYRIGHT.into(),
    }
}

pub fn open(app: &Rc<App>) -> Result<(), slint::PlatformError> {
    // Without settings the original crashed here (DECISIONS V15).
    if !app.ensure_settings() {
        app.error(english::CANT_LOAD_SETTINGS, Some(0x04));
        app.shutdown();
        return Ok(());
    }
    let samples = samples(app);
    let Some(settings) = app.settings.borrow().clone() else {
        return Ok(());
    };
    {
        let mut session = app.session.borrow_mut();
        match session.as_mut() {
            Some(session) => {
                // A new tree view starts expanded and re-reads the errors.
                for row in session.tree.rows() {
                    session.tree.set_expanded(row.id, true);
                }
                session.tree.refresh_highlights(PresetTree::ROOT, &samples);
            }
            None => *session = Some(SettingsSession::new(&settings, &samples)),
        }
    }

    let window = ui::SettingsWindow::new()?;
    let strings = app.strings();
    window.set_window_title(english::window_title(APP_VERSION).into());
    window.set_text(texts(&strings));
    window.set_sample(strings.get(Key::OutputFileNameTemplateSample).into());
    let (low, high) = CONCURRENCY_RANGE;
    let span = (high - low) as u16;
    window.set_concurrency_ticks(widgets::model(
        (0..=span).map(|tick| f32::from(tick) / f32::from(span)),
    ));

    let unavailable =
        |office: OfficeApp| (!WindowsPlatform.office_available(office)).then_some(office);
    let view = SettingsView(Rc::new(View {
        strings,
        rows: Rc::default(),
        fields: Rc::default(),
        inputs: Rc::default(),
        shown_fields: RefCell::default(),
        input_rows: RefCell::default(),
        expansion: RefCell::default(),
        drag: Cell::new(None),
        unavailable_office: [
            unavailable(OfficeApp::Word),
            unavailable(OfficeApp::Excel),
            unavailable(OfficeApp::PowerPoint),
        ],
        window,
    }));
    let window = &view.0.window;
    window.set_rows(view.0.rows.clone().into());
    window.set_fields(view.0.fields.clone().into());
    window.set_inputs(view.0.inputs.clone().into());
    connect(window);
    app.windows.borrow_mut().settings = Some(view.clone());

    refresh(app);
    window.show()?;
    widgets::center(window);
    reveal_selection(app);
    Ok(())
}

/// Applies `change` to the session and redraws.
fn edit(change: impl FnOnce(&Rc<App>, &mut SettingsSession, &SampleContext)) {
    with_app(|app| {
        let samples = samples(app);
        if let Some(session) = app.session.borrow_mut().as_mut() {
            change(app, session, &samples);
        }
        refresh(app);
    });
}

fn edit_preset(change: impl FnOnce(&mut fc_core::ConversionPreset)) {
    edit(|_, session, _| {
        if let Some(preset) = session.selected_preset_mut() {
            change(preset);
        }
    });
}

/// The control behind an option row.
fn field_id(app: &App, index: i32) -> Option<FieldId> {
    let view = view(app)?;
    let fields = view.0.shown_fields.borrow();
    match fields.get(usize::try_from(index).ok()?)? {
        Field::Choice { id, .. }
        | Field::Slider { id, .. }
        | Field::Combo { id, .. }
        | Field::Check { id, .. } => Some(*id),
        Field::Heading { toggle, .. } => toggle.map(|(id, _)| id),
        Field::Command { .. } => Some(FieldId::CustomCommand),
    }
}

fn edit_field(index: i32, change: impl FnOnce(&mut fc_core::ConversionPreset, FieldId)) {
    with_app(|app| {
        if let Some(id) = field_id(app, index) {
            edit_preset(|preset| change(preset, id));
        }
    });
}

fn connect(window: &ui::SettingsWindow) {
    window.window().on_close_requested(|| {
        with_app(closed);
        CloseRequestResponse::KeepWindowShown
    });
    window.on_save(|| with_app(save));
    window.on_open_page(|index| {
        with_app(|app| {
            if let Some(url) = usize::try_from(index).ok().and_then(|i| PAGES.get(i)) {
                app.open_url(url);
            }
        });
    });
    window.on_see_change_log(|| {
        with_app(|app| {
            app.change_log_link_used.set(true);
            super::upgrade_window::request_change_log(app);
            refresh(app);
        });
    });

    window.on_tree_pressed(|x, y| with_app(|app| tree_pressed(app, x, y, true)));
    window.on_tree_right_pressed(|x, y| with_app(|app| tree_pressed(app, x, y, false)));
    window.on_tree_dragged(|y| with_app(|app| tree_dragged(app, y)));
    window.on_tree_released(|| with_app(tree_released));
    window.on_tree_double_pressed(|x, y| {
        edit(|_, session, _| {
            if let Some((row, _)) = row_at(&session.tree, y)
                && row.is_folder
                && !on_expander(&row, x)
            {
                session.tree.set_expanded(row.id, !row.expanded);
            }
        });
    });
    window.on_tree_key(|key, page| with_app(|app| tree_key(app, key, page)));
    window.on_menu(|entry| with_app(|app| menu(app, entry)));

    window.on_name_edited(|value| {
        edit(|_, session, samples| {
            if let Some(node) = session.selected() {
                session.tree.set_name(node, &value, samples);
            }
        });
    });
    window.on_output_chosen(|index| {
        let chosen = usize::try_from(index)
            .ok()
            .and_then(|index| output_entries().get(index).copied().flatten());
        if let Some(output) = chosen {
            edit_preset(|preset| editor::set_output_type(preset, output));
        }
    });
    window.on_field_choose(|field, option| {
        edit_field(field, |preset, id| {
            editor::choose(preset, id, usize::try_from(option).unwrap_or(0));
        });
    });
    window.on_field_slide(|field, fraction| {
        edit_field(field, |preset, id| editor::slide(preset, id, fraction));
    });
    window.on_field_step(|field, step| {
        edit_field(field, |preset, id| {
            editor::step(preset, id, slider_step(step));
        });
    });
    window.on_field_check(|field, checked| {
        edit_field(field, |preset, id| editor::check(preset, id, checked));
    });
    window.on_field_text(|field, value| {
        edit_field(field, |preset, _| {
            editor::set_custom_command(preset, &value)
        });
    });
    window.on_template_edited(|value| {
        edit_preset(|preset| preset.output_file_name_template = Some(value.into()));
    });
    window.on_input_clicked(|index| with_app(|app| input_clicked(app, index)));
    window.on_input_expanded(|index, expanded| {
        with_app(|app| input_expanded(app, index, expanded));
    });
    window.on_action_chosen(|index| {
        let action = usize::try_from(index)
            .ok()
            .and_then(|i| PostConversionAction::ALL.get(i).copied());
        if let Some(action) = action {
            edit_preset(|preset| preset.post_action = action);
        }
    });

    connect_options(window);
}

/// The Application tab.
fn connect_options(window: &ui::SettingsWindow) {
    window.on_language_chosen(|index| {
        edit(|app, session, _| {
            if let Some(language) = usize::try_from(index).ok().and_then(|i| LANGUAGES.get(i)) {
                session.options.language = Some(language.name.to_owned());
                // Takes effect at once, before anything is saved.
                app.set_culture(language.name);
            }
        });
    });
    window.on_concurrency_moved(|fraction| {
        edit(|_, session, _| {
            let (low, high) = CONCURRENCY_RANGE;
            session.set_concurrency(low + fraction * (high - low));
        });
    });
    window.on_concurrency_stepped(|step| {
        edit(|_, session, _| {
            let current = session.concurrency_position();
            let (low, high) = CONCURRENCY_RANGE;
            session.set_concurrency(match slider_step(step) {
                Step::Previous | Step::PageDown => current - 1.0,
                Step::Next | Step::PageUp => current + 1.0,
                Step::First => low,
                Step::Last => high,
            });
        });
    });
    window.on_exit_toggled(|value| {
        edit(|_, session, _| session.options.exit_when_conversions_finished = value);
    });
    window.on_delay_moved(|fraction| {
        edit(|_, session, _| {
            session.set_exit_delay((fraction * f32::from(EXIT_DELAY_STEPS)).round() as u16);
        });
    });
    window.on_delay_stepped(|step| {
        edit(|_, session, _| {
            let current = (session.options.exit_delay_seconds * 10.0).round() as u16;
            session.set_exit_delay(match slider_step(step) {
                Step::Previous => current.saturating_sub(1),
                Step::Next => current + 1,
                Step::PageDown => current.saturating_sub(10),
                Step::PageUp => current + 10,
                Step::First => 0,
                Step::Last => EXIT_DELAY_STEPS,
            });
        });
    });
    window.on_check_updates_toggled(|value| {
        edit(|_, session, _| session.options.check_upgrade_at_startup = value);
    });
    window.on_clipboard_toggled(|value| {
        edit(|_, session, _| session.options.copy_files_to_clipboard = value);
    });
    window.on_hardware_chosen(|index| {
        edit(|_, session, _| {
            if let Some(&mode) = usize::try_from(index)
                .ok()
                .and_then(|i| HardwareAcceleration::ALL.get(i))
            {
                session.options.hardware_acceleration = mode;
            }
        });
    });
}

fn slider_step(step: i32) -> Step {
    match step {
        0 => Step::Previous,
        1 => Step::Next,
        2 => Step::PageDown,
        3 => Step::PageUp,
        4 => Step::First,
        _ => Step::Last,
    }
}

/// The entries of the output format box; `None` is a group title.
fn output_entries() -> Vec<Option<OutputType>> {
    let mut entries = Vec::new();
    let mut category = None::<InputCategory>;
    for output in OUTPUT_CHOICES {
        let next = editor::output_category(output);
        if category != Some(next) {
            entries.push(None);
            category = Some(next);
        }
        entries.push(Some(output));
    }
    entries
}

fn height(is_folder: bool) -> f32 {
    if is_folder {
        FOLDER_HEIGHT
    } else {
        PRESET_HEIGHT
    }
}

/// The row at a height of the tree and how far down it the point is.
fn row_at(tree: &PresetTree, y: f32) -> Option<(crate::preset_tree::TreeRow, f32)> {
    let mut top = 0.0;
    for row in tree.rows() {
        let height = height(row.is_folder);
        if y >= top && y < top + height {
            let fraction = (y - top) / height;
            return Some((row, fraction));
        }
        top += height;
    }
    None
}

fn on_expander(row: &crate::preset_tree::TreeRow, x: f32) -> bool {
    let left = row.depth as f32 * INDENT;
    row.is_folder && x >= left && x < left + INDENT
}

fn tree_pressed(app: &Rc<App>, x: f32, y: f32, left: bool) {
    let samples = samples(app);
    let mut pressed = None;
    if let Some(session) = app.session.borrow_mut().as_mut()
        && let Some((row, _)) = row_at(&session.tree, y)
    {
        // A click on empty space keeps the selection.
        session.select(Some(row.id));
        if left {
            if on_expander(&row, x) {
                session.tree.set_expanded(row.id, !row.expanded);
                session.tree.refresh_highlights(row.id, &samples);
            }
            pressed = Some(row.id);
        }
    }
    if let Some(view) = view(app) {
        view.0.drag.set(pressed.map(|source| Drag {
            source,
            target: None,
        }));
    }
    refresh(app);
}

fn tree_dragged(app: &App, y: f32) {
    let Some(view) = view(app) else {
        return;
    };
    let Some(mut drag) = view.0.drag.get() else {
        return;
    };
    let session = app.session.borrow();
    let Some(session) = session.as_ref() else {
        return;
    };
    let tree = &session.tree;
    drag.target = row_at(tree, y).and_then(|(row, fraction)| {
        let position = DropPosition::at(row.is_folder, row.expanded, fraction);
        tree.can_drop(drag.source, row.id)
            .then_some((row.id, position))
    });
    view.0.drag.set(Some(drag));

    let row = drag
        .target
        .and_then(|(target, _)| tree.rows().iter().position(|row| row.id == target));
    view.0.window.set_drop_row(row.map_or(-1, |row| row as i32));
    if let Some((_, position)) = drag.target {
        view.0.window.set_drop_position(position as i32);
    }
}

fn tree_released(app: &Rc<App>) {
    let Some(view) = view(app) else {
        return;
    };
    view.0.window.set_drop_row(-1);
    let Some(Drag {
        source,
        target: Some((target, position)),
    }) = view.0.drag.take()
    else {
        return;
    };
    // The original's tree loses the moved node's selection for a moment,
    // which builds the input type tree anew.
    view.0.expansion.borrow_mut().expand_all();
    edit(|_, session, samples| session.drop_node(source, target, position, samples));
    reveal_selection(app);
}

fn tree_key(app: &Rc<App>, key: i32, page: f32) {
    if key == 4 {
        menu(app, 5);
        return;
    }
    edit(|_, session, _| {
        let rows = session.tree.rows();
        let current = session
            .selected()
            .and_then(|node| rows.iter().position(|row| row.id == node));
        let Some(current) = current else {
            session.select(rows.first().map(|row| row.id));
            return;
        };
        let row = &rows[current];
        let paged = |down| {
            let heights: Vec<f32> = rows.iter().map(|row| height(row.is_folder)).collect();
            page_target(&heights, current, down, page)
        };
        match key {
            0 if current > 0 => session.select(Some(rows[current - 1].id)),
            1 if current + 1 < rows.len() => session.select(Some(rows[current + 1].id)),
            2 if row.is_folder && row.expanded => session.tree.set_expanded(row.id, false),
            2 => {
                if let Some(parent) = session
                    .tree
                    .parent(row.id)
                    .filter(|&parent| parent != PresetTree::ROOT)
                {
                    session.select(Some(parent));
                }
            }
            3 if row.is_folder && !row.expanded => session.tree.set_expanded(row.id, true),
            3 => {
                if let Some(&child) = session.tree.children(row.id).first() {
                    session.select(Some(child));
                }
            }
            5 => session.select(rows.first().map(|row| row.id)),
            6 => session.select(rows.last().map(|row| row.id)),
            7 | 8 => session.select(Some(rows[paged(key == 8)].id)),
            _ => {}
        }
    });
    reveal_selection(app);
}

fn menu(app: &Rc<App>, entry: i32) {
    let strings = app.strings();
    match entry {
        0 => edit(|_, session, samples| {
            session.new_folder(strings.get(Key::DefaultFolderName), samples);
        }),
        1 => edit(|_, session, samples| {
            session.new_preset(strings.get(Key::DefaultPresetName), samples);
        }),
        2 => edit(|_, session, samples| {
            session.duplicate(strings.get(Key::DefaultPresetName), samples);
        }),
        3 => import(app),
        4 => export(app),
        5 => edit(|_, session, _| session.delete()),
        _ => {}
    }
    reveal_selection(app);
    // A new node's name is ready to be typed over.
    if matches!(entry, 0..=2) {
        Timer::single_shot(Duration::from_millis(50), || {
            with_app(|app| {
                if let Some(view) = view(app) {
                    view.0.window.invoke_focus_name();
                }
            });
        });
    }
}

fn reveal_selection(app: &App) {
    let Some(view) = view(app) else {
        return;
    };
    let place = app.session.borrow().as_ref().and_then(|session| {
        let selected = session.selected()?;
        let mut top = 0.0;
        for row in session.tree.rows() {
            if row.id == selected {
                return Some((top, height(row.is_folder)));
            }
            top += height(row.is_folder);
        }
        None
    });
    if let Some((top, height)) = place {
        view.0.window.invoke_reveal(top, height);
    }
}

fn documents_folder(app: &App) -> String {
    WindowsPlatform
        .template_context(&app.culture())
        .folders
        .documents
}

/// Where the file dialogs start.
fn dialog_folder(app: &App) -> PathBuf {
    let stored = app.with_registry(|registry| registry.import_initial_folder().map(str::to_owned));
    stored
        .map(PathBuf::from)
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| PathBuf::from(documents_folder(app)))
}

fn remember_folder(app: &App, file: &Path) {
    if let Some(folder) = file.parent().filter(|folder| folder.is_dir()) {
        let folder = folder.to_string_lossy().into_owned();
        app.with_registry(|registry| registry.set_import_initial_folder(folder));
    }
}

fn file_dialog(app: &App, title: &str) -> Option<rfd::FileDialog> {
    let view = view(app)?;
    let dialog = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(english::PRESET_FILE_FILTER_NAME, &["xml"])
        .set_directory(dialog_folder(app))
        .set_parent(&view.0.window.window().window_handle());
    Some(dialog)
}

fn import(app: &Rc<App>) {
    let Some(dialog) = file_dialog(app, english::IMPORT_DIALOG_TITLE) else {
        return;
    };
    let Some(path) = dialog.pick_file() else {
        return;
    };
    if !path.is_file() {
        app.error(english::IMPORT_FILE_MISSING, None);
        return;
    }
    remember_folder(app, &path);
    let default_name = app.strings().get(Key::DefaultPresetName);
    // A broken file was an unhandled exception in the original (DECISIONS V16).
    match fc_settings::import_presets(&path, default_name) {
        Ok(presets) => edit(|_, session, samples| session.import(presets, samples)),
        Err(error) => app.error(&chain(&error), None),
    }
}

fn export(app: &Rc<App>) {
    let Some(dialog) = file_dialog(app, english::EXPORT_DIALOG_TITLE) else {
        return;
    };
    let Some(chosen) = dialog.save_file() else {
        return;
    };
    remember_folder(app, &chosen);
    let presets = app
        .session
        .borrow()
        .as_ref()
        .map(SettingsSession::exported_presets)
        .unwrap_or_default();
    if let Err(message) = startup::export_presets(&startup::export_path(chosen), &presets) {
        app.error(&message, None);
    }
}

fn input_clicked(app: &Rc<App>, index: i32) {
    let Some(view) = view(app) else {
        return;
    };
    edit_preset(|preset| {
        let rows = view.0.input_rows.borrow();
        match usize::try_from(index).ok().and_then(|i| rows.get(i)) {
            Some(input_types::Row::Category(group)) => {
                input_types::toggle_category(preset, group);
            }
            Some(input_types::Row::Extension(extension)) => {
                let checked = !input_types::is_checked(preset, extension);
                input_types::set_checked(preset, extension, checked);
            }
            None => {}
        }
    });
}

fn input_expanded(app: &App, index: i32, expanded: bool) {
    let Some(view) = view(app) else {
        return;
    };
    let category = match usize::try_from(index)
        .ok()
        .and_then(|i| view.0.input_rows.borrow().get(i).cloned())
    {
        Some(input_types::Row::Category(group)) => group.category,
        _ => return,
    };
    view.0
        .expansion
        .borrow_mut()
        .set_expanded(category, expanded);
    refresh(app);
}

fn save(app: &Rc<App>) {
    let samples = samples(app);
    let saved = {
        let session = app.session.borrow();
        let mut settings = app.settings.borrow_mut();
        let (Some(session), Some(settings)) = (session.as_ref(), settings.as_mut()) else {
            return;
        };
        if session.tree.has_errors(&samples) {
            return;
        }
        session.apply(settings);
        app.store.save(settings)
    };
    if let Err(error) = saved {
        app.error(
            &english::cant_save("FileConverter.Settings", chain(&error)),
            None,
        );
    }
    closed(app);
}

/// Closing reverts to what is on disk.
fn closed(app: &Rc<App>) {
    let settings = app.read_settings();
    if settings.is_some() {
        *app.settings.borrow_mut() = settings;
    }
    if let Some(session) = app.session.borrow_mut().as_mut() {
        session.detach();
    }
    app.close(Page::Settings);
}

fn field_data(field: &Field) -> ui::FieldData {
    let mut data = ui::FieldData {
        enabled: true,
        ..ui::FieldData::default()
    };
    match field {
        Field::Choice {
            label,
            tooltip,
            options,
            ..
        } => {
            data.kind = 0;
            data.label = label.into();
            data.tip = tooltip.into();
            data.options = widgets::model(options.iter().map(|option| ui::OptionData {
                label: (&option.label).into(),
                tip: (&option.tooltip).into(),
                selected: option.selected,
            }));
        }
        Field::Slider {
            label,
            tooltip,
            enabled,
            slider,
            ..
        } => {
            data.kind = 1;
            data.label = label.into();
            data.tip = tooltip.into();
            data.enabled = *enabled;
            data.ticks = widgets::model(slider.ticks.iter().copied());
            data.position = slider.position;
            data.has_blue = slider.blue.is_some();
            (data.blue_low, data.blue_high) = slider.blue.unwrap_or_default();
            data.value_label = (&slider.value_label).into();
            data.thumb_tip = (&slider.thumb_tip).into();
            data.caption = (&slider.caption).into();
        }
        Field::Combo {
            label,
            tooltip,
            options,
            selected,
            ..
        } => {
            data.kind = 2;
            data.label = label.into();
            data.tip = tooltip.into();
            data.current = *selected as i32;
            data.current_text = options
                .get(*selected)
                .map(String::as_str)
                .unwrap_or("")
                .into();
            data.items = widgets::model(options.iter().map(widgets::item));
        }
        Field::Check { label, checked, .. } => {
            data.kind = 3;
            data.label = label.into();
            data.checked = *checked;
        }
        Field::Heading {
            title,
            codec,
            toggle,
        } => {
            data.kind = 4;
            data.label = title.into();
            data.codec = codec.into();
            data.toggle = toggle.is_some();
            data.checked = toggle.is_some_and(|(_, checked)| checked);
            data.enabled = toggle.is_none_or(|(_, checked)| checked);
        }
        Field::Command {
            label,
            tooltip,
            text,
        } => {
            data.kind = 5;
            data.label = label.into();
            data.tip = tooltip.into();
            data.text = text.into();
        }
    }
    data
}

/// Updates the option rows. Their data holds nested models, which compare by
/// identity, so the view model is compared to keep unchanged rows, and the
/// slider being dragged, as they are.
fn set_fields(view: &View, fields: Vec<Field>) {
    use slint::Model as _;

    let mut shown = view.shown_fields.borrow_mut();
    if view.fields.row_count() == fields.len() {
        for (index, field) in fields.iter().enumerate() {
            if shown.get(index) != Some(field) {
                view.fields.set_row_data(index, field_data(field));
            }
        }
    } else {
        view.fields
            .set_vec(fields.iter().map(field_data).collect::<Vec<_>>());
    }
    *shown = fields;
}

/// Draws the whole window from the session.
fn refresh(app: &App) {
    let Some(SettingsView(view)) = view(app) else {
        return;
    };
    let samples = samples(app);
    let session = app.session.borrow();
    let Some(session) = session.as_ref() else {
        return;
    };
    let window = &view.window;

    refresh_tree(&view, session);
    let selected = session.selected();
    let is_preset = session.selected_preset().is_some();
    window.set_selection(match selected {
        None => 0,
        Some(_) if is_preset => 2,
        Some(_) => 1,
    });
    window.set_can_duplicate(session.can_duplicate());
    let name = selected.map_or("", |node| session.tree.name(node));
    // Writing the same text back would move the caret.
    if window.get_name() != name {
        window.set_name(name.into());
    }
    window.set_name_error(
        selected
            .and_then(|node| session.tree.name_error(node))
            .unwrap_or("")
            .into(),
    );
    window.set_can_save(!session.tree.has_errors(&samples));
    refresh_preset(app, &view, session, &samples);
    refresh_options(app, &view, session);
}

fn refresh_tree(view: &View, session: &SettingsSession) {
    let mut top = 0.0;
    let mut selected_bottom = 0.0;
    let rows = session.tree.rows();
    let data: Vec<_> = rows
        .iter()
        .map(|row| {
            let height = height(row.is_folder);
            let data = ui::PresetRow {
                y: top,
                height,
                depth: row.depth as i32,
                folder: row.is_folder,
                expanded: row.expanded,
                name: (&row.name).into(),
                error: row.highlighted,
                selected: session.selected() == Some(row.id),
            };
            top += height;
            if data.selected {
                selected_bottom = top;
            }
            data
        })
        .collect();
    widgets::update(&view.rows, data);
    view.window.set_rows_height(top);
    view.window.set_selected_bottom(selected_bottom);
}

fn refresh_preset(app: &App, view: &View, session: &SettingsSession, samples: &SampleContext) {
    let window = &view.window;
    let preset = session.selected_preset();
    view.expansion.borrow_mut().show(
        session
            .selected()
            .zip(preset.map(fc_core::ConversionPreset::output_type)),
    );
    let Some(preset) = preset else {
        set_fields(view, Vec::new());
        view.inputs.set_vec(Vec::new());
        view.input_rows.borrow_mut().clear();
        return;
    };
    let strings = app.strings();
    let output = preset.output_type();

    let entries = output_entries();
    let items = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            Some(output) => widgets::item(output.name()),
            // A title names the category of the entry below it.
            None => ui::DropItem {
                text: entries
                    .get(index + 1)
                    .copied()
                    .flatten()
                    .map_or("", |next| strings.category(editor::output_category(next)))
                    .into(),
                header: true,
            },
        });
    window.set_output_items(widgets::model(items));
    let current = entries.iter().position(|&entry| entry == Some(output));
    window.set_output_current(current.map_or(-1, |index| index as i32));
    window.set_output_text(current.map_or("", |_| output.name()).into());

    let numbers = NumberStyle::for_culture(&app.culture());
    set_fields(view, editor::fields(preset, &view.strings, numbers));

    let template = preset.output_file_name_template.as_deref().unwrap_or("");
    if window.get_template() != template {
        window.set_template(template.into());
    }
    window.set_template_error(samples.template_error(preset).unwrap_or_default().into());
    window.set_preview(
        samples
            .output_path(output, preset.output_file_name_template.as_deref())
            .unwrap_or_default()
            .into(),
    );

    refresh_inputs(view, &strings, preset);
    window.set_actions(widgets::model(
        PostConversionAction::ALL
            .iter()
            .map(|&action| widgets::item(strings.post_conversion_action(action))),
    ));
    let action = PostConversionAction::ALL
        .iter()
        .position(|&action| action == preset.post_action)
        .unwrap_or(0);
    window.set_action_current(action as i32);
    window.set_action_text(strings.post_conversion_action(preset.post_action).into());
}

fn refresh_inputs(view: &View, strings: &Strings, preset: &fc_core::ConversionPreset) {
    let warning = |extension: &str| -> slint::SharedString {
        let Some(office) = OfficeApp::for_extension(extension)
            .filter(|&office| view.unavailable_office.contains(&Some(office)))
        else {
            return slint::SharedString::default();
        };
        view.strings
            .get(match office {
                OfficeApp::Word => Key::ErrorMicrosoftWordIsNotAvailable,
                OfficeApp::Excel => Key::ErrorMicrosoftExcelIsNotAvailable,
                OfficeApp::PowerPoint => Key::ErrorMicrosoftPowerPointIsNotAvailable,
            })
            .into()
    };
    let expansion = view.expansion.borrow();
    let shown = input_types::rows(preset.output_type(), &expansion);
    let data = shown.iter().map(|row| match row {
        input_types::Row::Category(group) => ui::InputRow {
            category: true,
            label: strings.category(group.category).into(),
            state: match input_types::category_state(preset, group) {
                CheckState::Unchecked => 0,
                CheckState::Checked => 1,
                CheckState::Mixed => 2,
            },
            warning: slint::SharedString::default(),
            expanded: expansion.is_expanded(group.category),
        },
        &input_types::Row::Extension(extension) => ui::InputRow {
            category: false,
            label: extension.into(),
            state: i32::from(input_types::is_checked(preset, extension)),
            warning: warning(extension),
            expanded: false,
        },
    });
    widgets::update(&view.inputs, data.collect());
    *view.input_rows.borrow_mut() = shown;
}

fn refresh_options(app: &App, view: &View, session: &SettingsSession) {
    let window = &view.window;
    let options = &session.options;
    let strings = app.strings();

    window.set_languages(widgets::model(
        LANGUAGES
            .iter()
            .map(|language| widgets::item(language.display_name())),
    ));
    let language = options.language.as_deref().and_then(Language::find);
    let current = LANGUAGES.iter().position(|entry| Some(entry) == language);
    window.set_language_current(current.map_or(-1, |index| index as i32));
    window.set_language_text(
        language
            .map(Language::display_name)
            .unwrap_or_default()
            .into(),
    );

    let (low, high) = CONCURRENCY_RANGE;
    let concurrency = session.concurrency_position();
    window.set_concurrency_position((concurrency - low) / (high - low));
    window.set_concurrency_tip(format!("{concurrency}").into());
    window.set_exit_when_finished(options.exit_when_conversions_finished);
    let delay = options.exit_delay_seconds;
    window.set_delay_position((delay / 10.0).clamp(0.0, 1.0));
    let numbers = NumberStyle::for_culture(&app.culture());
    window.set_delay_label(english::duration_in_seconds(f64::from(delay), numbers.decimal).into());
    window.set_check_updates(options.check_upgrade_at_startup);
    window.set_clipboard(options.copy_files_to_clipboard);
    window.set_hardware(widgets::model(
        HardwareAcceleration::ALL
            .iter()
            .map(|&mode| widgets::item(strings.hardware_acceleration(mode))),
    ));
    let mode = HardwareAcceleration::ALL
        .iter()
        .position(|&mode| mode == options.hardware_acceleration)
        .unwrap_or(0);
    window.set_hardware_current(mode as i32);
    window.set_hardware_text(
        strings
            .hardware_acceleration(options.hardware_acceleration)
            .into(),
    );

    let mut change_log = view.strings.change_log_header();
    if let Some(text) = &app.upgrade.borrow().change_log {
        change_log.push_str(text);
    }
    window.set_change_log(widgets::markdown_blocks(&change_log));
    window.set_change_log_link(!app.change_log_link_used.get());
}

/// Redraws the About tab after the change log arrived.
pub fn change_log_arrived(app: &App) {
    refresh(app);
}
