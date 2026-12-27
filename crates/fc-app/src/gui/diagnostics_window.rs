//! The live view of the logs.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use fc_core::APP_VERSION;
use fc_i18n::{Key, english};
use slint::{CloseRequestResponse, ComponentHandle as _, Timer, TimerMode};

use super::{App, ui, widgets, with_app};
use crate::navigation::Page;

const REFRESH: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Shown {
    revision: Cell<u64>,
    tabs: Cell<usize>,
}

pub struct DiagnosticsView {
    window: ui::DiagnosticsWindow,
    refresh: Timer,
    shown: Rc<Shown>,
}

impl DiagnosticsView {
    pub fn hide(&self) {
        self.refresh.stop();
        let _ = self.window.hide();
    }
}

fn update(app: &App, window: &ui::DiagnosticsWindow, shown: &Shown) {
    let revision = app.diagnostics.revision();
    let tabs = app.diagnostics.tabs();
    if tabs.len() != shown.tabs.get() {
        window.set_tabs(widgets::model(
            tabs.iter().map(|tab| slint::SharedString::from(&tab.name)),
        ));
        shown.tabs.set(tabs.len());
    }
    shown.revision.set(revision);
    let current = usize::try_from(window.get_current()).unwrap_or(0);
    let content = tabs.get(current).map_or("", |tab| tab.content.as_str());
    // Setting the text moves the view, so only do it for new lines.
    if window.get_content() != content {
        window.set_content(content.into());
    }
}

pub fn open(app: &Rc<App>) -> Result<(), slint::PlatformError> {
    let window = ui::DiagnosticsWindow::new()?;
    window.set_window_title(english::window_title(APP_VERSION).into());
    window.set_heading(app.strings().get(Key::Diagnostics).into());
    window.window().on_close_requested(|| {
        with_app(|app| app.close(Page::Diagnostics));
        CloseRequestResponse::KeepWindowShown
    });
    window.on_select(|index| {
        with_app(|app| {
            let windows = app.windows.borrow();
            if let Some(view) = &windows.diagnostics {
                view.window.set_current(index);
                update(app, &view.window, &view.shown);
            }
        });
    });

    let shown = Rc::new(Shown::default());
    update(app, &window, &shown);
    window.show()?;
    let refresh = Timer::default();
    refresh.start(TimerMode::Repeated, REFRESH, || {
        with_app(|app| {
            let windows = app.windows.borrow();
            if let Some(view) = &windows.diagnostics
                && app.diagnostics.revision() != view.shown.revision.get()
            {
                update(app, &view.window, &view.shown);
            }
        });
    });
    app.windows.borrow_mut().diagnostics = Some(DiagnosticsView {
        window,
        refresh,
        shown,
    });
    Ok(())
}
