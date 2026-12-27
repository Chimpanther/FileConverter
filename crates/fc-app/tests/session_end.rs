//! The end of the Windows session saves the application's state before the
//! message that announces it returns, as Windows may end the process then.
#![cfg(windows)]
// Plays the part of Windows: finds the hidden window and sends it the query.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use fc_app::gui::{Config, run_with};
use fc_app::upgrade::{Http, HttpError};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, SendMessageW, WM_QUERYENDSESSION,
};
use windows::core::w;

/// Reports the version check, which finds nothing newer.
struct UpToDate(Sender<()>);

impl Http for UpToDate {
    fn get(&self, _url: &str) -> Result<Vec<u8>, HttpError> {
        let _ = self.0.send(());
        Ok(b"<Version><Latest Major=\"0\" Minor=\"1\"/></Version>".to_vec())
    }

    fn download(
        &self,
        url: &str,
        _path: &Path,
        _progress: &mut dyn FnMut(i32),
    ) -> Result<(), HttpError> {
        panic!("unexpected download of {url}");
    }
}

/// The listener's window of this process.
fn listener_window() -> Option<HWND> {
    let mut previous = None;
    loop {
        // SAFETY: the class name is static; a stale `previous` only ends the
        // search.
        let window =
            unsafe { FindWindowExW(None, previous, w!("FileConverterSessionEnd"), None) }.ok()?;
        let mut process = 0;
        // SAFETY: `process` is live for the call.
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        // SAFETY: takes no arguments.
        if process == unsafe { GetCurrentProcessId() } {
            return Some(window);
        }
        previous = Some(window);
    }
}

fn logs(user_data: &Path) -> String {
    let folder: PathBuf = std::fs::read_dir(user_data)
        .expect("user data")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .expect("a diagnostics folder");
    std::fs::read_to_string(folder.join("Diagnostics1.log")).expect("the log")
}

#[test]
#[ignore = "opens the settings window: needs a display (xvfb-run)"]
fn the_end_of_the_session_saves_before_it_returns() {
    let root = std::env::temp_dir().join(format!("fc-app-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (user, application) = (root.join("user"), root.join("app"));
    std::fs::create_dir_all(&user).expect("temporary folder");
    std::fs::create_dir_all(&application).expect("temporary folder");
    std::fs::write(
        application.join("Settings.default.xml"),
        include_str!("../../../Application/FileConverter/Settings.default.xml"),
    )
    .expect("writable");

    let (checked, check) = channel();
    let user_data = user.clone();
    let windows_side = std::thread::spawn(move || {
        check
            .recv_timeout(Duration::from_secs(60))
            .expect("version check");
        // Let its result reach the user interface thread.
        std::thread::sleep(Duration::from_secs(2));
        let window = listener_window().expect("the listener's window");
        assert!(!user_data.join("Registry.xml").exists());
        // SAFETY: a message without pointers.
        let answer =
            unsafe { SendMessageW(window, WM_QUERYENDSESSION, Some(WPARAM(0)), Some(LPARAM(0))) };
        assert_eq!(answer, LRESULT(1));
        // Saved already, not when the application gets round to ending.
        let registry = std::fs::read_to_string(user_data.join("Registry.xml")).expect("saved");
        assert!(registry.contains("LastUpdateCheckDate"), "{registry}");
        let log = logs(&user_data);
        assert!(
            log.contains("Exit application.\r\nDiagnostics manager released correctly."),
            "{log}"
        );
    });

    // Returns because the session ends: nothing closes the window.
    let _ = run_with(Config {
        args: vec!["FileConverter.exe".to_owned(), "--settings".to_owned()],
        user_data_dir: user.clone(),
        application_dir: application,
        http: Arc::new(UpToDate(checked)),
    });
    windows_side.join().expect("the checks");

    // The exit handling ran once.
    assert_eq!(logs(&user).matches("Exit application.").count(), 1);
    let _ = std::fs::remove_dir_all(&root);
}
