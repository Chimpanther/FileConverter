//! Runs the port's engine on the `run/*` cases of `tests/golden/run.json` and
//! of `extra.json` (recorded by `record.sh`) the way `RunJob` in `tests/oracle/Program.cs` ran the original: fixtures copied
//! into a fresh directory with a fixed last-write time, all jobs prepared
//! before any runs, then run one after another.
//!
//! Windows only (it starts `ffmpeg.exe` and `magick.exe`); `run.sh` builds it,
//! runs it under Wine and compares the results with `compare.py`.
//!
//! Arguments: `<backends dir> <fixtures dir> <work dir> [case name filter]`.

#[cfg(not(windows))]
fn main() {
    eprintln!("the differential runner only works as a Windows binary; see run.sh");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows::main()
}

#[cfg(windows)]
mod windows {
    use std::error::Error;
    use std::fs::{self, File, FileTimes};
    use std::io::Write as _;
    use std::os::windows::fs::FileTimesExt as _;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use fc_core::{ConversionPreset, OutputType, PostConversionAction};
    use fc_engine::{Engine, Job, JobEvent, JobState};
    use fc_windows::WindowsPlatform;
    use serde_json::{Map, Value, json};

    /// 2001-02-03 04:05:06 UTC, as in the oracle.
    fn fixture_time() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(981_173_106)
    }

    fn creation_time() -> SystemTime {
        fixture_time() - Duration::from_secs(86_400)
    }

    fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
        value.get(key).and_then(Value::as_str)
    }

    /// `Preset` of `Program.cs`.
    fn preset(case: &Value) -> Result<ConversionPreset, Box<dyn Error>> {
        let output: OutputType = text(case, "output_type").ok_or("no output type")?.parse()?;
        let mut preset = ConversionPreset::new("Test preset", output, &[]);
        if let Some(settings) = case.get("settings").and_then(Value::as_object) {
            for (key, value) in settings {
                preset
                    .settings
                    .set(key, value.as_str().ok_or("setting is not text")?);
            }
        }
        if let Some(template) = text(case, "template") {
            preset.output_file_name_template = Some(template.to_owned());
        }
        if let Some(action) = text(case, "post_action") {
            preset.post_action =
                PostConversionAction::from_name(action).ok_or("unknown post action")?;
        }
        Ok(preset)
    }

    fn state_name(state: JobState) -> &'static str {
        match state {
            JobState::Unknown => "Unknown",
            JobState::Ready => "Ready",
            JobState::InProgress => "InProgress",
            JobState::Done => "Done",
            JobState::Failed => "Failed",
        }
    }

    fn list_files(root: &Path, directory: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                list_files(root, &path, out)?;
            } else if let Ok(relative) = path.strip_prefix(root) {
                out.push(relative.to_string_lossy().replace('/', "\\"));
            }
        }
        Ok(())
    }

    struct Directories {
        backends: String,
        fixtures: String,
        work: String,
    }

    fn run_case(case: &Value, directories: &Directories) -> Result<Value, Box<dyn Error>> {
        let id = text(case, "id").ok_or("no id")?;
        let name = id.strip_prefix("run/").unwrap_or(id);
        let root = format!("{}\\cases\\{name}", directories.work);
        let temp = format!("{}\\temp\\{name}\\", directories.work);
        for directory in [&root, &temp] {
            if Path::new(directory).exists() {
                fs::remove_dir_all(directory)?;
            }
            fs::create_dir_all(directory)?;
        }

        let files = case
            .get("files")
            .and_then(Value::as_object)
            .ok_or("no files")?;
        // Wine does not keep a creation time, so whether it can be checked
        // at all is part of the result.
        let mut creation_time_kept = true;
        for (target, fixture) in files {
            let path = format!("{root}\\{target}");
            if let Some(parent) = Path::new(&path).parent() {
                fs::create_dir_all(parent)?;
            }
            match fixture.as_str() {
                Some(fixture) => {
                    fs::copy(format!("{}\\{fixture}", directories.fixtures), &path)?;
                }
                None => fs::write(&path, "existing")?,
            }
            // A creation time of its own shows whether it gets copied too.
            File::options().write(true).open(&path)?.set_times(
                FileTimes::new()
                    .set_created(creation_time())
                    .set_modified(fixture_time()),
            )?;
            creation_time_kept &= fs::metadata(&path)?.created()? == creation_time();
        }

        let log_path = format!("{}\\logs\\{name}.log", directories.work);
        fs::create_dir_all(format!("{}\\logs", directories.work))?;
        let log = Mutex::new(File::create(log_path)?);
        let mut engine = Engine::new(Arc::new(WindowsPlatform), &directories.backends);
        engine.temp_dir = temp.clone();
        engine.culture = "en-US".to_owned();
        engine.log = Arc::new(move |line| {
            if let Ok(mut log) = log.lock() {
                let _ = writeln!(log, "{line}");
            }
        });
        let engine = Arc::new(engine);
        let preset = Arc::new(preset(case)?);

        let notices = Arc::new(Mutex::new(Vec::new()));
        let mut jobs = Vec::new();
        for input in case
            .get("run_inputs")
            .and_then(Value::as_array)
            .ok_or("no run inputs")?
        {
            let input = input.as_str().ok_or("input is not text")?;
            let mut job = Job::new(
                Arc::clone(&engine),
                Arc::clone(&preset),
                format!("{root}\\{input}"),
            );
            let seen = Arc::clone(&notices);
            job.handle().set_listener(Arc::new(move |event| {
                if let (JobEvent::Notice(notice), Ok(mut seen)) = (event, seen.lock()) {
                    seen.push(notice.to_string());
                }
            }));
            job.prepare();
            jobs.push(job);
        }

        let mut results = Vec::new();
        for job in &mut jobs {
            let handle = job.handle();
            let prepared = handle.state();
            if prepared == JobState::Ready {
                job.run();
            }
            let status = handle.status();
            results.push(json!({
                "job": job.class_name(),
                "prepared": state_name(prepared),
                "state": state_name(status.state),
                "stage": status.stage.text(),
                "error": status.failure.map(|f| f.to_string()).unwrap_or_default(),
                "output": status.output_path.replace(&root, "%ROOT%"),
                "progress": status.progress,
            }));
        }

        let mut names = Vec::new();
        list_files(Path::new(&root), Path::new(&root), &mut names)?;
        names.sort();
        let mut listing = Map::new();
        for relative in names {
            let metadata = fs::metadata(format!("{root}\\{relative}"))?;
            listing.insert(
                relative,
                json!({
                    "size": metadata.len(),
                    "mtime_copied": metadata.modified()? == fixture_time(),
                    "created_copied": metadata.created()? == creation_time(),
                }),
            );
        }

        let mut leftovers = Vec::new();
        list_files(Path::new(&temp), Path::new(&temp), &mut leftovers)?;
        Ok(json!({
            "jobs": results,
            "files": listing,
            "temp_leftovers": leftovers,
            "notices": notices.lock().map(|n| n.clone()).unwrap_or_default(),
            "root": root,
            "creation_time_kept": creation_time_kept,
        }))
    }

    pub(super) fn main() -> Result<(), Box<dyn Error>> {
        let mut arguments = std::env::args().skip(1);
        let (Some(backends), Some(fixtures), Some(work)) =
            (arguments.next(), arguments.next(), arguments.next())
        else {
            return Err("usage: differential <backends> <fixtures> <work> [filter]".into());
        };
        let filter = arguments.next().unwrap_or_default();
        let directories = Directories {
            backends,
            fixtures,
            work,
        };

        let mut cases: Vec<Value> = serde_json::from_str(include_str!("../golden/run.json"))?;
        cases.extend(serde_json::from_str::<Vec<Value>>(include_str!(
            "extra.json"
        ))?);
        let mut results = Map::new();
        for case in &cases {
            let id = text(case, "id").ok_or("no id")?;
            if !id.contains(&filter) {
                continue;
            }
            eprintln!("{id}");
            let result = run_case(case, &directories)
                .unwrap_or_else(|error| json!({ "harness_error": error.to_string() }));
            results.insert(id.to_owned(), result);
        }
        fs::write(
            format!("{}\\results.json", directories.work),
            serde_json::to_string_pretty(&Value::Object(results))?,
        )?;
        Ok(())
    }
}
