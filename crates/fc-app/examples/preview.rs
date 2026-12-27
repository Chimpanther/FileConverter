//! Runs the real application against a pretend update server, to look at and
//! exercise the upgrade window without publishing a release. Not shipped.
//!
//! `preview <application folder> <user data folder> [application arguments]`
//!
//! The "installer" it downloads is a batch file that writes
//! `upgrade-launched.txt` next to itself.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    preview::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The preview runs on Windows only.");
}

#[cfg(windows)]
mod preview {
    use std::path::Path;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::time::Duration;

    use fc_app::gui::{Config, run_with};
    use fc_app::upgrade::{Http, HttpError, save_body};

    const VERSION: &str = "<Version><Latest Major=\"9\" Minor=\"9\" Patch=\"0\"/>\
        <URL>https://example.invalid/releases/preview-installer.bat</URL></Version>";
    const CHANGE_LOG: &str = "# Change Log\r\n\r\n## Version 9.9\r\n\r\n\
        - New: a pretend release with a **bold** word and a [link](https://example.invalid).\r\n\
        - Fixes: nothing, this is the preview.\r\n";
    const INSTALLER: &[u8] = b"@echo off\r\necho launched> \"%~dp0upgrade-launched.txt\"\r\n";

    struct Pretend;

    impl Http for Pretend {
        fn get(&self, url: &str) -> Result<Vec<u8>, HttpError> {
            let body = if url.ends_with("version.xml") {
                VERSION
            } else {
                CHANGE_LOG
            };
            Ok(body.as_bytes().to_vec())
        }

        fn download(
            &self,
            _url: &str,
            path: &Path,
            progress: &mut dyn FnMut(i32),
        ) -> Result<(), HttpError> {
            for percent in (0..100).step_by(5) {
                progress(percent);
                std::thread::sleep(Duration::from_millis(500));
            }
            save_body(
                &mut &*INSTALLER,
                Some(INSTALLER.len() as u64),
                path,
                progress,
            )?;
            Ok(())
        }
    }

    pub fn run() -> ExitCode {
        let mut args: Vec<String> = std::env::args().collect();
        if args.len() < 3 {
            eprintln!("usage: preview <application folder> <user data folder> [arguments]");
            return ExitCode::FAILURE;
        }
        let mut folders = args.drain(1..3);
        let (Some(application_dir), Some(user_data_dir)) = (folders.next(), folders.next()) else {
            return ExitCode::FAILURE;
        };
        drop(folders);
        run_with(Config {
            args,
            user_data_dir: user_data_dir.into(),
            application_dir: application_dir.into(),
            http: Arc::new(Pretend),
        })
    }
}
