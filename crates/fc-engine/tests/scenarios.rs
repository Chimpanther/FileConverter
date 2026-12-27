//! Cancellation, several jobs at once and colliding file names, on the port's
//! queue and engine, compared with what the original `ConversionService` and
//! jobs did (`tests/golden/scenarios.json`, recorded by
//! `tests/oracle/record_scenarios.sh`).
//!
//! Each scenario is run as `tests/oracle/Scenarios.cs` runs it: the same
//! inputs, the same points to cancel at, the same description of what is left.
//! A scenario marked racy has several recorded outcomes; the port has to
//! produce one of them, each time.
//!
//! Windows only, and ignored unless asked for because the backends are needed
//! (see `windows.rs` for `FC_BACKENDS`):
//!
//! ```sh
//! FC_BACKENDS=<dir> cargo test -p fc-engine --target x86_64-pc-windows-gnu --test scenarios -- --ignored
//! ```
//!
//! `FC_SCENARIOS`, also read when the test is built, limits the run to the
//! scenarios whose name contains it.
#![cfg(windows)]

use std::fs::{self, File, FileTimes};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fc_core::template::TemplateContext;
use fc_core::{ConversionPreset, OfficeApp, OutputType, PostConversionAction};
use fc_engine::platform::{CdError, Platform};
use fc_engine::{Engine, Job, JobHandle, JobStage, JobState};
use fc_queue::{QueueEvent, QueueOptions};
use fc_windows::WindowsPlatform;
use serde_json::{Map, Value, json};

/// Timing decides the order of events, so one scenario runs at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A Linux path when cross-compiled; Wine shows the root as `Z:`.
fn windows_path(path: &str) -> String {
    let path = if path.starts_with('/') {
        format!("Z:{path}")
    } else {
        path.to_owned()
    };
    path.replace('/', "\\")
}

fn backends() -> String {
    windows_path(&option_env!("FC_BACKENDS").map_or_else(
        || format!("{}/../../target/backends", env!("CARGO_MANIFEST_DIR")),
        str::to_owned,
    ))
}

/// 2001-02-03 04:05:06 UTC plus one hour per input, as the recorder sets it.
fn input_time(index: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(981_173_106 + 3600 * index)
}

/// The real system, except that one drive is taken to be a CD drive.
struct PretendCd {
    drive: String,
}

impl Platform for PretendCd {
    fn is_cd_drive(&self, drive_root: &str) -> bool {
        drive_root.eq_ignore_ascii_case(&self.drive)
    }

    fn office_available(&self, app: OfficeApp) -> bool {
        WindowsPlatform.office_available(app)
    }

    fn office_page_count(&self, app: OfficeApp, input: &str) -> Result<usize, String> {
        WindowsPlatform.office_page_count(app, input)
    }

    fn office_export_pdf(&self, app: OfficeApp, input: &str, pdf: &str) -> Result<(), String> {
        WindowsPlatform.office_export_pdf(app, input, pdf)
    }

    fn read_cd_track(
        &self,
        drive_root: &str,
        track: u32,
        output_wav: &str,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<(), CdError> {
        WindowsPlatform.read_cd_track(drive_root, track, output_wav, progress, cancel)
    }

    fn copy_file_times(&self, from: &str, to: &str) -> std::io::Result<()> {
        WindowsPlatform.copy_file_times(from, to)
    }

    fn template_context(&self, culture: &str) -> TemplateContext {
        WindowsPlatform.template_context(culture)
    }
}

struct Folders {
    work: PathBuf,
    root: String,
    temp: String,
    disc: String,
}

impl Folders {
    fn new(name: &str) -> Self {
        let work = std::env::temp_dir().join(format!("fc-scenarios-{}-{name}", std::process::id()));
        let disc = windows_path(&format!("{}/disc/{name}", env!("CARGO_TARGET_TMPDIR")));
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let folders = Self {
            root: text(work.join("root")),
            temp: text(work.join("temp")),
            work,
            disc,
        };
        folders.remove();
        for folder in [&folders.root, &folders.temp, &folders.disc] {
            fs::create_dir_all(folder).unwrap();
        }
        folders
    }

    fn remove(&self) {
        let _ = fs::remove_dir_all(&self.work);
        let _ = fs::remove_dir_all(&self.disc);
    }

    fn input(&self, name: &str) -> String {
        match name.strip_prefix("disc/") {
            Some(name) => format!("{}\\{name}", self.disc),
            None => format!("{}\\{name}", self.root),
        }
    }

    fn normalise(&self, text: &str) -> String {
        text.replace(&self.root, "%ROOT%")
            .replace(&format!("{}\\", self.temp), "%TEMP%\\")
            .replace(&self.temp, "%TEMP%")
            .replace(&self.disc, "%DISC%")
    }

    /// Every file, under the name the recording uses for it.
    fn files(&self) -> Vec<(String, PathBuf)> {
        fn walk(directory: &Path, name: &str, out: &mut Vec<(String, PathBuf)>) {
            for entry in fs::read_dir(directory).unwrap() {
                let entry = entry.unwrap();
                let name = format!("{name}{}", entry.file_name().to_string_lossy());
                if entry.path().is_dir() {
                    walk(&entry.path(), &format!("{name}\\"), out);
                } else {
                    out.push((name, entry.path()));
                }
            }
        }
        let mut files = Vec::new();
        for (folder, prefix) in [
            (&self.root, ""),
            (&self.temp, "%TEMP%\\"),
            (&self.disc, "%DISC%\\"),
        ] {
            walk(Path::new(folder), prefix, &mut files);
        }
        files.sort();
        files
    }
}

/// FNV-1a, as `Scenarios.cs` computes it.
fn hash(data: &[u8]) -> String {
    let hash = data
        .iter()
        .fold(14_695_981_039_346_656_037_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
        });
    format!("{hash:016x}")
}

fn describe(data: &[u8], inputs: &[(String, String)]) -> String {
    let own = hash(data);
    if let Some((name, _)) = inputs.iter().find(|(_, hash)| *hash == own) {
        return format!("input {name}");
    }
    let big = |at: usize| u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
    let little = |at: usize| u16::from_le_bytes(data[at..at + 2].try_into().unwrap());
    match data {
        [] => "empty".to_owned(),
        [_, b'P', b'N', b'G', ..] if data.len() > 24 => format!("png {}x{}", big(16), big(20)),
        [b'G', b'I', b'F', ..] if data.len() > 10 => format!("gif {}x{}", little(6), little(8)),
        // Two ImageMagick builds do not write the same bytes.
        _ if data.len() > 30 && data[8..16] == *b"WEBPVP8 " => {
            format!("webp {}x{}", little(26) & 0x3fff, little(28) & 0x3fff)
        }
        _ => format!("fnv {own}"),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("no text `{key}`"))
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("no list `{key}`"))
}

/// Error texts without what differs between two runs or two ImageMagick builds.
fn comparable_error(error: &str) -> String {
    // The source position and whatever follows a failed write.
    if let Some(start) = error.find("WriteBlob Failed `")
        && let Some(end) = error[start..].find('\'')
    {
        return error[..=start + end].to_owned();
    }
    match (error.find(" @ "), error.rfind(']')) {
        (Some(at), Some(end)) if end > at => format!("{} @ X{}", &error[..at], &error[end..]),
        _ => error.to_owned(),
    }
}

fn preset(scenario: &Value) -> ConversionPreset {
    let output: OutputType = text(scenario, "output_type").parse().unwrap();
    let mut preset = ConversionPreset::new("Test preset", output, &[]);
    for (key, value) in scenario["settings"].as_object().unwrap() {
        preset.settings.set(key, value.as_str().unwrap());
    }
    preset.post_action = PostConversionAction::from_name(text(scenario, "post_action")).unwrap();
    preset
}

fn create_input(recipe: &Value, target: &str) {
    if let Some(recipe) = recipe.as_str() {
        let fixture = recipe.strip_prefix("fixture:").unwrap();
        let source = windows_path(&format!(
            "{}/../../tests/golden/fixtures/{fixture}",
            env!("CARGO_MANIFEST_DIR")
        ));
        fs::copy(source, target).unwrap();
        return;
    }
    let status = Command::new(format!("{}\\ffmpeg.exe", backends()))
        .args(["-loglevel", "error"])
        .args(
            recipe
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap()),
        )
        .arg(target)
        .status()
        .unwrap();
    assert!(status.success(), "can't make {target}");
}

/// Whether the job has got to where the scenario cancels it.
fn reached(when: &str, job: &JobHandle, jobs: &[JobHandle]) -> bool {
    let status = job.status();
    if when == "queued" {
        return status.state == JobState::Ready
            && jobs.iter().any(|other| {
                let other = other.status();
                other.state == JobState::InProgress && other.progress > 0.0
            });
    }
    if status.state != JobState::InProgress {
        return false;
    }
    match when {
        "converting" => status.progress > 0.0 && Path::new(&status.output_path).is_file(),
        "second-page" => {
            let output = &status.output_path;
            output.rfind('.').is_some_and(|dot| {
                let (stem, extension) = output.split_at(dot);
                stem.strip_suffix(" (2)")
                    .is_some_and(|first| Path::new(&format!("{first}{extension}")).is_file())
            })
        }
        "reading-image" => status.stage == JobStage::ReadInputImage && status.progress > 0.0,
        "indexing" => status.stage.text() == "Indexing colors",
        other => panic!("unknown point {other}"),
    }
}

/// State changes in the order they are seen, as `start 0`, `done 0`.
#[derive(Default)]
struct Events {
    seen: Vec<JobState>,
    events: Vec<String>,
}

impl Events {
    fn look(&mut self, index: usize, job: &JobHandle) {
        let status = job.status();
        let before = std::mem::replace(&mut self.seen[index], status.state);
        if before == status.state {
            return;
        }
        let over = matches!(status.state, JobState::Done | JobState::Failed);
        let started = matches!(before, JobState::Unknown | JobState::Ready)
            && (status.state == JobState::InProgress || (over && status.started_at.is_some()));
        if started {
            self.events.push(format!("start {index}"));
        }
        match status.state {
            JobState::Done => self.events.push(format!("done {index}")),
            JobState::Failed => self.events.push(format!("failed {index}")),
            _ => {}
        }
    }
}

/// The job reading a disc releases it just before it is reported done, so the
/// job next in line can be seen starting first. Such a `done` is put before
/// that one start, as `scenarios.py` does with the recording.
fn settle_disc_events(order: &[&str], events: &mut [String]) {
    for (index, name) in order.iter().enumerate() {
        if !name.starts_with("disc/") {
            continue;
        }
        let done = format!("done {index}");
        let next = format!("start {}", index + 1);
        if let Some(at) = events.iter().position(|event| *event == done)
            && at > 0
            && events[at - 1] == next
        {
            events.swap(at - 1, at);
        }
    }
}

/// What the port did, described like a recording.
fn run(scenario: &Value) -> Value {
    let name = text(scenario, "id").replace('/', "-");
    let folders = Folders::new(&name);

    let mut inputs = Vec::new();
    let mut times = Vec::new();
    for (index, (file, recipe)) in (0..).zip(scenario["files"].as_object().unwrap()) {
        let target = folders.input(file);
        create_input(recipe, &target);
        File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_times(FileTimes::new().set_modified(input_time(index)))
            .unwrap();
        inputs.push((file.clone(), hash(&fs::read(&target).unwrap())));
        times.push((file.clone(), input_time(index)));
    }

    let refused = Arc::new(Mutex::new(false));
    // The drive of the pretend disc must not hold the other files.
    let platform = PretendCd {
        drive: folders.disc[..3].to_owned(),
    };
    let mut engine = Engine::new(Arc::new(platform), backends());
    engine.temp_dir = format!("{}\\", folders.temp);
    engine.culture = "en-US".to_owned();
    let seen_refusal = Arc::clone(&refused);
    engine.log = Arc::new(move |line| {
        if line.starts_with("Can't delete file") {
            *seen_refusal.lock().unwrap() = true;
        }
    });
    let engine = Arc::new(engine);
    let preset = Arc::new(preset(scenario));

    let order: Vec<&str> = list(scenario, "order")
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    let jobs: Vec<Job> = order
        .iter()
        .map(|name| {
            Job::new(
                Arc::clone(&engine),
                Arc::clone(&preset),
                folders.input(name),
            )
        })
        .collect();
    let classes: Vec<&str> = jobs.iter().map(Job::class_name).collect();
    let handles: Vec<JobHandle> = jobs.iter().map(Job::handle).collect();

    let events = Arc::new(Mutex::new(Events {
        seen: vec![JobState::Unknown; jobs.len()],
        events: Vec::new(),
    }));
    let (watched, recorded) = (handles.clone(), Arc::clone(&events));
    let concurrency = i32::try_from(scenario["concurrency"].as_i64().unwrap()).unwrap();
    let options = QueueOptions {
        max_simultaneous_conversions: concurrency,
        copy_files_to_clipboard: true,
        ..QueueOptions::default()
    };
    let queue = fc_queue::start(jobs, options, move |event| {
        if let QueueEvent::Changed(index) = event {
            // Looked at under the lock, so that the order of the list is the
            // order of the changes.
            let mut events = recorded.lock().unwrap_or_else(PoisonError::into_inner);
            events.look(index, &watched[index]);
        }
    })
    .unwrap();

    let mut pending: Vec<&Value> = list(scenario, "cancel").iter().collect();
    let mut cancels = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !queue.is_finished() || !pending.is_empty() {
        pending.retain(|request| {
            let index = usize::try_from(request["job"].as_u64().unwrap()).unwrap();
            let job = &handles[index];
            if !reached(text(request, "when"), job, &handles) {
                return true;
            }
            let button = job.status().cancelable;
            job.cancel();
            let after = format!("{:?}", job.state());
            cancels.push(json!({ "job": index, "button": button, "state_after": after }));
            false
        });
        assert!(Instant::now() < deadline, "{name}: does not end");
        assert!(
            pending.is_empty() || !queue.is_finished(),
            "{name}: never reached the point to cancel"
        );
        thread::sleep(Duration::from_millis(1));
    }
    let outcome = queue.wait();

    let results: Vec<Value> = handles
        .iter()
        .zip(classes)
        .map(|(handle, class)| {
            let status = handle.status();
            json!({
                "job": class,
                "state": format!("{:?}", status.state),
                "status": status.stage.text(),
                "error": status
                    .failure
                    .map(|failure| folders.normalise(&failure.to_string()))
                    .unwrap_or_default(),
                "output": folders.normalise(&status.output_path),
            })
        })
        .collect();

    let mut files = Map::new();
    for (file, path) in folders.files() {
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        let source = times.iter().find(|(_, time)| *time == written);
        files.insert(
            file,
            json!({
                "content": describe(&fs::read(&path).unwrap(), &inputs),
                "mtime_of": source.map(|(name, _)| name),
            }),
        );
    }
    folders.remove();

    let mut events = events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .events
        .clone();
    settle_disc_events(&order, &mut events);
    let clipboard: Vec<String> = outcome
        .clipboard
        .unwrap_or_default()
        .iter()
        .map(|file| folders.normalise(file))
        .collect();
    let mut result = json!({
        "jobs": results,
        "events": events,
        "cancel": cancels,
        "all_succeeded": outcome.all_succeeded,
        "clipboard": clipboard,
        "delete_refused": *refused.lock().unwrap(),
        "files": files,
    });
    if concurrency <= 0 {
        let processors = thread::available_parallelism().map_or(1, usize::from);
        result["processors"] = json!(processors);
    }
    result
}

fn comparable(mut outcome: Value) -> Value {
    if let Some(jobs) = outcome.get_mut("jobs").and_then(Value::as_array_mut) {
        for job in jobs {
            let error = comparable_error(job["error"].as_str().unwrap_or_default());
            job["error"] = json!(error);
        }
    }
    outcome
}

/// The original ends with an unhandled exception here, so there is nothing to
/// compare with. The port has to do what cancelling means everywhere else (V3):
/// the job fails, the input stays and nothing else does.
fn check_instead_of_crash(scenario: &Value, outcome: &Value) -> Result<(), String> {
    let order = list(scenario, "order");
    let input = order[0].as_str().unwrap();
    let job = &outcome["jobs"][0];
    let files: Vec<&String> = outcome["files"].as_object().unwrap().keys().collect();
    if job["state"] == "Failed" && job["error"] == "Canceled." && files == [input] {
        Ok(())
    } else {
        Err(format!("instead of the crash: {outcome:#}"))
    }
}

/// Runs the scenarios whose name starts with `group` and reports every
/// difference at once.
fn replay(group: &str) {
    let recorded: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/golden/scenarios.json")).unwrap();
    let filter = option_env!("FC_SCENARIOS").unwrap_or_default();
    assert!(
        recorded.iter().any(|s| text(s, "id").contains(filter)),
        "FC_SCENARIOS={filter} names no scenario"
    );
    let in_group: Vec<&Value> = recorded
        .iter()
        .filter(|s| text(s, "id").starts_with(group))
        .collect();
    assert!(!in_group.is_empty(), "no scenario is recorded for {group}");
    let selected: Vec<&Value> = in_group
        .into_iter()
        .filter(|s| text(s, "id").contains(filter))
        .collect();
    let processors = thread::available_parallelism().map_or(1, usize::from);
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);

    let (mut compared, mut skipped) = (0, 0);
    let mut differences = Vec::new();
    for &scenario in &selected {
        let id = text(scenario, "id");
        let observed: Vec<Value> = list(scenario, "observed")
            .iter()
            .cloned()
            .map(comparable)
            .collect();
        let repeat = scenario["repeat"].as_u64().unwrap();
        let recorded_with = &observed[0]["processors"];
        if !recorded_with.is_null() && *recorded_with != json!(processors) {
            // Written past the capture of the test harness, to be seen.
            let _ = writeln!(
                std::io::stderr(),
                "{id}: skipped, recorded with {recorded_with} processors"
            );
            skipped += repeat;
            continue;
        }
        for _ in 0..repeat {
            let outcome = comparable(run(scenario));
            compared += 1;
            if scenario["crashes"] == true {
                if let Err(difference) = check_instead_of_crash(scenario, &outcome) {
                    differences.push(format!("{id}: {difference}"));
                }
            } else if !observed.contains(&outcome) {
                differences.push(format!(
                    "{id}: the port did\n{outcome:#}\nrecorded from the original:\n{}",
                    observed
                        .iter()
                        .map(|o| format!("{o:#}"))
                        .collect::<Vec<_>>()
                        .join("\nor\n")
                ));
            }
        }
    }
    println!(
        "{group}: {compared} runs compared, {} differ, {skipped} skipped",
        differences.len()
    );
    assert!(
        selected.is_empty() || compared > 0,
        "{group}: every selected scenario was skipped"
    );
    assert!(differences.is_empty(), "{}", differences.join("\n\n"));
}

#[test]
#[ignore = "needs the backends"]
fn cancellation_is_as_recorded() {
    replay("cancel/");
}

#[test]
#[ignore = "needs the backends"]
fn parallel_jobs_are_as_recorded() {
    replay("parallel/");
}

#[test]
#[ignore = "needs the backends"]
fn the_queue_orders_jobs_as_recorded() {
    replay("queue/");
}

#[test]
#[ignore = "needs the backends"]
fn colliding_names_are_as_recorded() {
    replay("collision/");
}
