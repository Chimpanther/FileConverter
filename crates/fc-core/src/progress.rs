//! Interpretation of FFmpeg's diagnostic output (`ParseFFMPEGOutput`).
//!
//! FFmpeg ends progress lines with a bare carriage return, so callers must
//! split its stderr on both `\r` and `\n` (see [`LineSplitter`]).

use std::sync::LazyLock;

use regex_lite::Regex;

static DURATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"Duration:\s*([0-9][0-9]):([0-9][0-9]):([0-9][0-9])\.([0-9][0-9]),.*bitrate:\s*([0-9]+) kb/s",
    )
    .expect("static pattern")
});
static PROGRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"size=\s*([0-9]+).*time=([0-9][0-9]):([0-9][0-9]):([0-9][0-9]).([0-9][0-9])\s+bitrate=\s*([0-9]+.[0-9])",
    )
    .expect("static pattern")
});

/// What one line of output says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineEvent {
    Nothing,
    /// Fraction of the input processed; may exceed 1.0.
    Progress(f32),
    /// The line reports a failure.
    Error,
}

/// Stateful parser for one job (the duration persists across passes).
#[derive(Debug, Default, Clone)]
pub struct ProgressParser {
    duration_centiseconds: u64,
}

fn centiseconds(captures: &regex_lite::Captures<'_>, first: usize) -> u64 {
    let field = |i: usize| {
        captures
            .get(first + i)
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .unwrap_or(0)
    };
    ((field(0) * 60 + field(1)) * 60 + field(2)) * 100 + field(3)
}

impl ProgressParser {
    /// Interprets one line. `input` and `output` are removed before looking for
    /// error words so that file names cannot trigger a failure.
    pub fn line(&mut self, line: &str, input: &str, output: &str) -> LineEvent {
        if let Some(captures) = DURATION.captures(line) {
            self.duration_centiseconds = centiseconds(&captures, 1);
            return LineEvent::Nothing;
        }

        if self.duration_centiseconds > 0
            && let Some(captures) = PROGRESS.captures(line)
        {
            let done = centiseconds(&captures, 2);
            return LineEvent::Progress(done as f32 / self.duration_centiseconds as f32);
        }

        let mut text = line.to_owned();
        for path in [input, output] {
            if !path.is_empty() {
                text = text.replace(path, "");
            }
        }

        let failed = [
            "Exiting.",
            "Error",
            "Unsupported dimensions",
            "No such file or directory",
        ]
        .iter()
        .any(|word| text.contains(word));
        // Transport streams commonly start with a broken frame.
        let harmless = text.starts_with("Error while decoding stream")
            && text.ends_with("Invalid data found when processing input");
        if failed && !harmless {
            LineEvent::Error
        } else {
            LineEvent::Nothing
        }
    }
}

/// Splits a byte stream into lines ending in `\n`, `\r\n` or `\r`, like
/// .NET's `StreamReader.ReadLine`.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
    after_carriage_return: bool,
}

impl LineSplitter {
    /// Feeds bytes and hands each completed line to `sink`.
    pub fn feed(&mut self, bytes: &[u8], mut sink: impl FnMut(&str)) {
        for &byte in bytes {
            let skip_line_feed = self.after_carriage_return && byte == b'\n';
            self.after_carriage_return = byte == b'\r';
            if skip_line_feed {
                continue;
            }
            if byte == b'\n' || byte == b'\r' {
                sink(&String::from_utf8_lossy(&self.pending));
                self.pending.clear();
            } else {
                self.pending.push(byte);
            }
        }
    }

    /// Flushes a final line without terminator.
    pub fn finish(&mut self, mut sink: impl FnMut(&str)) {
        if !self.pending.is_empty() {
            sink(&String::from_utf8_lossy(&self.pending));
            self.pending.clear();
        }
    }
}
