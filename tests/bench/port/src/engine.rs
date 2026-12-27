//! Times the port's conversion engine. Usage:
//!
//! ```text
//! engine.exe noop                                  start, then exit
//! engine.exe run <spec.json> <out.json> <app dir>  one job or one batch, several times
//! ```
//!
//! `<app dir>` is the folder with `ffmpeg.exe`, `magick\` and Ghostscript. The
//! counterpart for the original is `tests/bench/original/Bench.cs`; both read
//! the same spec and time the same span: from creating the jobs until the last
//! one has finished.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Instant;

use fc_core::{ConversionPreset, OutputType};
use fc_engine::{Engine, Job, JobState};
use fc_queue::{QueueEvent, QueueOptions};
use fc_windows::WindowsPlatform;
use serde_json::{Map, Value, json};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["noop"] => Ok(()),
        ["run", spec, out, application] => run(spec, out, application),
        _ => Err("usage: engine noop | engine run <spec> <out> <app dir>".into()),
    }
}

fn text<'a>(spec: &'a Value, key: &str) -> Result<&'a str, Box<dyn Error>> {
    spec[key]
        .as_str()
        .ok_or_else(|| format!("{key} missing").into())
}

fn run(spec: &str, out: &str, application: &str) -> Result<(), Box<dyn Error>> {
    let spec: Value = serde_json::from_str(&fs::read_to_string(spec)?)?;
    let batch = text(&spec, "mode")? == "batch";
    let output: OutputType = text(&spec, "output_type")?.parse()?;
    let sources: Vec<&str> = spec["inputs"]
        .as_array()
        .ok_or("inputs missing")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let iterations = spec["iterations"].as_u64().ok_or("iterations missing")?;
    let concurrency = i32::try_from(spec["concurrency"].as_i64().unwrap_or(0))?;

    let engine = Arc::new(Engine::new(Arc::new(WindowsPlatform), application));
    let mut runs = Vec::new();
    for iteration in 0..iterations {
        let directory = format!("{}\\i{iteration}", text(&spec, "workdir")?);
        if Path::new(&directory).exists() {
            fs::remove_dir_all(&directory)?;
        }
        fs::create_dir_all(&directory)?;
        let mut inputs = Vec::new();
        let mut names = Vec::new();
        for source in &sources {
            let name = Path::new(source).file_name().ok_or("no file name")?;
            let name = name.to_string_lossy().into_owned();
            let copy = format!("{directory}\\{name}");
            fs::copy(source, &copy)?;
            inputs.push(copy);
            names.push(name);
        }

        let preset = Arc::new(ConversionPreset::new("Bench", output, &[]));
        let started = Instant::now();
        let mut jobs: Vec<Job> = inputs
            .iter()
            .map(|input| Job::new(Arc::clone(&engine), Arc::clone(&preset), input.clone()))
            .collect();
        let handles: Vec<_> = jobs.iter().map(Job::handle).collect();
        let milliseconds = if batch {
            let options = QueueOptions {
                max_simultaneous_conversions: concurrency,
                ..QueueOptions::default()
            };
            let (finished, wait) = channel();
            let queue = fc_queue::start(jobs, options, move |event| {
                if let QueueEvent::Finished(_) = event {
                    let _ = finished.send(());
                }
            })?;
            wait.recv()?;
            let milliseconds = started.elapsed().as_secs_f64() * 1000.0;
            queue.wait();
            milliseconds
        } else {
            let job = jobs.first_mut().ok_or("no input")?;
            job.prepare();
            if job.handle().state() == JobState::Ready {
                job.run();
            }
            started.elapsed().as_secs_f64() * 1000.0
        };

        let mut files = Map::new();
        let mut entries: Vec<_> = fs::read_dir(&directory)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !names.contains(&name) {
                files.insert(name, entry.metadata()?.len().into());
            }
        }
        let errors: Vec<String> = handles
            .iter()
            .map(fc_engine::JobHandle::status)
            .filter(|status| status.state != JobState::Done)
            .map(|status| format!("{:?}: {:?}", status.state, status.failure))
            .collect();
        runs.push(json!({
            "ms": milliseconds,
            "ok": errors.is_empty(),
            "errors": errors,
            "files": files,
        }));
        fs::remove_dir_all(&directory)?;
    }
    fs::write(out, serde_json::to_string(&json!({ "iterations": runs }))?)?;
    Ok(())
}
