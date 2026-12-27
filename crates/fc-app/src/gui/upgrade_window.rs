//! The upgrade window and the download behind it
//! (`UpgradeViewModel.cs`).

use std::rc::Rc;
use std::sync::Arc;

use fc_i18n::{Key, english};
use slint::{CloseRequestResponse, ComponentHandle as _};

use super::{App, post, settings, ui, widgets, with_app};
use crate::navigation::Page;
use crate::startup::chain;
use crate::upgrade::{Upgrade, change_log};

fn show_state(window: &ui::UpgradeWindow, upgrade: &Upgrade) {
    window.set_not_started(upgrade.not_started());
    window.set_in_progress(upgrade.in_progress());
    window.set_done(upgrade.done());
    window.set_progress(upgrade.progress() as f32 / 100.0);
    window.set_change_log(widgets::markdown_blocks(
        upgrade.change_log.as_deref().unwrap_or(""),
    ));
}

fn refresh(app: &App) {
    if let Some(window) = &app.windows.borrow().upgrade {
        show_state(window, &app.upgrade.borrow());
    }
}

/// Downloads the change log, showing a placeholder meanwhile.
pub fn request_change_log(app: &Rc<App>) {
    app.upgrade.borrow_mut().change_log =
        Some(app.strings().get(Key::DownloadingChangeLog).to_owned());
    refresh(app);
    let http = Arc::clone(&app.config.http);
    let spawned = std::thread::Builder::new().spawn(move || {
        let result = change_log(http.as_ref()).map_err(|error| chain(&*error));
        post(move |app| match result {
            Ok(text) => {
                app.upgrade.borrow_mut().change_log = Some(text);
                refresh(app);
                settings::change_log_arrived(app);
            }
            Err(_) => app.error(english::CHANGE_LOG_FAILED, None),
        });
    });
    if let Err(error) = spawned {
        app.error(&chain(&error), None);
    }
}

pub fn open(app: &Rc<App>) -> Result<(), slint::PlatformError> {
    let window = ui::UpgradeWindow::new()?;
    let strings = app.strings();
    let text = |key| slint::SharedString::from(strings.get(key));
    window.set_text(ui::UpgradeText {
        title: text(Key::UpgradeWindowTitle),
        available: text(Key::UpgradeAvailable),
        download_title: text(Key::DownloadAndInstallButtonTitle),
        download_description: text(Key::DownloadAndInstallButtonDescription),
        progress_title: text(Key::UpgradeDownloadInProgress),
        install_title: text(Key::InstallButtonTitle),
        install_description: text(Key::InstallButtonDescription),
    });
    window.on_download(|| with_app(download));
    window.on_install(|| with_app(|app| app.close(Page::Upgrade)));
    window.window().on_close_requested(|| {
        with_app(|app| app.close(Page::Upgrade));
        CloseRequestResponse::KeepWindowShown
    });
    show_state(&window, &app.upgrade.borrow());
    window.show()?;
    widgets::center(&window);
    app.windows.borrow_mut().upgrade = Some(window);
    // The original's view model is created once and fetches the log then.
    if !app.change_log_requested.replace(true) {
        request_change_log(app);
    }
    Ok(())
}

fn download_finished(app: &Rc<App>, result: Result<(), String>) {
    match result {
        Ok(()) => app.upgrade.borrow_mut().downloaded(),
        Err(cause) => {
            app.error(english::UPGRADE_DOWNLOAD_FAILED, None);
            app.log(&cause);
            app.upgrade.borrow_mut().failed();
        }
    }
    refresh(app);
}

/// "Install when I exit": starts the download and closes the window.
fn download(app: &Rc<App>) {
    let started = app.upgrade.borrow_mut().start(&std::env::temp_dir());
    match started {
        Ok((url, path)) => {
            let http = Arc::clone(&app.config.http);
            let spawned = std::thread::Builder::new().spawn(move || {
                let result = http.download(&url, &path, &mut |percent| {
                    post(move |app| {
                        app.upgrade.borrow_mut().set_progress(percent);
                        refresh(app);
                    });
                });
                let result = result.map_err(|error| chain(&*error));
                post(move |app| download_finished(app, result));
            });
            match spawned {
                Ok(thread) => *app.download.borrow_mut() = Some(thread),
                Err(error) => download_finished(app, Err(chain(&error))),
            }
        }
        Err(error) => app.log(&format!("Failed to download upgrade: {error}.")),
    }
    app.close(Page::Upgrade);
}
