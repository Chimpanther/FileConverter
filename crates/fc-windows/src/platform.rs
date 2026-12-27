//! [`Platform`] on Windows.

use std::sync::atomic::AtomicBool;

use fc_core::OfficeApp;
use fc_core::template::TemplateContext;
use fc_engine::platform::{CdError, Platform};

use crate::com::{ComApartment, Dispatch};
use crate::{cd, cd_device, clock, files, folders, locale, office, registry};

/// The operating system services of a real Windows machine.
///
/// Every method is self contained: COM is initialised and released on the
/// calling thread, and no handle outlives the call, so the value can be shared
/// freely between job threads.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn is_cd_drive(&self, drive_root: &str) -> bool {
        cd_device::drive_letter(drive_root).is_some()
    }

    fn office_available(&self, app: OfficeApp) -> bool {
        registry::office_available(app)
    }

    /// Returns `Ok(1)` when the application cannot be started, as the original
    /// does; the job then fails in its own availability check or at export.
    fn office_page_count(&self, app: OfficeApp, input: &str) -> Result<usize, String> {
        // Declared first so that it is dropped after every COM object.
        let _apartment = ComApartment::multithreaded();
        office::page_count(app, input, |prog_id| Dispatch::create(prog_id).ok())
    }

    /// The error is the text the original shows for a failed job. It is empty
    /// when the application could not be started or returned no document,
    /// where the original shows its localised `ErrorUnableToUseMicrosoftOffice`.
    fn office_export_pdf(
        &self,
        app: OfficeApp,
        input: &str,
        output_pdf: &str,
    ) -> Result<(), String> {
        let _apartment = ComApartment::multithreaded();
        office::export_pdf(app, input, output_pdf, |prog_id| {
            Dispatch::create(prog_id).ok()
        })
    }

    fn read_cd_track(
        &self,
        drive_root: &str,
        track: u32,
        output_wav: &str,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<(), CdError> {
        let letter = cd_device::drive_letter(drive_root).ok_or(CdError::NotACdDrive)?;
        let mut drive = cd_device::DriveHandle::open(letter);
        cd::rip(&mut drive, track, output_wav.as_ref(), progress, cancel)
    }

    fn copy_file_times(&self, from: &str, to: &str) -> std::io::Result<()> {
        files::copy_file_times(from.as_ref(), to.as_ref())
    }

    fn template_context(&self, culture: &str) -> TemplateContext {
        TemplateContext {
            folders: folders::known_folders(),
            now: clock::local_now(),
            locale: locale::date_locale(culture),
        }
    }
}
