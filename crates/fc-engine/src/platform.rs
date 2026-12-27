//! Operating-system services the conversion engines depend on.
//!
//! `fc-windows` implements this for the product; tests provide fakes.

use std::sync::atomic::AtomicBool;

use fc_core::OfficeApp;
use fc_core::template::TemplateContext;

/// Why an audio-CD track could not be read. Each variant maps to one of the
/// original's user-visible messages.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CdError {
    #[error("not a CD drive")]
    NotACdDrive,
    #[error("the drive is already open")]
    AlreadyOpen,
    #[error("cannot open the CD drive")]
    CannotOpen,
    #[error("the CD drive is not ready")]
    NotReady,
    #[error("the track could not be read: {0}")]
    Extraction(String),
    #[error("the CD has been ejected")]
    Ejected,
    #[error("canceled")]
    Canceled,
}

/// Services provided by the host operating system.
pub trait Platform: Send + Sync {
    /// Whether the drive rooted at `drive_root` (`E:\`) is an optical drive.
    fn is_cd_drive(&self, drive_root: &str) -> bool;

    /// Whether the Office application is installed.
    fn office_available(&self, app: OfficeApp) -> bool;

    /// Number of output pages the document will produce when exported to
    /// images: Word pages, the page count of the last Excel worksheet, or
    /// PowerPoint slides.
    fn office_page_count(&self, app: OfficeApp, input: &str) -> Result<usize, String>;

    /// Exports the document to PDF with the options the original uses.
    fn office_export_pdf(
        &self,
        app: OfficeApp,
        input: &str,
        output_pdf: &str,
    ) -> Result<(), String>;

    /// Rips one audio track to a 44.1 kHz 16-bit stereo WAV file.
    fn read_cd_track(
        &self,
        drive_root: &str,
        track: u32,
        output_wav: &str,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<(), CdError>;

    /// Copies creation, last-access and last-write times from `from` to `to`.
    fn copy_file_times(&self, from: &str, to: &str) -> std::io::Result<()>;

    /// Known folders, the current local time and the date formats of
    /// `culture` (the selected application language).
    fn template_context(&self, culture: &str) -> TemplateContext;
}
