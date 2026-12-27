//! [`WindowsPlatform`] through the trait the engines use.
#![cfg(windows)]

use std::sync::atomic::AtomicBool;

use fc_core::OfficeApp;
use fc_engine::platform::{CdError, Platform};
use fc_windows::WindowsPlatform;

#[test]
fn the_system_drive_holds_no_audio_tracks() {
    let platform = WindowsPlatform;
    assert!(!platform.is_cd_drive(r"C:\"));
    let output = std::env::temp_dir().join(format!("fc-no-cd-{}.wav", std::process::id()));
    let result = platform.read_cd_track(
        r"C:\",
        1,
        &output.to_string_lossy(),
        &mut |_| panic!("no progress expected"),
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(CdError::NotACdDrive));
    assert!(!output.exists());
}

/// Only meaningful without Office, as on the Wine test machine; nothing is
/// started when it is installed.
#[test]
fn without_office_counting_gives_one_and_export_is_unusable() {
    let platform = WindowsPlatform;
    for app in [OfficeApp::Word, OfficeApp::Excel, OfficeApp::PowerPoint] {
        if platform.office_available(app) {
            println!("{app:?} is installed; skipped");
            continue;
        }
        assert_eq!(platform.office_page_count(app, r"C:\none.doc"), Ok(1));
        assert_eq!(
            platform.office_export_pdf(app, r"C:\none.doc", r"C:\none.pdf"),
            Err(String::new())
        );
    }
}

#[test]
fn template_context_has_folders_and_a_clock() {
    let context = WindowsPlatform.template_context("fr-FR");
    assert!(!context.folders.documents.is_empty());
    assert!(context.now.year >= 2024);
    assert_eq!(context.locale.month_names[0], "janvier");
}
