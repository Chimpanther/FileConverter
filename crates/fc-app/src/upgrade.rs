//! The update check and download (`UpgradeService.cs`).
//!
//! As the UI promises and the original intended, a downloaded installer is
//! started when the application exits (DECISIONS V12).

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fc_core::{APP_VERSION, Version};
use fc_settings::VersionFile;

const BASE_URI: &str = "https://raw.githubusercontent.com/Tichau/FileConverter/master/";
const CHANGE_LOG: &str = "CHANGELOG.md";
const VERSION_FILE: &str = "version.xml";

pub fn version_url() -> String {
    format!("{BASE_URI}{VERSION_FILE}")
}

pub fn change_log_url() -> String {
    format!("{BASE_URI}{CHANGE_LOG}")
}

/// The key of the last successful check in `Registry.xml`.
pub const LAST_CHECK_KEY: &str = "LastUpdateCheckDate";

/// 100 ns ticks in a day.
const DAY: i64 = 24 * 60 * 60 * 10_000_000;

/// A Windows `FILETIME`: 100 ns ticks since 1601-01-01 UTC.
pub fn file_time(time: SystemTime) -> i64 {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = i64::try_from(since.as_nanos() / 100).unwrap_or(i64::MAX);
    UNIX_EPOCH_TICKS.saturating_add(ticks)
}

/// Whether more than a day passed since the check recorded in `Registry.xml`.
///
/// # Errors
///
/// Returns the conversion error text for a value that is not a number; the
/// original reports it and checks as if there were none.
pub fn check_is_due(last: Option<&str>, now: i64) -> (bool, Option<String>) {
    let (last, problem) = match last.map(|text| text.trim().parse::<i64>()) {
        None => (0, None),
        Some(Ok(value)) => (value, None),
        Some(Err(error)) => (0, Some(error.to_string())),
    };
    // A negative file time is rejected by .NET, which skips the check.
    (last >= 0 && now.saturating_sub(last) > DAY, problem)
}

/// The errors of a request.
pub type HttpError = Box<dyn std::error::Error + Send + Sync>;

/// The network, so that the flow can be tested without it.
pub trait Http: Send + Sync {
    /// The body of a successful request.
    ///
    /// # Errors
    ///
    /// When the request does not succeed.
    fn get(&self, url: &str) -> Result<Vec<u8>, HttpError>;

    /// Saves a download to `path`, reporting the percentage done.
    ///
    /// # Errors
    ///
    /// When the request or writing the file does not succeed.
    fn download(
        &self,
        url: &str,
        path: &Path,
        progress: &mut dyn FnMut(i32),
    ) -> Result<(), HttpError>;
}

/// Downloads and parses `version.xml`.
///
/// # Errors
///
/// When it cannot be downloaded or is not a version document.
pub fn latest_version(http: &dyn Http) -> Result<VersionFile, HttpError> {
    let bytes = http.get(&version_url())?;
    Ok(fc_settings::read_version_file(&fc_settings::decode(
        &bytes,
    ))?)
}

/// Downloads the change log.
///
/// # Errors
///
/// When the request does not succeed.
pub fn change_log(http: &dyn Http) -> Result<String, HttpError> {
    let bytes = http.get(&change_log_url())?;
    Ok(fc_settings::decode(&bytes).into_owned())
}

/// Copies a response body to a file, reporting whole percentages as they are
/// reached; without a known length the progress stays at 0.
///
/// # Errors
///
/// When reading the body or writing the file fails, or the body ends before
/// `total` bytes.
pub fn save_body(
    body: &mut dyn Read,
    total: Option<u64>,
    path: &Path,
    progress: &mut dyn FnMut(i32),
) -> io::Result<()> {
    let mut file = File::create(path)?;
    let mut buffer = vec![0; 64 * 1024];
    let (mut received, mut reported) = (0_u64, 0_i32);
    loop {
        let read = match body.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        file.write_all(&buffer[..read])?;
        received += read as u64;
        if let Some(total) = total.filter(|&total| total > 0) {
            let percent = (received.saturating_mul(100) / total).min(100) as i32;
            if percent != reported {
                reported = percent;
                progress(percent);
            }
        }
    }
    if total.is_some_and(|total| received < total) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    file.flush()
}

/// The name the installer is saved under: what follows the last `/`.
pub fn installer_file_name(url: &str) -> &str {
    url.rsplit_once('/')
        .map_or("FileConverter-setup.msi", |(_, name)| name)
}

/// Why a download did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("The installer download is currently in progress.")]
    InProgress,
    #[error("The version file has no installer address.")]
    NoAddress,
}

/// What exiting does about the upgrade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitStep {
    Nothing,
    /// An upgrade was asked for but there is no installer path.
    InvalidPath,
    /// Wait for the download to end, then start this file.
    Launch(PathBuf),
}

/// The state of the upgrade (`UpgradeVersionDescription`).
#[derive(Debug, Clone, Default)]
pub struct Upgrade {
    latest: Option<Version>,
    url: Option<String>,
    /// Markdown; a placeholder while it downloads.
    pub change_log: Option<String>,
    need_to_upgrade: bool,
    in_progress: bool,
    progress: i32,
    installer: Option<PathBuf>,
}

impl Upgrade {
    /// Takes over a downloaded version file. Returns `true` when it announces
    /// a newer version, which replaces the whole state.
    pub fn found(&mut self, file: VersionFile) -> bool {
        if file.latest <= APP_VERSION {
            return false;
        }
        *self = Self {
            latest: Some(file.latest),
            url: file.url,
            ..Self::default()
        };
        true
    }

    pub fn latest(&self) -> Option<Version> {
        self.latest
    }

    /// The "install when I exit" button is shown.
    pub fn not_started(&self) -> bool {
        !self.in_progress && self.progress == 0
    }

    pub fn in_progress(&self) -> bool {
        self.in_progress
    }

    pub fn done(&self) -> bool {
        !self.in_progress && self.progress == 100
    }

    /// Percentage downloaded.
    pub fn progress(&self) -> i32 {
        self.progress
    }

    /// The user asked for the upgrade: returns the address and the file to
    /// download it to.
    ///
    /// # Errors
    ///
    /// See [`StartError`].
    pub fn start(&mut self, temporary: &Path) -> Result<(String, PathBuf), StartError> {
        self.need_to_upgrade = true;
        if self.in_progress {
            return Err(StartError::InProgress);
        }
        let url = self.url.clone().ok_or(StartError::NoAddress)?;
        let path = temporary.join(installer_file_name(&url));
        self.installer = Some(path.clone());
        self.in_progress = true;
        self.progress = 0;
        Ok((url, path))
    }

    pub fn set_progress(&mut self, percent: i32) {
        self.progress = percent;
    }

    pub fn downloaded(&mut self) {
        self.progress = 100;
        self.in_progress = false;
    }

    /// The window keeps showing the download as running, as in the original.
    pub fn failed(&mut self) {
        self.need_to_upgrade = false;
    }

    pub fn cancel(&mut self) {
        self.need_to_upgrade = false;
    }

    /// Closing the last window shows the upgrade window while this holds.
    pub fn pending(&self) -> bool {
        self.need_to_upgrade && !self.done()
    }

    pub fn need_to_upgrade(&self) -> bool {
        self.need_to_upgrade
    }

    /// What to do when the application exits; nothing when Windows is shutting
    /// down.
    pub fn exit_step(&self, session_ending: bool) -> ExitStep {
        if session_ending || !self.need_to_upgrade {
            return ExitStep::Nothing;
        }
        self.installer
            .clone()
            .map_or(ExitStep::InvalidPath, ExitStep::Launch)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use super::*;

    struct Server(Vec<(String, &'static str)>);

    impl Http for Server {
        fn get(&self, url: &str) -> Result<Vec<u8>, HttpError> {
            self.0
                .iter()
                .find(|(known, _)| known == url)
                .map(|(_, body)| body.as_bytes().to_vec())
                .ok_or_else(|| "404".into())
        }

        fn download(
            &self,
            url: &str,
            path: &Path,
            progress: &mut dyn FnMut(i32),
        ) -> Result<(), HttpError> {
            let body = self.get(url)?;
            let total = body.len() as u64;
            save_body(&mut body.as_slice(), Some(total), path, progress)?;
            Ok(())
        }
    }

    fn version(major: i32, minor: i32) -> VersionFile {
        VersionFile {
            latest: Version::new(major, minor, 0),
            url: Some("https://example.invalid/releases/FileConverter-setup-9.msi".into()),
        }
    }

    #[test]
    fn the_check_runs_once_a_day() {
        let now = file_time(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        assert_eq!(file_time(UNIX_EPOCH), 116_444_736_000_000_000);
        assert_eq!(check_is_due(None, now), (true, None));
        let hour = DAY / 24;
        assert!(!check_is_due(Some(&(now - 23 * hour).to_string()), now).0);
        assert!(!check_is_due(Some(&(now - DAY).to_string()), now).0);
        assert!(check_is_due(Some(&(now - 25 * hour).to_string()), now).0);
        assert!(!check_is_due(Some(&(now + DAY).to_string()), now).0);
        assert!(!check_is_due(Some("-1"), now).0);
        let (due, problem) = check_is_due(Some("soon"), now);
        assert!(due && problem.is_some());
    }

    #[test]
    fn version_file_and_change_log_are_downloaded() {
        let server = Server(vec![
            (
                version_url(),
                r#"<Version><Latest Major="4" Minor="1" Patch="0"/><URL>u/x.msi</URL></Version>"#,
            ),
            (change_log_url(), "\u{feff}# Change Log"),
        ]);
        assert_eq!(
            latest_version(&server).expect("parsed").latest,
            Version::new(4, 1, 0)
        );
        assert_eq!(change_log(&server).expect("text"), "# Change Log");
        assert!(latest_version(&Server(Vec::new())).is_err());
    }

    #[test]
    fn only_newer_versions_count() {
        let mut upgrade = Upgrade::default();
        for (major, minor) in [(2, 2), (3, 0)] {
            assert!(!upgrade.found(version(major, minor)));
        }
        upgrade.change_log = Some("old".into());
        assert!(upgrade.found(version(3, 1)));
        assert_eq!(upgrade.latest(), Some(Version::new(3, 1, 0)));
        assert_eq!(upgrade.change_log, None);
    }

    #[test]
    fn a_finished_download_is_installed_on_exit() {
        let mut upgrade = Upgrade::default();
        upgrade.found(version(4, 0));
        assert!(upgrade.not_started() && !upgrade.pending());
        assert_eq!(upgrade.exit_step(false), ExitStep::Nothing);

        let (_, path) = upgrade.start(Path::new("/tmp")).expect("starts");
        assert_eq!(path, Path::new("/tmp/FileConverter-setup-9.msi"));
        assert!(upgrade.pending() && upgrade.in_progress());
        assert_eq!(
            upgrade.start(Path::new("/tmp")),
            Err(StartError::InProgress)
        );
        upgrade.set_progress(40);
        assert!(!upgrade.not_started() && !upgrade.done());
        upgrade.downloaded();
        assert!(upgrade.done() && !upgrade.pending());
        assert_eq!(upgrade.exit_step(false), ExitStep::Launch(path));
        assert_eq!(upgrade.exit_step(true), ExitStep::Nothing);
    }

    #[test]
    fn cancelling_or_failing_installs_nothing() {
        let mut upgrade = Upgrade::default();
        upgrade.found(version(4, 0));
        upgrade.start(Path::new("/tmp")).expect("starts");
        upgrade.failed();
        assert!(upgrade.in_progress() && !upgrade.pending());
        assert_eq!(upgrade.exit_step(false), ExitStep::Nothing);
    }

    #[test]
    fn downloads_report_their_progress_and_must_be_complete() {
        let folder = std::env::temp_dir().join(format!("fc-upgrade-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("temporary folder");
        let path = folder.join("setup.msi");
        let body = vec![7_u8; 200_000];
        let mut seen = Vec::new();
        save_body(
            &mut body.as_slice(),
            Some(body.len() as u64),
            &path,
            &mut |percent| seen.push(percent),
        )
        .expect("saved");
        assert_eq!(seen.last(), Some(&100));
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(fs::read(&path).expect("file"), body);
        assert!(save_body(&mut &body[..10], Some(20), &path, &mut |_| {}).is_err());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn installer_names_come_from_the_address() {
        assert_eq!(installer_file_name("https://a/b/c.msi"), "c.msi");
        assert_eq!(installer_file_name("c.msi"), "FileConverter-setup.msi");
    }
}
