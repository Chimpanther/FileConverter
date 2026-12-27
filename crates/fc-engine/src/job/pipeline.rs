//! What each kind of job does in `Initialize` and `Convert`.

use std::process::Command;
use std::sync::Arc;

use fc_core::dotnet::to_lower_invariant;
use fc_core::ffmpeg::{self, Pass, PlanInput, palette_file_name};
use fc_core::preset::keys;
use fc_core::progress::{LineEvent, ProgressParser};
use fc_core::route::job_kind;
use fc_core::{
    ConversionPreset, InputCategory, JobKind, OfficeApp, OutputType, PostConversionAction, winpath,
};

use super::{Crash, Job};
use crate::failure::{JobFailure, JobNotice, JobStage};
use crate::files;
use crate::magick::{self, Magick, PDF_DPI};
use crate::platform::CdError;
use crate::process::{self, Diagnostics};
use crate::status::{JobState, Mirror};

/// State prepared by `Initialize` for `Convert`.
#[derive(Debug)]
pub(super) enum Pipeline {
    Uninitialized,
    Ffmpeg(Vec<Pass>),
    ImageMagick,
    Gif {
        /// Converts inputs FFmpeg should not read into a PNG first.
        png: Option<Box<Job>>,
        gif: Box<Job>,
        intermediate: Option<String>,
    },
    Icon {
        png: Box<Job>,
        icon: Box<Job>,
        intermediate: String,
    },
    Office {
        app: OfficeApp,
        intermediate: String,
        /// `None` when PDF is the requested format.
        images: Option<Box<Job>>,
    },
    Cd {
        drive_root: String,
        track: u32,
        intermediate: String,
        compression: Box<Job>,
    },
}

pub(super) fn is_pdf(path: &str) -> bool {
    to_lower_invariant(winpath::extension(path)) == ".pdf"
}

/// Fails unless the sub-job succeeded, with its failure.
fn done(sub_job: &Job) -> Result<(), JobFailure> {
    if sub_job.shared.state() == JobState::Done {
        Ok(())
    } else {
        Err(sub_job.shared.failure().unwrap_or(JobFailure::InvalidState))
    }
}

/// Runs a step whose failure to start or to succeed fails the owner.
fn run_step(sub_job: &mut Job) -> Result<(), JobFailure> {
    sub_job.start()?;
    done(sub_job)
}

/// The preset of the PNG step of GIF and icon conversions.
fn png_preset(source: &ConversionPreset) -> ConversionPreset {
    let inputs: Vec<&str> = source.input_types.iter().map(String::as_str).collect();
    ConversionPreset::new("To compatible image", OutputType::Png, &inputs)
}

impl Job {
    /// A sub-job routed by the factory rules.
    fn routed_sub_job(
        &self,
        preset: Arc<ConversionPreset>,
        input: &str,
        mirror: Mirror,
    ) -> Result<Job, Crash> {
        let kind = job_kind(input, preset.output_type()).map_err(|error| error.to_string())?;
        Ok(self.sub_job(preset, kind, input, mirror))
    }

    pub(super) fn initialize(&mut self) -> Result<(), Crash> {
        match self.kind {
            Some(JobKind::Ffmpeg) => self.initialize_ffmpeg(),
            Some(JobKind::ImageMagick) => {
                self.pipeline = Pipeline::ImageMagick;
                Ok(())
            }
            Some(JobKind::Gif) => self.initialize_gif(),
            Some(JobKind::Icon) => self.initialize_icon(),
            Some(JobKind::Office(app)) => self.initialize_office(app),
            Some(JobKind::CdTrack) => self.initialize_cd(),
            None => Err("the input file has no extension".to_owned()),
        }
    }

    fn initialize_ffmpeg(&mut self) -> Result<(), Crash> {
        let executable = self.engine.ffmpeg_path();
        if !executable.is_file() {
            self.engine.log(&format!(
                "Can't find ffmpeg executable ({}). Try to reinstall the application.",
                executable.display()
            ));
            self.shared.fail(JobFailure::FfmpegNotFound);
            return Ok(());
        }

        let palette = if self.preset.output_type() == OutputType::Gif {
            self.engine.temp_file(&palette_file_name(&self.input))
        } else {
            String::new()
        };
        let plan = ffmpeg::plan(
            &self.preset,
            PlanInput {
                input: &self.input,
                output: self.output_path(),
                hardware: self.engine.hardware,
                palette_path: &palette,
            },
        )
        .map_err(|error| error.to_string())?;

        if let Some(angle) = plan.unsupported_rotation {
            self.engine
                .log(&format!("Error: Unsupported rotation: {angle}°"));
            self.shared.notice(JobNotice::UnsupportedRotation(angle));
        }
        self.pipeline = Pipeline::Ffmpeg(plan.passes);
        Ok(())
    }

    fn initialize_gif(&mut self) -> Result<(), Crash> {
        let extension = to_lower_invariant(winpath::extension_without_dot(&self.input));
        let needs_png = InputCategory::of(&extension) == InputCategory::Image && extension != "png";

        let (png, intermediate, source) = if needs_png {
            let intermediate = self
                .engine
                .temp_file(&format!("{}.png", winpath::file_name(self.output_path())));
            let preset = Arc::new(png_preset(&self.preset));
            let mut png = self.routed_sub_job(preset, &self.input, Mirror::Progress)?;
            png.prepare_with(vec![Some(intermediate.clone())])?;
            (
                Some(Box::new(png)),
                Some(intermediate.clone()),
                intermediate,
            )
        } else {
            (None, None, self.input.clone())
        };

        let mut gif = self.sub_job(
            Arc::clone(&self.preset),
            JobKind::Ffmpeg,
            &source,
            Mirror::ProgressAndStage,
        );
        gif.prepare_with(vec![Some(self.output_path().to_owned())])?;

        self.pipeline = Pipeline::Gif {
            png,
            gif: Box::new(gif),
            intermediate,
        };
        Ok(())
    }

    fn initialize_icon(&mut self) -> Result<(), Crash> {
        let intermediate = self
            .engine
            .temp_file(&format!("{}.png", winpath::file_name(self.output_path())));

        let mut preset = png_preset(&self.preset);
        preset
            .settings
            .set(keys::IMAGE_CLAMP_SIZE_POWER_OF_2, "True");
        preset.settings.set(keys::IMAGE_MAXIMUM_SIZE, "256");
        let mut png = self.routed_sub_job(Arc::new(preset), &self.input, Mirror::Nothing)?;
        png.prepare_with(vec![Some(intermediate.clone())])?;

        let mut icon = self.sub_job(
            Arc::clone(&self.preset),
            JobKind::Ffmpeg,
            &intermediate,
            Mirror::Nothing,
        );
        icon.prepare_with(vec![Some(self.output_path().to_owned())])?;

        self.pipeline = Pipeline::Icon {
            png: Box::new(png),
            icon: Box::new(icon),
            intermediate,
        };
        Ok(())
    }

    fn initialize_office(&mut self, app: OfficeApp) -> Result<(), Crash> {
        if !self.engine.platform.office_available(app) {
            self.shared.fail(JobFailure::OfficeNotAvailable(app));
            return Ok(());
        }

        let (intermediate, images) = if self.preset.output_type() == OutputType::Pdf {
            (self.output_path().to_owned(), None)
        } else {
            let intermediate = self
                .engine
                .temp_file(&format!("{}.pdf", winpath::file_stem(&self.input)));
            // The copy keeps format, template and settings, not the input
            // action.
            let mut preset = self.preset.duplicate("Pdf to image");
            preset.input_types.push("pdf".to_owned());
            let mut images =
                self.routed_sub_job(Arc::new(preset), &intermediate, Mirror::ProgressAndStage)?;
            images.prepare_with(self.outputs.clone())?;
            (intermediate, Some(Box::new(images)))
        };

        self.pipeline = Pipeline::Office {
            app,
            intermediate,
            images,
        };
        Ok(())
    }

    fn initialize_cd(&mut self) -> Result<(), Crash> {
        let Some(drive_root) = winpath::drive_root(&self.input).map(str::to_owned) else {
            self.shared.fail(JobFailure::NoDriveLetter);
            return Ok(());
        };
        if !self.is_on_cd_drive() {
            self.engine
                .log(&format!("Invalid drive letter {drive_root}."));
            self.shared.fail(JobFailure::NoDriveLetter);
            return Ok(());
        }
        let Some(track) = winpath::cda_track_number(&self.input) else {
            self.engine.log(&format!("Input path: '{}'.", self.input));
            self.shared.fail(JobFailure::NoTrackNumber);
            return Ok(());
        };

        let intermediate = self
            .engine
            .temp_file(&format!("{}.wav", winpath::file_name(self.output_path())));
        let mut compression =
            self.routed_sub_job(Arc::clone(&self.preset), &intermediate, Mirror::Progress)?;
        compression.prepare_with(vec![Some(self.output_path().to_owned())])?;

        self.pipeline = Pipeline::Cd {
            drive_root,
            track,
            intermediate,
            compression: Box::new(compression),
        };
        Ok(())
    }

    /// `Convert`. An error is what the original would record as the job's
    /// failure.
    pub(super) fn convert(&mut self) -> Result<(), JobFailure> {
        match std::mem::replace(&mut self.pipeline, Pipeline::Uninitialized) {
            Pipeline::Uninitialized => Err(JobFailure::InvalidState),
            Pipeline::Ffmpeg(passes) => self.convert_ffmpeg(&passes),
            Pipeline::ImageMagick => self.convert_image(),
            Pipeline::Gif {
                png,
                gif,
                intermediate,
            } => self.convert_gif(png, gif, intermediate),
            Pipeline::Icon {
                mut png,
                mut icon,
                intermediate,
            } => {
                run_step(&mut png)?;
                run_step(&mut icon)?;
                self.delete_intermediate(&intermediate)
            }
            Pipeline::Office {
                app,
                intermediate,
                images,
            } => self.convert_office(app, &intermediate, images),
            Pipeline::Cd {
                drive_root,
                track,
                intermediate,
                compression,
            } => self.convert_cd(&drive_root, track, &intermediate, compression),
        }
    }

    fn delete_intermediate(&self, path: &str) -> Result<(), JobFailure> {
        self.engine
            .log(&format!("Delete intermediate file {path}."));
        files::delete_file(path).map_err(|error| JobFailure::Exception(error.to_string()))
    }

    fn convert_ffmpeg(&mut self, passes: &[Pass]) -> Result<(), JobFailure> {
        let executable = self.engine.ffmpeg_path();
        let output = self.output_path().to_owned();
        let mut parser = ProgressParser::default();

        for pass in passes {
            // The original starts later passes and kills them at once
            // (DECISIONS V22).
            if self.shared.is_cancel_requested() {
                break;
            }
            self.shared.set_stage(JobStage::Pass(pass.name));
            self.engine.log(&format!(
                "Execute command: {} {}.",
                executable.display(),
                pass.arguments
            ));

            let mut command = Command::new(&executable);
            process::command_line(&mut command, &pass.arguments);
            let (shared, engine, input) = (&self.shared, &self.engine, &self.input);
            // The exit code is deliberately ignored (K3): only the diagnostics
            // decide whether the pass failed.
            process::run(&mut command, shared, false, Diagnostics::Pipe, |line| {
                match parser.line(line, input, &output) {
                    LineEvent::Progress(progress) => shared.set_progress(progress),
                    LineEvent::Error => shared.fail(JobFailure::Ffmpeg(line.to_owned())),
                    LineEvent::Nothing => {}
                }
                engine.log(&format!("ffmpeg output: {line}"));
            })
            .map_err(|error| {
                engine.log(&format!("Fail to run ffmpeg: {error}"));
                JobFailure::FfmpegLaunchFailed
            })?;
        }

        for path in passes.iter().filter_map(|p| p.delete_afterwards.as_deref()) {
            self.delete_intermediate(path)?;
        }
        Ok(())
    }

    fn convert_image(&mut self) -> Result<(), JobFailure> {
        self.set_current_output(0);
        if is_pdf(&self.input) {
            self.convert_pdf()
        } else {
            magick::require_input(&self.input)?;
            let read = [magick::read_spec(&self.input)];
            self.write_image(&read, false, 0, 1)
        }
    }

    fn convert_pdf(&mut self) -> Result<(), JobFailure> {
        // A preset without the setting reads 0 here, which gives the density 0
        // that makes PDF to PDF fail (K7).
        let scale = self
            .preset
            .settings
            .float(keys::IMAGE_SCALE)
            .map_err(|error| JobFailure::Exception(error.to_string()))?;
        let mut dpi = PDF_DPI;
        if (scale - 1.0).abs() >= 0.005 {
            dpi *= scale;
        }
        self.engine.log(&format!("Density: {dpi}dpi."));

        self.shared.set_stage(JobStage::ReadDocument);
        let pages = Magick::new(&self.engine, &self.shared).page_count(&self.input)?;
        self.shared.set_stage(JobStage::Conversion);

        for page in 0..pages {
            if self.shared.is_cancel_requested() {
                return Err(JobFailure::Canceled);
            }
            self.set_current_output(page);
            self.engine
                .log(&format!("Write page {}/{pages}.", page + 1));
            magick::require_input(&self.input)?;
            let read = [
                "-density".to_owned(),
                f64::from(dpi).to_string(),
                magick::page_spec(&self.input, page),
            ];
            self.write_image(&read, true, page, pages)?;
        }
        self.set_current_output(pages);
        Ok(())
    }

    /// `ConvertImage`: applies the preset to one image and writes the current
    /// output.
    fn write_image(
        &self,
        read: &[String],
        ignore_scale: bool,
        page: usize,
        pages: usize,
    ) -> Result<(), JobFailure> {
        let operations = match magick::operations(&self.preset, ignore_scale) {
            // The original records this and carries on with the next page.
            Err(failure @ JobFailure::UnsupportedOutputFormat(_)) => {
                self.shared.fail(failure);
                return Ok(());
            }
            other => other?,
        };
        let shared = &self.shared;
        Magick::new(&self.engine, shared).convert(
            read,
            operations,
            self.output_path(),
            |percentage| {
                let pages = pages as f32;
                shared.set_progress(page as f32 / pages + percentage / (100.0 * pages));
            },
        )
    }

    fn convert_gif(
        &mut self,
        png: Option<Box<Job>>,
        mut gif: Box<Job>,
        intermediate: Option<String>,
    ) -> Result<(), JobFailure> {
        let reads_input = png.is_none();
        if let Some(mut png) = png {
            self.shared.set_stage(JobStage::ReadInputImage);
            self.engine
                .log("Convert image to PNG (intermediate format).");
            run_step(&mut png)?;
        }
        self.engine.log("Convert png intermediate image to gif.");
        // The FFmpeg step carries the user's preset, so it applies the input
        // action to what it reads.
        let consumes_input = reads_input && self.preset.post_action != PostConversionAction::None;
        if consumes_input {
            // A cancel accepted after that would delete the GIF as well.
            gif.shared.decide_for_owner();
        }
        run_step(&mut gif)?;
        self.input_consumed = consumes_input;

        match intermediate {
            Some(path) => self.delete_intermediate(&path),
            None => Ok(()),
        }
    }

    fn convert_office(
        &mut self,
        app: OfficeApp,
        intermediate: &str,
        images: Option<Box<Job>>,
    ) -> Result<(), JobFailure> {
        self.shared.set_stage(JobStage::ReadDocument);
        self.shared.set_stage(JobStage::Conversion);
        self.engine
            .log(&format!("Convert {} document to pdf.", app.name()));
        self.engine
            .platform
            .office_export_pdf(app, &self.input, intermediate)
            .map_err(|message| {
                // An empty message means the application could not be used.
                if message.is_empty() {
                    JobFailure::OfficeUnusable
                } else {
                    JobFailure::Exception(message)
                }
            })?;

        let Some(mut images) = images else {
            return Ok(());
        };
        if !files::is_file(intermediate) {
            return Err(JobFailure::OutputFilesNotFound);
        }
        self.engine.log("Convert pdf to images.");
        run_step(&mut images)?;
        self.delete_intermediate(intermediate)
    }

    fn convert_cd(
        &mut self,
        drive_root: &str,
        track: u32,
        intermediate: &str,
        mut compression: Box<Job>,
    ) -> Result<(), JobFailure> {
        self.engine.log("Starting CDA extraction.");
        self.shared.set_stage(JobStage::Extraction);

        let shared = &self.shared;
        let result = self.engine.platform.read_cd_track(
            drive_root,
            track,
            intermediate,
            &mut |fraction| {
                if !shared.is_cancel_requested() {
                    shared.set_progress(fraction);
                }
            },
            shared.cancel_flag(),
        );
        match result {
            Ok(()) => {}
            Err(CdError::NotACdDrive) => return Err(JobFailure::NoDriveLetter),
            Err(CdError::AlreadyOpen) => return Err(JobFailure::CdDriveOpen),
            Err(CdError::CannotOpen) => {
                let letter = drive_root.chars().next().unwrap_or_default();
                return Err(JobFailure::CdDriveUnreadable(letter));
            }
            Err(CdError::NotReady) => return Err(JobFailure::CdDriveNotReady),
            // After these the original still compresses the partial track;
            // the outputs are then deleted with the failed job.
            Err(CdError::Canceled) => shared.fail(JobFailure::Canceled),
            Err(CdError::Ejected) => shared.fail(JobFailure::CdEjected),
            // The original ignores read errors and encodes what it got.
            Err(CdError::Extraction(error)) => self
                .engine
                .log(&format!("The track could not be read completely: {error}")),
        }
        // Another job may use the drive while this one compresses.
        self.shared.set_holds_cd_drive(false);

        if !files::is_file(intermediate) {
            return Err(JobFailure::CdExtractionFailed);
        }
        self.engine.log(&format!(
            "CDA extracted to {intermediate}. Start compression."
        ));
        self.shared.set_stage(JobStage::Conversion);
        // A compression that could not be prepared crashes the original; here
        // its failure becomes the failure of the track (DECISIONS V21).
        if compression.start().is_err() {
            return done(&compression);
        }
        done(&compression)?;
        self.delete_intermediate(intermediate)
    }
}
