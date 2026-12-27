//! What jobs need from the application they run in.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use fc_core::HardwareAcceleration;

use crate::platform::Platform;

/// Receives the diagnostics the original writes to its log.
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// The environment shared by all jobs of one run.
#[derive(Clone)]
pub struct Engine {
    pub platform: Arc<dyn Platform>,
    /// Holds `ffmpeg.exe`, `magick\bin\magick.exe` and Ghostscript.
    pub application_dir: PathBuf,
    /// Where intermediate files go (`Path.GetTempPath()`).
    pub temp_dir: String,
    /// Name of the selected application language, for `(d:…)` tokens.
    pub culture: String,
    /// The localised `ConversionArchives` folder name.
    pub archive_folder_name: String,
    pub hardware: HardwareAcceleration,
    pub log: LogSink,
}

impl fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Engine")
            .field("application_dir", &self.application_dir)
            .field("temp_dir", &self.temp_dir)
            .field("culture", &self.culture)
            .field("archive_folder_name", &self.archive_folder_name)
            .field("hardware", &self.hardware)
            .finish_non_exhaustive()
    }
}

impl Engine {
    /// An English, software-encoding engine using the system temporary folder
    /// and discarding diagnostics. Change the fields to differ.
    pub fn new(platform: Arc<dyn Platform>, application_dir: impl Into<PathBuf>) -> Self {
        Self {
            platform,
            application_dir: application_dir.into(),
            temp_dir: std::env::temp_dir().to_string_lossy().into_owned(),
            culture: "en".to_owned(),
            archive_folder_name: "Conversion Archives".to_owned(),
            hardware: HardwareAcceleration::Off,
            log: Arc::new(|_| {}),
        }
    }

    /// A path in the temporary folder that does not exist yet.
    pub(crate) fn temp_file(&self, name: &str) -> String {
        crate::files::unique_path(&fc_core::winpath::join(&self.temp_dir, name), &[])
    }

    pub(crate) fn ffmpeg_path(&self) -> PathBuf {
        self.application_dir.join("ffmpeg.exe")
    }

    pub(crate) fn magick_path(&self) -> PathBuf {
        self.application_dir
            .join("magick")
            .join("bin")
            .join("magick.exe")
    }

    pub(crate) fn log(&self, message: &str) {
        (self.log)(message);
    }
}
