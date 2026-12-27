//! Behaviour the golden run cases do not reach, with the real FFmpeg and
//! ImageMagick and a fake operating system.
//!
//! Windows only, and ignored unless asked for because the backends are needed:
//!
//! ```sh
//! FC_BACKENDS=<dir> cargo test -p fc-engine --target x86_64-pc-windows-gnu -- --ignored
//! ```
//!
//! `FC_BACKENDS` is read when the tests are built (the Wine launcher drops the
//! environment); it defaults to `target/backends`.
#![cfg(windows)]

use std::fs::{self, File, FileTimes};
use std::io::Write as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fc_core::preset::keys;
use fc_core::template::{DateLocale, KnownFolders, LocalTime, TemplateContext};
use fc_core::{ConversionPreset, OfficeApp, OutputType, PostConversionAction};
use fc_engine::platform::{CdError, Platform};
use fc_engine::{
    Engine, Job, JobEvent, JobFailure, JobHandle, JobNotice, JobStage, JobState, JobStatus,
};
use fc_queue::{QueueEvent, QueueOptions};

fn backends() -> String {
    let path = option_env!("FC_BACKENDS").map_or_else(
        || format!("{}/../../target/backends", env!("CARGO_MANIFEST_DIR")),
        str::to_owned,
    );
    // A Linux path when cross-compiled; Wine shows the root as `Z:`.
    let path = if path.starts_with('/') {
        format!("Z:{path}")
    } else {
        path
    };
    path.replace('/', "\\")
}

fn fixture(name: &str) -> PathBuf {
    let path = format!(
        "{}/../../tests/golden/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let path = if path.starts_with('/') {
        format!("Z:{path}")
    } else {
        path
    };
    PathBuf::from(path.replace('/', "\\"))
}

/// A disposable directory, removed on drop.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "fc-engine-{}-{}-{name}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("temp")).unwrap();
        fs::create_dir_all(path.join("music")).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn add(&self, name: &str, fixture_name: &str) -> String {
        let path = self.path(name);
        if let Some(parent) = Path::new(&path).parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::copy(fixture(fixture_name), &path).unwrap();
        path
    }

    fn exists(&self, name: &str) -> bool {
        self.0.join(name).is_file()
    }

    fn files_in(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.0.join(folder))
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Runs `ffmpeg` to create a larger input than the fixtures.
    fn ffmpeg(&self, arguments: &[&str]) {
        let status = Command::new(format!("{}\\ffmpeg.exe", backends()))
            .current_dir(&self.0)
            .args(["-v", "error"])
            .args(arguments)
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn magick(&self, arguments: &[&str]) {
        let status = Command::new(format!("{}\\magick\\bin\\magick.exe", backends()))
            .current_dir(&self.0)
            .args(arguments)
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// An image called exactly `name`: ImageMagick expands `%` in the names it
    /// writes, so it is written elsewhere and renamed.
    fn image(&self, name: &str, size: &str, frames: usize) {
        let extension = Path::new(name).extension().unwrap().to_string_lossy();
        let made = format!("made.{extension}");
        let mut arguments = vec!["-size", size];
        arguments.extend(std::iter::repeat_n("xc:red", frames));
        arguments.push(&made);
        self.magick(&arguments);
        fs::rename(self.0.join(&made), self.0.join(name)).unwrap();
    }

    /// `WIDTHxHEIGHT` of the first image of a file.
    fn size(&self, name: &str) -> String {
        let output = Command::new(format!("{}\\magick\\bin\\magick.exe", backends()))
            .current_dir(&self.0)
            .args(["identify", "-format", "%wx%h\n", name])
            .output()
            .unwrap();
        assert!(output.status.success(), "{name}: {output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines().next().unwrap().to_owned()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the fake CD drive does with a track.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Disc {
    Reads,
    /// Waits for cancel, leaving a partial track.
    Stalls,
    ReadError,
    NotReady,
}

#[derive(Debug)]
struct FakePlatform {
    music: String,
    /// Upper-case root treated as a CD drive.
    cd_drive: String,
    disc: Disc,
    office_installed: bool,
    office_pages: usize,
    /// PDF handed out by the export, or the error.
    office_export: Result<PathBuf, String>,
    reading: AtomicUsize,
    most_reading: AtomicUsize,
    /// Cancelled from inside the next timestamp copy, which is between a
    /// conversion succeeding and its input action.
    cancel_while_finishing: Mutex<Option<JobHandle>>,
}

impl FakePlatform {
    fn new(sandbox: &Sandbox) -> Self {
        Self {
            music: sandbox.path("music"),
            cd_drive: "Q:\\".to_owned(),
            disc: Disc::Reads,
            office_installed: true,
            office_pages: 1,
            office_export: Err(String::new()),
            reading: AtomicUsize::new(0),
            most_reading: AtomicUsize::new(0),
            cancel_while_finishing: Mutex::new(None),
        }
    }
}

impl Platform for FakePlatform {
    fn is_cd_drive(&self, drive_root: &str) -> bool {
        drive_root == self.cd_drive
    }

    fn office_available(&self, _app: OfficeApp) -> bool {
        self.office_installed
    }

    fn office_page_count(&self, _app: OfficeApp, _input: &str) -> Result<usize, String> {
        Ok(self.office_pages)
    }

    fn office_export_pdf(&self, _app: OfficeApp, _input: &str, pdf: &str) -> Result<(), String> {
        let source = self.office_export.clone()?;
        fs::copy(source, pdf).map(drop).map_err(|e| e.to_string())
    }

    fn read_cd_track(
        &self,
        _drive_root: &str,
        _track: u32,
        output_wav: &str,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<(), CdError> {
        let now = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_reading.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(300));
        let result = match self.disc {
            Disc::NotReady => Err(CdError::NotReady),
            disc => {
                fs::copy(fixture("tone.wav"), output_wav).unwrap();
                progress(0.5);
                match disc {
                    Disc::Stalls => {
                        while !cancel.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(CdError::Canceled)
                    }
                    Disc::ReadError => Err(CdError::Extraction("scratched".to_owned())),
                    _ => Ok(()),
                }
            }
        };
        self.reading.fetch_sub(1, Ordering::SeqCst);
        result
    }

    fn copy_file_times(&self, from: &str, to: &str) -> std::io::Result<()> {
        if let Some(job) = self.cancel_while_finishing.lock().unwrap().take() {
            job.cancel();
        }
        let source = fs::metadata(from)?;
        let times = FileTimes::new()
            .set_accessed(source.accessed()?)
            .set_modified(source.modified()?);
        File::options().write(true).open(to)?.set_times(times)
    }

    fn template_context(&self, _culture: &str) -> TemplateContext {
        TemplateContext {
            folders: KnownFolders {
                documents: self.music.clone(),
                music: self.music.clone(),
                videos: self.music.clone(),
                pictures: self.music.clone(),
            },
            now: LocalTime {
                year: 2026,
                month: 12,
                day: 27,
                ..LocalTime::default()
            },
            locale: DateLocale::invariant(),
        }
    }
}

fn engine(sandbox: &Sandbox, platform: Arc<FakePlatform>) -> Arc<Engine> {
    let mut engine = Engine::new(platform, backends());
    engine.temp_dir = sandbox.path("temp\\");
    Arc::new(engine)
}

fn plain_engine(sandbox: &Sandbox) -> Arc<Engine> {
    engine(sandbox, Arc::new(FakePlatform::new(sandbox)))
}

fn preset(output: OutputType) -> ConversionPreset {
    ConversionPreset::new("Test", output, &[])
}

fn with_action(output: OutputType, action: PostConversionAction) -> ConversionPreset {
    let mut preset = preset(output);
    preset.post_action = action;
    preset
}

/// Prepares and runs one job on this thread.
fn convert(
    engine: &Arc<Engine>,
    preset: ConversionPreset,
    input: &str,
) -> (JobStatus, Vec<JobNotice>) {
    let mut job = Job::new(Arc::clone(engine), Arc::new(preset), input);
    let notices = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&notices);
    job.handle().set_listener(Arc::new(move |event| {
        if let JobEvent::Notice(notice) = event {
            seen.lock().unwrap().push(notice);
        }
    }));
    job.prepare();
    job.run();
    let notices = notices.lock().unwrap().clone();
    (job.handle().status(), notices)
}

/// Runs one job and cancels it as soon as `when` holds. Returns how long the
/// job took to stop after the cancel.
fn cancel_when(
    engine: &Arc<Engine>,
    preset: ConversionPreset,
    input: &str,
    when: impl Fn(&JobStatus) -> bool,
) -> (JobStatus, Duration) {
    let mut job = Job::new(Arc::clone(engine), Arc::new(preset), input);
    job.prepare();
    let handle = job.handle();
    assert_eq!(handle.state(), JobState::Ready, "{:?}", handle.status());
    let worker = std::thread::spawn(move || job.run());
    let started = Instant::now();
    loop {
        let status = handle.status();
        if when(&status) {
            break;
        }
        assert!(
            !worker.is_finished() && started.elapsed() < Duration::from_secs(120),
            "never reached the point to cancel: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(handle.status().cancelable);
    let cancelled = Instant::now();
    handle.cancel();
    assert_eq!(handle.state(), JobState::Failed);
    worker.join().unwrap();
    (handle.status(), cancelled.elapsed())
}

fn assert_done(status: &JobStatus) {
    assert_eq!(status.state, JobState::Done, "{status:?}");
    assert_eq!(status.stage, JobStage::Done);
    assert_eq!(status.progress, 1.0);
}

fn assert_failed(status: &JobStatus, failure: &JobFailure) {
    assert_eq!(status.state, JobState::Failed, "{status:?}");
    assert_eq!(status.failure.as_ref(), Some(failure), "{status:?}");
}

#[test]
#[ignore = "needs the Windows backends"]
fn cancelling_ffmpeg_kills_it_and_deletes_the_output() {
    let sandbox = Sandbox::new("cancel-ffmpeg");
    sandbox.ffmpeg(&["-f", "lavfi", "-i", "sine=duration=900", "long.wav"]);
    let input = sandbox.path("long.wav");
    let (status, took) = cancel_when(
        &plain_engine(&sandbox),
        preset(OutputType::Mp3),
        &input,
        |status| status.progress > 0.0,
    );
    assert_failed(&status, &JobFailure::Canceled);
    assert!(status.progress < 1.0);
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(!sandbox.exists("long.mp3"));
    assert!(sandbox.exists("long.wav"));
}

#[test]
#[ignore = "needs the Windows backends"]
fn cancelling_a_gif_from_video_no_longer_crashes() {
    let sandbox = Sandbox::new("cancel-gif");
    sandbox.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=120:size=640x480:rate=30",
        "-c:v",
        "mpeg4",
        "long.mp4",
    ]);
    let input = sandbox.path("long.mp4");
    let preset = with_action(OutputType::Gif, PostConversionAction::Delete);
    let (status, _) = cancel_when(&plain_engine(&sandbox), preset, &input, |status| {
        status.stage == JobStage::Pass(fc_core::ffmpeg::PassName::IndexingColors)
    });
    assert_failed(&status, &JobFailure::Canceled);
    assert!(!sandbox.exists("long.gif"));
    assert!(
        sandbox.exists("long.mp4"),
        "a cancelled job keeps its input"
    );
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

#[test]
#[ignore = "needs the Windows backends"]
fn cancelling_between_pdf_pages_deletes_the_written_pages() {
    let sandbox = Sandbox::new("cancel-pdf");
    let mut arguments = vec!["-size", "600x800"];
    arguments.extend(std::iter::repeat_n("xc:red", 8));
    arguments.push("many.pdf");
    sandbox.magick(&arguments);
    let input = sandbox.path("many.pdf");
    // More than one page done: the first output exists by now.
    let (status, _) = cancel_when(
        &plain_engine(&sandbox),
        preset(OutputType::Png),
        &input,
        |status| status.progress > 0.2,
    );
    assert_failed(&status, &JobFailure::Canceled);
    assert_eq!(sandbox.files_in(""), ["many.pdf", "music", "temp"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_gif_from_png_with_archive_is_archived_once_and_done() {
    let sandbox = Sandbox::new("gif-png-archive");
    let input = sandbox.add("a.png", "alpha.png");
    let preset = with_action(OutputType::Gif, PostConversionAction::MoveInArchiveFolder);
    let (status, notices) = convert(&plain_engine(&sandbox), preset, &input);
    assert_done(&status);
    assert_eq!(notices, []);
    assert!(sandbox.exists("a.gif"));
    assert!(!sandbox.exists("a.png"));
    assert_eq!(sandbox.files_in("Conversion Archives"), ["a.png"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_gif_from_jpeg_with_archive_also_archives_the_temporary_png() {
    let sandbox = Sandbox::new("gif-jpg-archive");
    let input = sandbox.add("a.jpg", "photo.jpg");
    let preset = with_action(OutputType::Gif, PostConversionAction::MoveInArchiveFolder);
    let (status, _) = convert(&plain_engine(&sandbox), preset, &input);
    assert_done(&status);
    assert_eq!(sandbox.files_in("Conversion Archives"), ["a.jpg"]);
    // The inner FFmpeg job applies the action to the intermediate, which stays.
    assert_eq!(sandbox.files_in("temp\\Conversion Archives"), ["a.gif.png"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_gif_from_a_gif_with_delete_leaves_only_the_new_file() {
    let sandbox = Sandbox::new("gif-gif-delete");
    let input = sandbox.add("a.gif", "anim.gif");
    let preset = with_action(OutputType::Gif, PostConversionAction::Delete);
    let (status, _) = convert(&plain_engine(&sandbox), preset, &input);
    assert_done(&status);
    assert_eq!(status.input_path, sandbox.path("a_TEMP.gif"));
    assert_eq!(status.output_path, sandbox.path("a.gif"));
    assert_eq!(sandbox.files_in(""), ["a.gif", "music", "temp"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_renamed_input_stays_renamed_when_the_job_fails() {
    let sandbox = Sandbox::new("temp-kept");
    let input = sandbox.add("a.jpg", "broken.png");
    let preset = with_action(OutputType::Jpg, PostConversionAction::Delete);
    let (status, _) = convert(&plain_engine(&sandbox), preset, &input);
    assert_eq!(status.state, JobState::Failed);
    assert!(
        matches!(status.failure, Some(JobFailure::Exception(_))),
        "{status:?}"
    );
    assert_eq!(sandbox.files_in(""), ["a_TEMP.jpg", "music", "temp"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_read_only_input_with_delete_fails_and_keeps_the_output() {
    let sandbox = Sandbox::new("read-only");
    let input = sandbox.add("a.wav", "tone.wav");
    let mut permissions = fs::metadata(&input).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&input, permissions.clone()).unwrap();
    let preset = with_action(OutputType::Mp3, PostConversionAction::Delete);
    let (status, _) = convert(&plain_engine(&sandbox), preset, &input);
    assert_eq!(status.state, JobState::Failed);
    assert_eq!(status.stage, JobStage::Failed);
    assert!(sandbox.exists("a.mp3") && sandbox.exists("a.wav"));
    #[expect(clippy::permissions_set_readonly_false, reason = "Windows attribute")]
    permissions.set_readonly(false);
    fs::set_permissions(&input, permissions).unwrap();
}

#[test]
#[ignore = "needs the Windows backends"]
fn preparation_problems_fail_the_job_instead_of_crashing() {
    let sandbox = Sandbox::new("prepare");
    let engine = plain_engine(&sandbox);
    let wav = sandbox.add("a.wav", "tone.wav");

    let mut bad_date = preset(OutputType::Mp3);
    bad_date.output_file_name_template = Some("(p)(d:q)".to_owned());
    let mut bad_bitrate = preset(OutputType::Mp3);
    bad_bitrate.settings.set(keys::AUDIO_BITRATE, "7");
    for preset in [bad_date, bad_bitrate] {
        let (status, _) = convert(&engine, preset, &wav);
        assert_failed(&status, &JobFailure::InitializationFailed);
    }

    let pdf = sandbox.add("broken.pdf", "broken.png");
    let (status, _) = convert(&engine, preset(OutputType::Png), &pdf);
    assert_failed(&status, &JobFailure::InitializationFailed);

    let (status, _) = convert(&engine, preset(OutputType::Mp3), &sandbox.path("noext"));
    assert_failed(&status, &JobFailure::InitializationFailed);

    // A missing input is only noticed by FFmpeg.
    let (status, _) = convert(&engine, preset(OutputType::Mp3), &sandbox.path("gone.wav"));
    assert!(
        matches!(status.failure, Some(JobFailure::Ffmpeg(_))),
        "{status:?}"
    );
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_missing_ffmpeg_is_reported_and_masked_inside_two_stage_jobs() {
    let sandbox = Sandbox::new("no-ffmpeg");
    let mut engine = Engine::new(
        Arc::new(FakePlatform::new(&sandbox)),
        sandbox.path("nowhere"),
    );
    engine.temp_dir = sandbox.path("temp\\");
    let engine = Arc::new(engine);

    let wav = sandbox.add("a.wav", "tone.wav");
    let (status, _) = convert(&engine, preset(OutputType::Mp3), &wav);
    assert_failed(&status, &JobFailure::FfmpegNotFound);
    assert_eq!(status.output_path, sandbox.path("a.mp3"));

    let gif = sandbox.add("b.gif", "anim.gif");
    let (status, _) = convert(&engine, preset(OutputType::Gif), &gif);
    assert_failed(&status, &JobFailure::InvalidState);
}

#[test]
#[ignore = "needs the Windows backends"]
fn an_unsupported_rotation_is_noticed_and_ignored() {
    let sandbox = Sandbox::new("rotation");
    let input = sandbox.add("a.mp4", "clip.mp4");
    let mut preset = preset(OutputType::Mp4);
    preset.settings.set(keys::VIDEO_ROTATION, "45");
    let (status, notices) = convert(&plain_engine(&sandbox), preset, &input);
    assert_done(&status);
    assert_eq!(notices, [JobNotice::UnsupportedRotation("45".to_owned())]);
}

/// A cancel arriving once the FFmpeg step of a GIF has succeeded must not
/// delete the GIF after that step has already disposed of the input.
#[test]
#[ignore = "needs the Windows backends"]
fn a_late_cancel_cannot_lose_both_the_gif_and_its_input() {
    for action in [
        PostConversionAction::Delete,
        PostConversionAction::MoveInArchiveFolder,
    ] {
        let sandbox = Sandbox::new("late-cancel");
        let input = sandbox.add("a.mp4", "clip.mp4");
        let platform = Arc::new(FakePlatform::new(&sandbox));
        let mut job = Job::new(
            engine(&sandbox, Arc::clone(&platform)),
            Arc::new(with_action(OutputType::Gif, action)),
            &input,
        );
        job.prepare();
        *platform.cancel_while_finishing.lock().unwrap() = Some(job.handle());
        job.run();
        assert!(platform.cancel_while_finishing.lock().unwrap().is_none());
        assert_done(&job.handle().status());
        assert!(sandbox.exists("a.gif"), "{action:?}");
        assert!(!sandbox.exists("a.mp4"), "{action:?}");
    }
}

#[test]
#[ignore = "needs the Windows backends"]
fn percent_signs_in_image_names_read_that_very_file() {
    let sandbox = Sandbox::new("percent-input");
    let engine = plain_engine(&sandbox);
    fs::create_dir(sandbox.0.join("d%d")).unwrap();
    fs::create_dir(sandbox.0.join("d0")).unwrap();
    // The second name of each pair is what ImageMagick makes of the first.
    for (name, decoy) in [
        ("y%d.png", "y0.png"),
        ("r%%.png", "r%.png"),
        ("d%d\\a.png", "d0\\a.png"),
    ] {
        sandbox.image(name, "40x30", 1);
        sandbox.image(decoy, "11x11", 1);
        let mut preset = with_action(OutputType::Jpg, PostConversionAction::Delete);
        // Output names are expanded, folders included, so keep `%` out of it.
        preset.output_file_name_template = Some(sandbox.path("out"));
        let (status, _) = convert(&engine, preset, &sandbox.path(name));
        assert_done(&status);
        assert_eq!(sandbox.size("out.jpg"), "40x30", "{name}");
        assert!(!sandbox.exists(name) && sandbox.exists(decoy), "{name}");
        fs::remove_file(sandbox.path("out.jpg")).unwrap();
    }

    // The PNG steps of GIF and icon conversions.
    for output in [OutputType::Gif, OutputType::Ico] {
        sandbox.image("g%d.jpg", "40x30", 1);
        sandbox.image("g0.jpg", "11x11", 1);
        let mut preset = preset(output);
        preset.output_file_name_template = Some("(p)out".to_owned());
        let (status, _) = convert(&engine, preset, &sandbox.path("g%d.jpg"));
        assert_done(&status);
        let path = &status.output_path;
        if output == OutputType::Gif {
            assert_eq!(sandbox.size(path), "40x30");
        } else {
            // The width and height bytes of the only directory entry: clamped
            // from 40x30, where the decoy would give 8x8.
            assert_eq!(fs::read(path).unwrap()[6..8], [16, 12]);
        }
        fs::remove_file(path).unwrap();
    }

    // Every page of a document.
    sandbox.image("p%d.pdf", "40x30", 2);
    sandbox.image("p0.pdf", "11x11", 1);
    let mut preset = preset(OutputType::Png);
    preset.output_file_name_template = Some("(p)page".to_owned());
    preset.settings.set(keys::IMAGE_SCALE, "0.36");
    let (status, _) = convert(&engine, preset, &sandbox.path("p%d.pdf"));
    assert_done(&status);
    assert_eq!(sandbox.size("page.png"), "40x30");
    assert_eq!(sandbox.size("page (2).png"), "40x30");
}

/// `magick` reads `a1.png` when asked for a missing `a[1].png`.
#[test]
#[ignore = "needs the Windows backends"]
fn a_missing_image_is_not_replaced_by_one_matching_it_as_a_pattern() {
    let sandbox = Sandbox::new("glob");
    let engine = plain_engine(&sandbox);
    sandbox.image("a1.png", "11x11", 1);
    sandbox.image("b1.pdf", "11x11", 1);
    let missing = |status: &JobStatus| {
        assert!(
            matches!(&status.failure, Some(JobFailure::Exception(message))
                if message.starts_with("unable to open image")),
            "{status:?}"
        );
    };
    for name in ["a[1].png", "a{1}.png"] {
        let (status, _) = convert(&engine, preset(OutputType::Jpg), &sandbox.path(name));
        missing(&status);
        assert!(!Path::new(&status.output_path).exists(), "{name}");
    }
    let (status, _) = convert(&engine, preset(OutputType::Png), &sandbox.path("b[1].pdf"));
    assert_failed(&status, &JobFailure::InitializationFailed);

    // Removed while waiting in the queue.
    for (name, fixture_name) in [("a[1].png", "alpha.png"), ("b[1].pdf", "pages.pdf")] {
        let input = sandbox.add(name, fixture_name);
        let mut job = Job::new(
            Arc::clone(&engine),
            Arc::new(preset(OutputType::Jpg)),
            &input,
        );
        job.prepare();
        fs::remove_file(&input).unwrap();
        job.run();
        missing(&job.handle().status());
    }
    assert_eq!(sandbox.files_in(""), ["a1.png", "b1.pdf", "music", "temp"]);
}

#[test]
#[ignore = "needs the Windows backends"]
fn an_output_name_imagemagick_expands_is_reported_missing() {
    let sandbox = Sandbox::new("percent");
    let input = sandbox.add("a.jpg", "photo.jpg");
    let mut preset = preset(OutputType::Png);
    preset.output_file_name_template = Some("(p)out%d".to_owned());
    let (status, notices) = convert(&plain_engine(&sandbox), preset, &input);
    assert_eq!(status.state, JobState::Done);
    assert_eq!(notices, [JobNotice::OutputFilesMissing]);
    assert!(sandbox.exists("out0.png"));
}

#[test]
#[ignore = "needs the Windows backends"]
fn image_conversions_handle_unicode_and_bracketed_names() {
    let sandbox = Sandbox::new("names");
    let engine = plain_engine(&sandbox);
    let input = sandbox.add("Blåbær 🎵 [1].png", "alpha.png");
    let (status, notices) = convert(&engine, preset(OutputType::Jpg), &input);
    assert_done(&status);
    assert_eq!(notices, []);
    assert!(sandbox.exists("Blåbær 🎵 [1].jpg"));
    let input = sandbox.add("Ünï [2] 🎵.pdf", "pages.pdf");
    let (status, _) = convert(&engine, preset(OutputType::Png), &input);
    assert_done(&status);
    assert!(sandbox.exists("Ünï [2] 🎵.png") && sandbox.exists("Ünï [2] 🎵 (2).png"));
}

/// The original cannot write images beyond the path length limit either
/// (`x-long-jpg` and `x-long-pdf` of the differential cases).
#[test]
#[ignore = "needs the Windows backends"]
fn an_image_that_cannot_be_written_fails_even_if_magick_reports_success() {
    let sandbox = Sandbox::new("long");
    let engine = plain_engine(&sandbox);
    let long = format!(
        "{}\\{}\\{}.png",
        "d".repeat(100),
        "e".repeat(100),
        "f".repeat(60)
    );
    let input = sandbox.add(&long, "alpha.png");
    for output in [OutputType::Jpg, OutputType::Png] {
        let (status, notices) = convert(&engine, preset(output), &input);
        assert_eq!(status.state, JobState::Failed, "{output}: {status:?}");
        assert!(matches!(status.failure, Some(JobFailure::Exception(_))));
        assert_eq!(notices, []);
    }
}

#[test]
#[ignore = "needs the Windows backends"]
fn progress_advances_during_image_conversions() {
    let sandbox = Sandbox::new("progress");
    let input = sandbox.add("a.pdf", "pages.pdf");
    let mut job = Job::new(
        plain_engine(&sandbox),
        Arc::new(preset(OutputType::Png)),
        &input,
    );
    job.prepare();
    let handle = job.handle();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, watched) = (Arc::clone(&seen), handle.clone());
    handle.set_listener(Arc::new(move |_| {
        let status = watched.status();
        log.lock().unwrap().push((status.stage, status.progress));
    }));
    job.run();
    let seen = seen.lock().unwrap();
    let stages: Vec<JobStage> = seen.iter().map(|&(stage, _)| stage).collect();
    assert!(stages.contains(&JobStage::ReadDocument));
    assert!(stages.contains(&JobStage::Conversion));
    // Both halves of a two page document are visible.
    assert!(seen.iter().any(|&(_, p)| p > 0.1 && p <= 0.5));
    assert!(seen.iter().any(|&(_, p)| p > 0.6 && p < 1.0));
}

#[test]
#[ignore = "needs the Windows backends"]
fn cancelling_an_image_conversion_kills_magick_and_deletes_the_output() {
    let sandbox = Sandbox::new("cancel-image");
    let input = sandbox.0.join("large.png");
    let generated = std::process::Command::new(format!("{}\\magick\\bin\\magick.exe", backends()))
        .args(["-size", "5000x5000", "plasma:fractal"])
        .arg(&input)
        .status()
        .unwrap();
    assert!(generated.success());
    let input = input.to_str().unwrap();
    let preset = preset(OutputType::Jpg);
    // Alone, and with a second job that names the same output.
    for shared in [false, true] {
        let engine = plain_engine(&sandbox);
        if shared {
            let other = sandbox.path("large.bmp");
            Job::new(Arc::clone(&engine), Arc::new(preset.clone()), other).prepare();
        }
        // Progress is read from the running process, so this is while writing.
        let (status, took) = cancel_when(&engine, preset.clone(), input, |status| {
            status.progress > 0.0 && Path::new(&status.output_path).exists()
        });
        assert_eq!(status.failure, Some(JobFailure::Canceled), "{status:?}");
        assert!(took < Duration::from_secs(20), "{took:?}");
        assert!(!sandbox.0.join("large.jpg").exists());
        assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
    }
}

/// `data` without the times of writing: the `date:` and `tIME` chunks of a PNG,
/// the date lines of a PDF.
fn without_times(data: &[u8]) -> Vec<u8> {
    if let Some(chunks) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        let mut kept = Vec::new();
        let mut rest = chunks;
        while let Some(length) = rest.first_chunk() {
            let (chunk, after) = rest.split_at(12 + u32::from_be_bytes(*length) as usize);
            let data = &chunk[4..];
            if !data.starts_with(b"tIME") && !data.starts_with(b"tEXtdate:") {
                kept.extend_from_slice(chunk);
            }
            rest = after;
        }
        return kept;
    }
    data.split_inclusive(|&byte| byte == b'\n')
        .filter(|line| !line.starts_with(b"/CreationDate") && !line.starts_with(b"/ModDate"))
        .flatten()
        .copied()
        .collect()
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_shared_image_output_is_written_as_an_unshared_one() {
    let sandbox = Sandbox::new("shared-bytes");
    sandbox.magick(&[
        "-size",
        "1200x900",
        "plasma:fractal",
        "-quality",
        "40",
        "a.jpg",
    ]);
    sandbox.magick(&[
        "-size",
        "300x200",
        "plasma:fractal",
        "-depth",
        "16",
        "b.tif",
    ]);
    let engine = |shared_with: Option<(&ConversionPreset, &str)>| {
        let engine = plain_engine(&sandbox);
        if let Some((preset, input)) = shared_with {
            // Prepared and never run: only the name is shared.
            Job::new(Arc::clone(&engine), Arc::new(preset.clone()), input).prepare();
        }
        engine
    };
    for input in ["a.jpg", "b.tif"] {
        for output in [
            OutputType::Pdf,
            OutputType::Png,
            OutputType::Jpg,
            OutputType::Webp,
            OutputType::Avif,
        ] {
            let mut preset = preset(output);
            preset.settings.set(keys::IMAGE_QUALITY, "75");
            preset.settings.set(keys::IMAGE_SCALE, "0.5");
            preset.settings.set(keys::IMAGE_ROTATION, "90");
            let source = sandbox.path(input);
            // Another input of the same stem gets the same output name.
            let other = sandbox.path(&format!("{}.bmp", &input[..1]));

            let (alone, _) = convert(&engine(None), preset.clone(), &source);
            assert_done(&alone);
            let expected = fs::read(&alone.output_path).unwrap();
            fs::remove_file(&alone.output_path).unwrap();

            let (shared, _) = convert(&engine(Some((&preset, &other))), preset, &source);
            assert_done(&shared);
            assert_eq!(shared.output_path, alone.output_path);
            let written = fs::read(&shared.output_path).unwrap();
            fs::remove_file(&shared.output_path).unwrap();
            assert!(
                without_times(&written) == without_times(&expected),
                "{input} to {output:?}: {} bytes alone, {} shared",
                expected.len(),
                written.len()
            );
        }
    }
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

#[test]
#[ignore = "needs the Windows backends"]
fn an_image_output_another_writer_holds_fails_the_job_and_is_kept() {
    let sandbox = Sandbox::new("held");
    let input = sandbox.add("a.png", "photo.png");
    let engine = plain_engine(&sandbox);
    for (output, message) in [
        (OutputType::Jpg, "unable to open image '"),
        (OutputType::Png, "WriteBlob Failed `"),
    ] {
        let preset = Arc::new(preset(output));
        let mut first = Job::new(Arc::clone(&engine), Arc::clone(&preset), &input);
        let mut second = Job::new(Arc::clone(&engine), preset, sandbox.path("a.bmp"));
        first.prepare();
        second.prepare();
        let target = first.handle().output_path();
        let holder = File::options()
            .write(true)
            .create_new(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        first.run();
        let status = first.handle().status();
        assert_eq!(status.state, JobState::Failed, "{status:?}");
        let failure = status.failure.unwrap().to_string();
        assert!(
            failure.starts_with(&format!("{message}{target}'")),
            "{failure}"
        );
        drop(holder);
        assert_eq!(fs::read(&target).unwrap(), b"");
        fs::remove_file(&target).unwrap();
    }
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

/// K2: the failed job deletes what the other writer finished in the meantime.
#[test]
#[ignore = "needs the Windows backends"]
fn a_refused_job_deletes_the_output_finished_before_its_cleanup() {
    let sandbox = Sandbox::new("released");
    let input = sandbox.add("a.png", "photo.png");
    let holder: Arc<Mutex<Option<File>>> = Arc::default();
    let other = Arc::clone(&holder);
    let mut engine = Engine::new(Arc::new(FakePlatform::new(&sandbox)), backends());
    engine.temp_dir = sandbox.path("temp\\");
    // Said between the refusal and the cleanup: the other writer ends here.
    engine.log = Arc::new(move |line| {
        if line.starts_with("Can't open")
            && let Some(mut file) = other.lock().unwrap().take()
        {
            file.write_all(b"finished").unwrap();
        }
    });
    let engine = Arc::new(engine);
    let preset = Arc::new(preset(OutputType::Jpg));
    let mut first = Job::new(Arc::clone(&engine), Arc::clone(&preset), &input);
    let mut second = Job::new(engine, preset, sandbox.path("a.bmp"));
    first.prepare();
    second.prepare();
    let target = first.handle().output_path();
    *holder.lock().unwrap() = Some(
        File::options()
            .write(true)
            .create_new(true)
            .share_mode(1)
            .open(&target)
            .unwrap(),
    );
    first.run();
    assert_eq!(first.handle().state(), JobState::Failed);
    assert!(holder.lock().unwrap().is_none(), "the refusal was not seen");
    assert!(!Path::new(&target).exists());
}

/// The thread watching for the output must not outlive a conversion that
/// panics, or the job never ends.
#[test]
#[ignore = "needs the Windows backends"]
fn a_panic_while_writing_a_shared_image_output_fails_the_job() {
    let sandbox = Sandbox::new("panic");
    let input = sandbox.add("a.png", "photo.png");
    let mut engine = Engine::new(Arc::new(FakePlatform::new(&sandbox)), backends());
    engine.temp_dir = sandbox.path("temp\\");
    // Said before magick.exe is started, so no file ever appears.
    engine.log = Arc::new(|line| {
        assert!(
            !line.starts_with("Execute command: magick -monitor"),
            "boom"
        );
    });
    let engine = Arc::new(engine);
    let preset = Arc::new(preset(OutputType::Jpg));
    let mut first = Job::new(Arc::clone(&engine), Arc::clone(&preset), &input);
    let mut second = Job::new(engine, preset, sandbox.path("a.bmp"));
    first.prepare();
    second.prepare();
    first.run();
    let status = first.handle().status();
    assert_eq!(status.state, JobState::Failed, "{status:?}");
    assert!(status.failure.unwrap().to_string().contains("boom"));
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

fn three_page_pdf(sandbox: &Sandbox) -> PathBuf {
    sandbox.magick(&[
        "-size",
        "200x100",
        "xc:red",
        "xc:green",
        "xc:blue",
        "three.pdf",
    ]);
    sandbox.0.join("three.pdf")
}

#[test]
#[ignore = "needs the Windows backends"]
fn office_documents_are_exported_and_then_converted_page_by_page() {
    let sandbox = Sandbox::new("office");
    let mut platform = FakePlatform::new(&sandbox);
    platform.office_pages = 3;
    platform.office_export = Ok(three_page_pdf(&sandbox));
    let engine = engine(&sandbox, Arc::new(platform));
    fs::write(sandbox.path("doc.docx"), "not read by the fake").unwrap();

    let mut preset = preset(OutputType::Png);
    preset.output_file_name_template = Some("(p)(f) (n:i) of (n:c)".to_owned());
    preset.post_action = PostConversionAction::Delete;
    let (status, notices) = convert(&engine, preset, &sandbox.path("doc.docx"));
    assert_done(&status);
    assert_eq!(notices, []);
    assert!(!status.cancelable);
    for page in 1..=3 {
        assert!(
            sandbox.exists(&format!("doc {page} of 3.png")),
            "page {page}"
        );
    }
    assert!(!sandbox.exists("doc.docx"));
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

#[test]
#[ignore = "needs the Windows backends"]
fn a_wrong_office_page_count_reports_missing_files() {
    let sandbox = Sandbox::new("office-count");
    let mut platform = FakePlatform::new(&sandbox);
    platform.office_pages = 4;
    platform.office_export = Ok(three_page_pdf(&sandbox));
    fs::write(sandbox.path("doc.xlsx"), "x").unwrap();
    let engine = engine(&sandbox, Arc::new(platform));
    let (status, notices) = convert(&engine, preset(OutputType::Jpg), &sandbox.path("doc.xlsx"));
    assert_eq!(status.state, JobState::Done);
    // Once from the image step and once from the document job, as in the
    // original, which shows a message box for each.
    assert_eq!(
        notices,
        [JobNotice::OutputFilesMissing, JobNotice::OutputFilesMissing]
    );
    assert!(sandbox.exists("doc (3).jpg") && !sandbox.exists("doc (4).jpg"));
}

#[test]
#[ignore = "needs the Windows backends"]
fn office_failures_use_the_original_messages() {
    let sandbox = Sandbox::new("office-errors");
    fs::write(sandbox.path("doc.pptx"), "x").unwrap();
    let input = sandbox.path("doc.pptx");

    let mut missing = FakePlatform::new(&sandbox);
    missing.office_installed = false;
    let (status, _) = convert(
        &engine(&sandbox, Arc::new(missing)),
        preset(OutputType::Pdf),
        &input,
    );
    assert_failed(
        &status,
        &JobFailure::OfficeNotAvailable(OfficeApp::PowerPoint),
    );

    let unusable = FakePlatform::new(&sandbox);
    let (status, _) = convert(
        &engine(&sandbox, Arc::new(unusable)),
        preset(OutputType::Pdf),
        &input,
    );
    assert_failed(&status, &JobFailure::OfficeUnusable);

    let mut broken = FakePlatform::new(&sandbox);
    broken.office_export = Err("The file is corrupt".to_owned());
    let (status, _) = convert(
        &engine(&sandbox, Arc::new(broken)),
        preset(OutputType::Pdf),
        &input,
    );
    assert_failed(
        &status,
        &JobFailure::Exception("The file is corrupt".to_owned()),
    );
}

/// Audio CD tracks live on a drive that does not exist here, so their outputs
/// go to the music folder.
fn track_preset() -> ConversionPreset {
    let mut preset = with_action(OutputType::Mp3, PostConversionAction::Delete);
    preset.output_file_name_template = Some("(p:m)(f)".to_owned());
    preset
}

#[test]
#[ignore = "needs the Windows backends"]
fn audio_cd_tracks_are_ripped_one_at_a_time_and_encoded() {
    let sandbox = Sandbox::new("cd");
    let platform = Arc::new(FakePlatform::new(&sandbox));
    let engine = engine(&sandbox, Arc::clone(&platform));
    let preset = Arc::new(track_preset());
    let jobs: Vec<Job> = (1..=3)
        .map(|track| {
            let input = format!("Q:\\Track0{track}.cda");
            Job::new(Arc::clone(&engine), Arc::clone(&preset), input)
        })
        .collect();
    let stages = Arc::new(Mutex::new(Vec::new()));
    let options = QueueOptions {
        max_simultaneous_conversions: 3,
        copy_files_to_clipboard: true,
        ..QueueOptions::default()
    };
    let seen = Arc::clone(&stages);
    let queue = fc_queue::start(jobs, options, move |event| {
        if let QueueEvent::Started(index) = event {
            seen.lock().unwrap().push(index);
        }
    })
    .unwrap();
    let handles = queue.jobs().to_vec();
    let outcome = queue.wait();

    assert!(outcome.all_succeeded, "{:?}", handles[0].status());
    assert_eq!(platform.most_reading.load(Ordering::SeqCst), 1);
    assert_eq!(*stages.lock().unwrap(), [0, 1, 2]);
    let outputs: Vec<String> = (1..=3)
        .map(|track| sandbox.path(&format!("music\\Track0{track}.mp3")))
        .collect();
    assert_eq!(outcome.clipboard, Some(outputs));
    assert_eq!(
        sandbox.files_in("music"),
        ["Track01.mp3", "Track02.mp3", "Track03.mp3"]
    );
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

#[test]
#[ignore = "needs the Windows backends"]
fn cancelling_a_disc_read_fails_the_track_and_cleans_up() {
    let sandbox = Sandbox::new("cd-cancel");
    let mut platform = FakePlatform::new(&sandbox);
    platform.disc = Disc::Stalls;
    let engine = engine(&sandbox, Arc::new(platform));
    let (status, _) = cancel_when(&engine, track_preset(), "Q:\\Track01.cda", |status| {
        status.progress > 0.0
    });
    assert_failed(&status, &JobFailure::Canceled);
    // As in the original the partial track is still compressed, so the text
    // moves on before the output is deleted.
    assert_eq!(status.stage, JobStage::Conversion);
    assert!(!status.holds_cd_drive);
    assert_eq!(sandbox.files_in("music"), Vec::<String>::new());
    assert_eq!(sandbox.files_in("temp"), Vec::<String>::new());
}

#[test]
#[ignore = "needs the Windows backends"]
fn audio_cd_problems_map_to_the_original_messages() {
    let sandbox = Sandbox::new("cd-errors");
    let run = |disc: Disc, input: &str| {
        let mut platform = FakePlatform::new(&sandbox);
        platform.disc = disc;
        convert(&engine(&sandbox, Arc::new(platform)), track_preset(), input).0
    };

    // A read error is ignored and what was read is encoded.
    let status = run(Disc::ReadError, "Q:\\Track01.cda");
    assert_done(&status);
    let status = run(Disc::NotReady, "Q:\\Track02.cda");
    assert_failed(&status, &JobFailure::CdDriveNotReady);
    let status = run(Disc::Reads, "R:\\Track01.cda");
    assert_failed(&status, &JobFailure::NoDriveLetter);
    let status = run(Disc::Reads, "q:\\Track01.cda");
    assert_failed(&status, &JobFailure::NoDriveLetter);
    let status = run(Disc::Reads, "Q:\\Song.cda");
    assert_failed(&status, &JobFailure::NoTrackNumber);
}

#[test]
#[ignore = "needs the Windows backends"]
fn files_on_a_cd_drive_hold_it_and_dates_use_the_platform_clock() {
    let sandbox = Sandbox::new("data-disc");
    let input = sandbox.add("a.wav", "tone.wav");
    let mut platform = FakePlatform::new(&sandbox);
    platform.cd_drive = format!("{}\\", &input[..2]);
    let mut preset = preset(OutputType::Mp3);
    preset.output_file_name_template = Some("(p)(f) (d:yyyy-MM-dd)".to_owned());
    let mut job = Job::new(
        engine(&sandbox, Arc::new(platform)),
        Arc::new(preset),
        &input,
    );
    job.prepare();
    assert!(job.handle().holds_cd_drive());
    job.run();
    assert!(!job.handle().holds_cd_drive());
    assert!(sandbox.exists("a 2026-12-27.mp3"));
    let time = fs::metadata(sandbox.path("a 2026-12-27.mp3"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(time, fs::metadata(&input).unwrap().modified().unwrap());
    assert!(time > UNIX_EPOCH && time <= SystemTime::now());
}
