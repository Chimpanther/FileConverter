//! What `magick -monitor` costs when its standard error is a pipe, which is
//! how the engine runs it (`fc-engine/src/magick.rs`). Usage:
//!
//! ```text
//! magick_pipe.exe <out.json> <repetitions> <magick.exe> <input> <output>
//! ```
//!
//! Times the conversion with and without `-monitor`, and counts the reads and
//! bytes that arrive on the pipe.

use std::error::Error;
use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::json;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [out, repetitions, magick, input, output] = &arguments[..] else {
        return Err("usage: magick_pipe <out> <repetitions> <magick> <input> <output>".into());
    };
    let mut results = serde_json::Map::new();
    for (name, monitor) in [("with -monitor", true), ("without -monitor", false)] {
        let mut runs = Vec::new();
        for _ in 0..repetitions.parse()? {
            let mut command = Command::new(magick);
            if monitor {
                command.arg("-monitor");
            }
            command
                .args([input, output])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            let started = Instant::now();
            let mut child = command.spawn()?;
            let mut pipe = child.stderr.take().ok_or("no pipe")?;
            let (mut reads, mut bytes) = (0_u64, 0_u64);
            let mut buffer = [0; 4096];
            loop {
                let count = pipe.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                reads += 1;
                bytes += count as u64;
            }
            let status = child.wait()?;
            if !status.success() {
                return Err(format!("magick: {status}").into());
            }
            runs.push(json!({
                "ms": started.elapsed().as_secs_f64() * 1000.0,
                "reads": reads,
                "bytes": bytes,
            }));
        }
        results.insert(name.to_owned(), runs.into());
    }
    std::fs::write(out, serde_json::to_string(&results)?)?;
    Ok(())
}
