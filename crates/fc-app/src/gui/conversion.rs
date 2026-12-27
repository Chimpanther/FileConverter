//! The conversion window and the queue behind it.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use fc_core::{APP_VERSION, ConversionPreset, Settings};
use fc_engine::{Engine, Job, JobHandle, JobNotice, JobStatus};
use fc_i18n::{Key, english};
use fc_queue::{QueueEvent, QueueHandle, QueueOptions, QueueOutcome};
use fc_windows::{Taskbar, TaskbarState, WindowsPlatform};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use slint::{CloseRequestResponse, ComponentHandle as _, Model as _, Timer, TimerMode, VecModel};

use super::{App, post, ui, widgets, with_app};
use crate::conversion::{Countdown, CountdownStep, Indicator, Row, drain, taskbar};
use crate::navigation::Page;
use crate::startup::chain;

/// How often the rows look at their jobs.
const REFRESH: Duration = Duration::from_millis(100);

/// What the queue has to tell the user interface.
enum Report {
    Notice(JobNotice),
    Finished(QueueOutcome),
}

#[derive(Default)]
struct TaskbarView {
    list: Option<Taskbar>,
    shown: Option<(Indicator, f32)>,
}

pub struct Conversion {
    handles: Vec<JobHandle>,
    queue: Option<QueueHandle<JobHandle>>,
    /// Kept here rather than in the posted work, which is dropped once the
    /// event loop has ended.
    reports: Receiver<Report>,
    seen: Vec<JobStatus>,
    rows: Rc<VecModel<ui::JobRow>>,
    refresh: Timer,
    taskbar: TaskbarView,
    countdown: Option<Countdown>,
    exit_timer: Timer,
    clipboard: Option<JoinHandle<()>>,
}

fn row(app: &App, status: &JobStatus) -> ui::JobRow {
    let row = Row::new(status, &app.strings(), Instant::now());
    ui::JobRow {
        output: row.output_path.into(),
        input: row.input_path.into(),
        error: row.error.into(),
        label: row.label.into(),
        state: row.state as i32,
        progress: row.progress,
        remaining: row.remaining.into(),
        cancel_enabled: row.cancel_enabled,
    }
}

/// One job per input, sharing the engine of this run.
pub fn create_jobs(
    app: &App,
    settings: &Settings,
    preset: &ConversionPreset,
    files: Vec<String>,
) -> Vec<Job> {
    let mut engine = Engine::new(Arc::new(WindowsPlatform), &app.config.application_dir);
    engine.culture = settings.language.clone().unwrap_or_else(|| app.culture());
    engine.archive_folder_name = app.strings().get(Key::ConversionArchives).to_owned();
    engine.hardware = settings.hardware_acceleration;
    let diagnostics = Arc::clone(&app.diagnostics);
    engine.log = Arc::new(move |message| diagnostics.log(message));
    let engine = Arc::new(engine);
    let preset = Arc::new(preset.clone());
    files
        .into_iter()
        .map(|file| Job::new(Arc::clone(&engine), Arc::clone(&preset), file))
        .collect()
}

pub fn open(app: &Rc<App>) -> Result<(), slint::PlatformError> {
    let window = ui::ConversionWindow::new()?;
    let strings = app.strings();
    window.set_window_title(english::window_title(APP_VERSION).into());
    window.set_heading(strings.get(Key::ConversionQueueTitle).into());
    window.set_converted_from(strings.get(Key::ConvertedFrom).into());
    window.set_cancel_tip(strings.get(Key::CancelJobTooltip).into());
    window.set_logs_tip(strings.get(Key::DiagnosticsButtonTooltip).into());
    window.set_settings_tip(strings.get(Key::SettingsButtonTooltip).into());

    window.on_show_diagnostics(|| with_app(|app| app.show(Page::Diagnostics)));
    window.on_show_settings(|| with_app(|app| app.show(Page::Settings)));
    window.on_cancel(|index| {
        with_app(|app| {
            let handle = app.conversion.borrow().as_ref().and_then(|conversion| {
                conversion
                    .handles
                    .get(usize::try_from(index).ok()?)
                    .cloned()
            });
            if let Some(handle) = handle {
                handle.cancel();
            }
        });
    });
    window.window().on_close_requested(|| {
        with_app(|app| app.close(Page::Main));
        CloseRequestResponse::KeepWindowShown
    });
    window.show()?;
    widgets::center(&window);
    app.windows.borrow_mut().main = Some(window);
    Ok(())
}

/// Builds the rows and starts the queue.
pub fn start(app: &Rc<App>, settings: &Settings, jobs: Vec<Job>) {
    let handles: Vec<JobHandle> = jobs.iter().map(Job::handle).collect();
    let seen: Vec<JobStatus> = handles.iter().map(JobHandle::status).collect();
    let rows = Rc::new(VecModel::from_iter(
        seen.iter().map(|status| row(app, status)),
    ));
    if let Some(window) = &app.windows.borrow().main {
        window.set_jobs(rows.clone().into());
    }

    let threads = settings.max_simultaneous_conversions;
    app.log(&format!("Maximum number of conversion threads: {threads}"));
    if threads <= 0 {
        // The original prints the setting twice, not the processor count.
        app.log(&format!(
            "The number of processors on this computer is {threads}. Set the default number of \
             conversion threads to {threads}"
        ));
    }
    let mut options = QueueOptions::from(settings);
    // Whether to copy is decided when the queue ends.
    options.copy_files_to_clipboard = true;
    let (report, reports) = channel();
    let queue = fc_queue::start(jobs, options, move |event| {
        let message = match event {
            QueueEvent::Notice(_, notice) => Report::Notice(notice),
            QueueEvent::Finished(outcome) => Report::Finished(outcome),
            QueueEvent::Prepared | QueueEvent::Started(_) | QueueEvent::Changed(_) => return,
        };
        // Fails only once the application has finished waiting for the queue.
        if report.send(message).is_ok() {
            post(deliver);
        }
    });
    let queue = match queue {
        Ok(queue) => Some(queue),
        Err(error) => {
            app.error(&chain(&error), None);
            None
        }
    };

    let refresh_timer = Timer::default();
    refresh_timer.start(TimerMode::Repeated, REFRESH, || {
        with_app(|app| refresh(app))
    });
    *app.conversion.borrow_mut() = Some(Conversion {
        handles,
        queue,
        reports,
        seen,
        rows,
        refresh: refresh_timer,
        taskbar: TaskbarView::default(),
        countdown: None,
        exit_timer: Timer::default(),
        clipboard: None,
    });
}

fn native_handle(window: &ui::ConversionWindow) -> Option<isize> {
    let handle = window.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Updates the rows of changed jobs and the taskbar indicator.
fn refresh(app: &App) {
    let mut borrowed = app.conversion.borrow_mut();
    let Some(conversion) = borrowed.as_mut() else {
        return;
    };
    for (index, (handle, seen)) in conversion
        .handles
        .iter()
        .zip(&mut conversion.seen)
        .enumerate()
    {
        let status = handle.status();
        if status != *seen && index < conversion.rows.row_count() {
            conversion.rows.set_row_data(index, row(app, &status));
            *seen = status;
        }
    }

    let state = taskbar(conversion.seen.iter().map(|s| (s.state, s.progress)));
    if conversion.taskbar.shown == Some(state) {
        return;
    }
    let Some(hwnd) = app.windows.borrow().main.as_ref().and_then(native_handle) else {
        return;
    };
    if conversion.taskbar.list.is_none() {
        conversion.taskbar.list = Taskbar::new().ok();
    }
    if let Some(list) = &conversion.taskbar.list {
        let (indicator, value) = state;
        let indicator = match indicator {
            Indicator::None => TaskbarState::None,
            Indicator::Normal => TaskbarState::Normal,
            Indicator::Error => TaskbarState::Error,
        };
        // Cosmetic; a failure changes nothing else.
        let _ = list.set(hwnd, indicator, value);
        conversion.taskbar.shown = Some(state);
    }
}

/// Handles the oldest report. Only one is taken, as a message box runs an event
/// loop that delivers the next.
fn deliver(app: &Rc<App>) {
    let report = app
        .conversion
        .borrow()
        .as_ref()
        .and_then(|conversion| conversion.reports.try_recv().ok());
    match report {
        Some(Report::Notice(notice)) => notify(app, &notice),
        Some(Report::Finished(outcome)) => finished(app, outcome),
        None => {}
    }
}

/// A problem the original showed in a message box.
fn notify(app: &App, notice: &JobNotice) {
    let message = notice.resource_key().and_then(Key::from_name).map_or_else(
        || notice.to_string(),
        |key| app.strings().get(key).to_owned(),
    );
    app.error(&message, None);
}

fn copy_to_clipboard(app: &App, files: Vec<String>) -> Option<JoinHandle<()>> {
    let diagnostics = Arc::clone(&app.diagnostics);
    std::thread::Builder::new()
        .name("CopyFilesToClipboardThread".to_owned())
        .spawn(move || match fc_windows::set_clipboard_files(&files) {
            Ok(()) => {
                diagnostics.log("Output files copied to the clipboard:");
                for file in &files {
                    diagnostics.log(&format!("  {file}"));
                }
            }
            Err(error) => {
                diagnostics.log("Can't copy files to the clipboard.");
                diagnostics.log(&format!("An exception has been thrown: {error}."));
            }
        })
        .ok()
}

fn finished(app: &Rc<App>, outcome: QueueOutcome) {
    refresh(app);
    // Opening the settings does not replace these until the window closes.
    let Some(settings) = app.settings.borrow().clone() else {
        return;
    };
    if let Some(files) = outcome.clipboard
        && settings.copy_files_to_clipboard
    {
        let thread = copy_to_clipboard(app, files);
        if let Some(conversion) = app.conversion.borrow_mut().as_mut() {
            conversion.clipboard = thread;
        }
    }
    if !settings.exit_when_conversions_finished
        || app.auto_exit_cancelled.get()
        || !outcome.all_succeeded
    {
        return;
    }
    let (countdown, step) = Countdown::start(settings.exit_delay_seconds);
    if let Some(conversion) = app.conversion.borrow_mut().as_mut() {
        conversion.countdown = Some(countdown);
        conversion
            .exit_timer
            .start(TimerMode::Repeated, Duration::from_secs(1), || {
                with_app(tick);
            });
    }
    apply(app, step);
}

fn tick(app: &Rc<App>) {
    let step = app
        .conversion
        .borrow_mut()
        .as_mut()
        .and_then(|conversion| conversion.countdown.as_mut())
        .map(Countdown::tick);
    if let Some(step) = step {
        apply(app, step);
    }
}

fn set_information(app: &App, message: &str) {
    if let Some(window) = &app.windows.borrow().main {
        window.set_information(message.into());
    }
}

fn apply(app: &Rc<App>, step: CountdownStep) {
    let (CountdownStep::Wait(remaining) | CountdownStep::Exit(remaining)) = step;
    set_information(app, &app.strings().exit_countdown(remaining));
    if let CountdownStep::Exit(_) = step {
        if let Some(conversion) = app.conversion.borrow().as_ref() {
            conversion.exit_timer.stop();
        }
        app.shutdown();
    }
}

/// Abandons the countdown.
pub fn clear_countdown(app: &App) {
    if let Some(conversion) = app.conversion.borrow_mut().as_mut() {
        conversion.countdown = None;
        conversion.exit_timer.stop();
    }
    set_information(app, "");
}

/// Waits for the queue and the clipboard before the process ends.
pub fn wait(app: &App) {
    let Some(mut conversion) = app.conversion.borrow_mut().take() else {
        return;
    };
    conversion.refresh.stop();
    conversion.exit_timer.stop();
    if let Some(queue) = conversion.queue.take() {
        // The window was closed with jobs still running: show their notices.
        drain(
            &conversion.reports,
            || !queue.is_finished(),
            |report| {
                // The end of the queue is handled below.
                if let Report::Notice(notice) = report {
                    notify(app, &notice);
                }
            },
        );
        let outcome = queue.wait();
        let copy = app
            .settings
            .borrow()
            .as_ref()
            .is_some_and(|settings| settings.copy_files_to_clipboard);
        // The window was closed before the queue ended.
        if conversion.clipboard.is_none()
            && copy
            && let Some(files) = outcome.clipboard
        {
            conversion.clipboard = copy_to_clipboard(app, files);
        }
    }
    if let Some(thread) = conversion.clipboard.take()
        && thread.join().is_err()
    {
        app.log("Can't copy files to the clipboard.");
    }
}
