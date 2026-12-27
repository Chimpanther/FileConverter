//! One conversion job (`ConversionJob*.cs`).
//!
//! [`Job::prepare`] generates the output paths and everything the conversion
//! needs; [`Job::run`] converts and applies the post-conversion steps. A job
//! never returns an error: what went wrong is in its status.

mod pipeline;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use fc_core::route::job_kind;
use fc_core::{
    ConversionPreset, InputCategory, JobKind, OfficeApp, OutputType, PostConversionAction,
    template, winpath,
};

use crate::engine::Engine;
use crate::failure::{JobFailure, JobNotice};
use crate::files;
use crate::magick::Magick;
use crate::status::{JobHandle, JobState, Mirror, Shared};

use pipeline::Pipeline;

/// An exception the original does not catch where it is raised. At the top it
/// becomes a failed job; inside a job's initialisation it fails that job.
type Crash = String;

fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|&text| text.to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unexpected internal error".to_owned())
}

/// The conversion of one input file with one preset.
#[derive(Debug)]
pub struct Job {
    engine: Arc<Engine>,
    preset: Arc<ConversionPreset>,
    /// `None` for an input without extension, which cannot be converted.
    kind: Option<JobKind>,
    initial_input: String,
    /// Differs from `initial_input` once the input was renamed to `_TEMP`.
    input: String,
    outputs: Vec<Option<String>>,
    current_output: usize,
    pipeline: Pipeline,
    /// A sub-job already applied the post-conversion action to `input`.
    input_consumed: bool,
    shared: Arc<Shared>,
}

impl Job {
    /// A job for `input`, routed like `ConversionJobFactory`. Problems show up
    /// when the job is prepared.
    pub fn new(
        engine: Arc<Engine>,
        preset: Arc<ConversionPreset>,
        input: impl Into<String>,
    ) -> Self {
        let input = input.into();
        let kind = job_kind(&input, preset.output_type()).ok();
        let shared = Shared::new(&input, is_cancelable(kind));
        Self::build(engine, preset, kind, input, shared)
    }

    fn build(
        engine: Arc<Engine>,
        preset: Arc<ConversionPreset>,
        kind: Option<JobKind>,
        input: String,
        shared: Arc<Shared>,
    ) -> Self {
        Self {
            engine,
            preset,
            kind,
            input: input.clone(),
            initial_input: input,
            outputs: Vec::new(),
            current_output: 0,
            pipeline: Pipeline::Uninitialized,
            input_consumed: false,
            shared,
        }
    }

    /// A job run as a step of this one.
    fn sub_job(
        &self,
        preset: Arc<ConversionPreset>,
        kind: JobKind,
        input: &str,
        mirror: Mirror,
    ) -> Self {
        let shared = self
            .shared
            .sub_job(input, is_cancelable(Some(kind)), mirror);
        Self::build(
            Arc::clone(&self.engine),
            preset,
            Some(kind),
            input.to_owned(),
            shared,
        )
    }

    /// For watching and cancelling the job from other threads. Register
    /// listeners before preparing, or early notices are lost.
    pub fn handle(&self) -> JobHandle {
        JobHandle::new(Arc::clone(&self.shared))
    }

    pub fn kind(&self) -> Option<JobKind> {
        self.kind
    }

    pub fn preset(&self) -> &ConversionPreset {
        &self.preset
    }

    /// The input as given, before any renaming.
    pub fn initial_input(&self) -> &str {
        &self.initial_input
    }

    /// Name of the original's job class, used to name threads in diagnostics.
    pub fn class_name(&self) -> &'static str {
        match self.kind {
            Some(JobKind::CdTrack) => "ConversionJob_ExtractCDA",
            Some(JobKind::Office(OfficeApp::Word)) => "ConversionJob_Word",
            Some(JobKind::Office(OfficeApp::Excel)) => "ConversionJob_Excel",
            Some(JobKind::Office(OfficeApp::PowerPoint)) => "ConversionJob_PowerPoint",
            Some(JobKind::Icon) => "ConversionJob_Ico",
            Some(JobKind::Gif) => "ConversionJob_Gif",
            Some(JobKind::ImageMagick) => "ConversionJob_ImageMagick",
            Some(JobKind::Ffmpeg) => "ConversionJob_FFMPEG",
            None => "ConversionJob",
        }
    }

    /// The path of the output being written, or `""`.
    fn output_path(&self) -> &str {
        let last = self.outputs.len().saturating_sub(1);
        self.outputs
            .get(self.current_output.min(last))
            .and_then(Option::as_deref)
            .unwrap_or("")
    }

    fn publish_output(&self) {
        self.shared.set_output_path(self.output_path());
    }

    fn set_current_output(&mut self, index: usize) {
        self.current_output = index;
        self.publish_output();
    }

    /// Generates the output paths, renames the input if it is in the way,
    /// creates folders and plans the conversion. Does nothing if already done.
    pub fn prepare(&mut self) {
        if self.shared.state() != JobState::Unknown {
            return;
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            if self.kind.is_none() {
                return Err("the input file has no extension".to_owned());
            }
            self.prepare_with(Vec::new())
        }));
        let crash = match result {
            Ok(Ok(())) => return,
            Ok(Err(crash)) => crash,
            Err(payload) => panic_message(payload.as_ref()),
        };
        self.engine.log(&format!(
            "Fail to prepare the conversion of {}: {crash}",
            self.initial_input
        ));
        self.shared.fail(JobFailure::InitializationFailed);
        self.publish_output();
    }

    /// `PrepareConversion`: `given` are output paths decided by the owner.
    fn prepare_with(&mut self, given: Vec<Option<String>>) -> Result<(), Crash> {
        self.input.clone_from(&self.initial_input);
        self.shared.set_input_path(&self.input);

        let extension = winpath::extension_without_dot(&self.initial_input);
        if extension.is_empty() {
            return Err("the input file has no extension".to_owned());
        }
        // Case-sensitive: an upper-case extension is compatible with anything.
        if !InputCategory::of(extension).accepts(self.preset.output_type()) {
            self.shared.fail(JobFailure::IncompatibleInput);
            return Ok(());
        }

        self.outputs = given;
        if self.outputs.is_empty() {
            self.outputs = vec![None; self.output_count()?];
        }

        let count = self.outputs.len();
        for index in 0..count {
            if self.outputs[index].as_ref().is_some_and(|p| !p.is_empty()) {
                continue;
            }
            let context = self.engine.platform.template_context(&self.engine.culture);
            let path = template::output_path(
                &self.initial_input,
                self.preset.output_type(),
                self.preset.output_file_name_template.as_deref(),
                index + 1,
                count,
                &context,
            )
            .map_err(|error| error.to_string())?;

            if !winpath::is_valid(&path) {
                self.engine.log(&format!(
                    "Invalid output path generated: {path} from input: {}.",
                    self.input
                ));
                self.fail_preparation(JobFailure::InvalidOutputPath);
                return Ok(());
            }

            if path == self.input && self.preset.post_action != PostConversionAction::None {
                self.rename_input()?;
            }

            if let Err(error) = files::create_folders(&path) {
                self.engine.log(&format!(
                    "Can't create directories for path {path}: {error}"
                ));
                self.fail_preparation(JobFailure::CannotCreateOutputFolders);
                return Ok(());
            }

            let reserved: Vec<String> = self.outputs.iter().flatten().cloned().collect();
            self.outputs[index] = Some(files::unique_path(&path, &reserved));
        }

        self.set_current_output(0);
        if self.kind == Some(JobKind::ImageMagick) {
            for output in self.outputs.iter().flatten() {
                self.engine.declare_image_output(output);
            }
        }

        if self.is_on_cd_drive() {
            self.shared.set_holds_cd_drive(true);
        }

        if let Err(crash) = self.initialize() {
            self.engine.log(&crash);
            self.shared.fail(JobFailure::InitializationFailed);
            return Ok(());
        }

        self.shared.mark_ready();
        self.engine.log(&format!(
            "Job initialized: Preset: '{}' Input: {} Output: {}",
            self.preset.full_name(),
            self.input,
            self.output_path()
        ));
        Ok(())
    }

    fn fail_preparation(&self, failure: JobFailure) {
        self.shared.fail(failure);
        self.publish_output();
    }

    /// Moves the input out of the way of an output with the same name. It is
    /// never renamed back (K4).
    fn rename_input(&mut self) -> Result<(), Crash> {
        let renamed = files::unique_path(
            &format!(
                "{}_TEMP{}",
                winpath::without_extension(&self.input),
                winpath::extension(&self.input)
            ),
            &[],
        );
        self.input = renamed;
        self.shared.set_input_path(&self.input);
        files::move_file(&self.initial_input, &self.input).map_err(|error| {
            format!(
                "can't rename {} to {}: {error}",
                self.initial_input, self.input
            )
        })
    }

    fn is_on_cd_drive(&self) -> bool {
        // Drive letters compare with the upper-case list the original obtains.
        winpath::drive_root(&self.input).is_some_and(|root| {
            root.starts_with(|c: char| c.is_ascii_uppercase())
                && self.engine.platform.is_cd_drive(root)
        })
    }

    fn output_count(&self) -> Result<usize, Crash> {
        Ok(match self.kind {
            Some(JobKind::ImageMagick) if pipeline::is_pdf(&self.input) => {
                Magick::new(&self.engine, &self.shared)
                    .page_count(&self.input)
                    .map_err(|failure| failure.to_string())?
            }
            Some(JobKind::Office(app)) if self.preset.output_type() != OutputType::Pdf => self
                .engine
                .platform
                .office_page_count(app, &self.input)
                .map_err(|error| format!("can't read {}: {error}", self.input))?,
            _ => 1,
        })
    }

    /// Converts a prepared job, then copies timestamps and applies the input
    /// action, or deletes the outputs if it failed. Blocks until done.
    pub fn run(&mut self) {
        if let Err(failure) = self.start() {
            self.engine.log(&format!(
                "Fail to execute conversion job: {failure} ({})",
                self.input
            ));
        }
    }

    /// `StartConversion`. The error means the job was not ready.
    fn start(&mut self) -> Result<(), JobFailure> {
        if !self.shared.begin() {
            return Err(JobFailure::InvalidState);
        }
        self.engine.log(&format!(
            "Convert file {} to {}.",
            self.input,
            self.output_path()
        ));

        match catch_unwind(AssertUnwindSafe(|| self.convert())) {
            Ok(Ok(())) => {}
            Ok(Err(failure)) => self.shared.fail(failure),
            Err(payload) => self
                .shared
                .fail(JobFailure::Exception(panic_message(payload.as_ref()))),
        }

        self.shared.set_holds_cd_drive(false);

        if self.shared.commit() {
            self.complete();
        } else {
            self.discard_outputs();
        }

        let exists = |output: &Option<String>| output.as_deref().is_some_and(files::is_file);
        match self.shared.state() {
            JobState::Done if !self.outputs.iter().all(exists) => {
                self.shared.notice(JobNotice::OutputFilesMissing);
            }
            JobState::Failed if self.outputs.iter().any(exists) => {
                self.engine
                    .log("The conversion job failed but there is an output file that does exists.");
            }
            _ => {}
        }
        Ok(())
    }

    /// `OnConversionSucceed`.
    fn complete(&mut self) {
        for output in self.outputs.iter().flatten() {
            if let Err(error) = self.engine.platform.copy_file_times(&self.input, output) {
                self.engine.log(&format!(
                    "Can't change timestamp from file '{output}': {error}"
                ));
            }
        }

        // Audio CD tracks cannot be moved or deleted.
        let action = if self.kind == Some(JobKind::CdTrack) {
            PostConversionAction::None
        } else {
            self.preset.post_action
        };
        // The original hangs when this throws; the job fails instead (V5).
        if let Err(error) = self.apply_post_action(action) {
            self.engine
                .log(&format!("Failure during conversion: {error}"));
            self.shared.fail(JobFailure::Exception(error.to_string()));
            return;
        }

        self.shared.finish();
        self.engine.log("Conversion Done!");
    }

    fn apply_post_action(&self, action: PostConversionAction) -> std::io::Result<()> {
        match action {
            PostConversionAction::None => Ok(()),
            PostConversionAction::MoveInArchiveFolder => {
                // A GIF made straight from the input already archived it. The
                // original then waits forever; archiving once is enough (V4).
                if self.input_consumed && !files::is_file(&self.input) {
                    return Ok(());
                }
                let base = winpath::directory_name(&self.initial_input).unwrap_or_default();
                let archive = format!("{base}\\{}", self.engine.archive_folder_name);
                if !std::path::Path::new(&archive).is_dir() {
                    std::fs::create_dir_all(&archive)?;
                }
                let target = files::unique_path(
                    &format!("{archive}\\{}", winpath::file_name(&self.initial_input)),
                    &[],
                );
                files::move_file(&self.input, &target)?;
                self.engine
                    .log(&format!("Input file moved in archive folder: '{target}'"));
                Ok(())
            }
            PostConversionAction::Delete => {
                files::delete_file(&self.input)?;
                self.engine
                    .log(&format!("Input file deleted: '{}'", self.initial_input));
                Ok(())
            }
        }
    }

    /// `OnConversionFailed`.
    fn discard_outputs(&self) {
        self.engine.log("Conversion Failed.");
        for output in self.outputs.iter().flatten() {
            if files::is_file(output)
                && let Err(error) = files::delete_file(output)
            {
                self.engine.log(&format!(
                    "Can't delete file '{output}' after conversion job failure: {error}"
                ));
            }
        }
    }
}

/// Office conversions cannot be cancelled.
fn is_cancelable(kind: Option<JobKind>) -> bool {
    !matches!(kind, Some(JobKind::Office(_)))
}
