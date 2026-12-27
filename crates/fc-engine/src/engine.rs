//! What jobs need from the application they run in.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fc_core::HardwareAcceleration;

use crate::platform::Platform;

/// Receives the diagnostics the original writes to its log.
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// How often each path was named as the output of a prepared image job.
type ImageOutputs = Arc<Mutex<HashMap<String, usize>>>;

/// File names differ only in case on the same file.
fn output_key(path: &str) -> String {
    path.to_lowercase()
}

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
    image_outputs: ImageOutputs,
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
            image_outputs: Arc::default(),
        }
    }

    /// Notes that an image job is going to write `path`.
    pub(crate) fn declare_image_output(&self, path: &str) {
        *self.image_outputs().entry(output_key(path)).or_default() += 1;
    }

    /// Whether more than one job is going to write `path`.
    pub(crate) fn is_shared_image_output(&self, path: &str) -> bool {
        self.image_outputs()
            .get(&output_key(path))
            .is_some_and(|&count| count > 1)
    }

    fn image_outputs(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        // A panic inside a job is caught and reported; the data stays usable.
        self.image_outputs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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

#[cfg(test)]
mod tests {
    use super::*;

    struct NoPlatform;

    impl Platform for NoPlatform {
        fn is_cd_drive(&self, _drive_root: &str) -> bool {
            false
        }
        fn office_available(&self, _app: fc_core::OfficeApp) -> bool {
            false
        }
        fn office_page_count(
            &self,
            _app: fc_core::OfficeApp,
            _input: &str,
        ) -> Result<usize, String> {
            Err(String::new())
        }
        fn office_export_pdf(
            &self,
            _app: fc_core::OfficeApp,
            _input: &str,
            _pdf: &str,
        ) -> Result<(), String> {
            Err(String::new())
        }
        fn read_cd_track(
            &self,
            _drive_root: &str,
            _track: u32,
            _output_wav: &str,
            _progress: &mut dyn FnMut(f32),
            _cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<(), crate::platform::CdError> {
            Err(crate::platform::CdError::NotACdDrive)
        }
        fn copy_file_times(&self, _from: &str, _to: &str) -> std::io::Result<()> {
            Ok(())
        }
        fn template_context(&self, _culture: &str) -> fc_core::template::TemplateContext {
            unimplemented!("no job is prepared here")
        }
    }

    #[test]
    fn an_output_is_shared_once_two_jobs_name_it() {
        let engine = Engine::new(Arc::new(NoPlatform), "backends");
        // Clones are the same run of jobs.
        let other = engine.clone();
        engine.declare_image_output("C:\\a.png");
        engine.declare_image_output("C:\\b.png");
        assert!(!engine.is_shared_image_output("C:\\a.png"));
        other.declare_image_output("C:\\A.PNG");
        assert!(engine.is_shared_image_output("C:\\a.png"));
        assert!(!engine.is_shared_image_output("C:\\b.png"));
    }
}
