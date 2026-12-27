//! `FileConverter.exe`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    fc_app::gui::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("FileConverter runs on Windows only.");
    std::process::ExitCode::FAILURE
}
