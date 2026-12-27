//! Running a backend process on behalf of a job.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use fc_core::progress::LineSplitter;

use crate::status::Shared;

/// A finished process.
pub(crate) struct Finished {
    pub status: ExitStatus,
    /// Empty unless capturing was requested.
    pub stdout: String,
}

/// Appends a command line given as one string, exactly as written.
///
/// Windows passes the string through unchanged, like
/// `ProcessStartInfo.Arguments`. Elsewhere it is split with the rules the
/// Microsoft C runtime would apply.
pub(crate) fn command_line(command: &mut Command, arguments: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.raw_arg(arguments);
    }
    #[cfg(not(windows))]
    command.args(split_command_line(arguments));
}

#[cfg(any(not(windows), test))]
fn split_command_line(line: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' if !quoted => arguments.extend(current.take()),
            '\\' => {
                let mut backslashes = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    backslashes += 1;
                }
                let argument = current.get_or_insert_default();
                if chars.peek() == Some(&'"') {
                    argument.extend(std::iter::repeat_n('\\', backslashes / 2));
                    if backslashes % 2 == 1 {
                        argument.push('"');
                        chars.next();
                    }
                } else {
                    argument.extend(std::iter::repeat_n('\\', backslashes));
                }
            }
            '"' => {
                let argument = current.get_or_insert_default();
                if quoted && chars.next_if_eq(&'"').is_some() {
                    argument.push('"');
                } else {
                    quoted = !quoted;
                }
            }
            other => current.get_or_insert_default().push(other),
        }
    }
    arguments.extend(current);
    arguments
}

/// How the diagnostics of a process are collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Diagnostics {
    /// Through a pipe.
    Pipe,
    /// Through a temporary file that is read while the process runs. For a
    /// process that writes a great many small pieces: each one is costly on a
    /// Windows pipe, `magick -monitor` writing a few bytes at a time.
    File,
}

/// A temporary file for diagnostics, removed when dropped.
struct Spool(PathBuf);

impl Spool {
    /// Returns the file the process writes to and the one it is read from,
    /// which have positions of their own.
    fn create() -> io::Result<(Self, File, File)> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "FileConverter-{}-{}.log",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        // A process of the same identifier may have been killed and left one.
        let written = File::create(&path)?;
        let spool = Self(path);
        let read = File::open(&spool.0)?;
        Ok((spool, written, read))
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        // A leftover file in the temporary folder does no harm.
        let _ = fs::remove_file(&self.0);
    }
}

/// Reads what a running process appends to a file, until it has exited.
struct Tail<'a> {
    file: File,
    job: &'a Shared,
}

impl Read for Tail<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            // Asked before reading, so nothing written before the exit is
            // missed. The slot is free again while waiting.
            let exited = match self.job.child().as_mut() {
                Some(child) => child.try_wait()?.is_some(),
                None => true,
            };
            let count = self.file.read(buffer)?;
            if count > 0 || exited {
                return Ok(count);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Runs `command` to completion, handing each line of its diagnostics to
/// `on_line`. Cancelling the job kills the process.
///
/// Both outputs are drained. Returns `Ok(None)` when the job was cancelled
/// before the process could be started.
pub(crate) fn run(
    command: &mut Command,
    job: &Shared,
    capture_stdout: bool,
    diagnostics: Diagnostics,
    mut on_line: impl FnMut(&str),
) -> io::Result<Option<Finished>> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.stdin(Stdio::null()).stdout(if capture_stdout {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    // Without a usable temporary folder the pipe still works.
    let spool = match diagnostics {
        Diagnostics::File => Spool::create().ok(),
        Diagnostics::Pipe => None,
    };
    // Kept until the process has been waited for.
    let (_spool, tail) = match spool {
        Some((spool, written, read)) => {
            command.stderr(written);
            (Some(spool), Some(read))
        }
        None => {
            command.stderr(Stdio::piped());
            (None, None)
        }
    };

    let (stdout, stderr) = {
        // Holding the slot while starting means a concurrent cancel either
        // prevents the start or finds the child to kill.
        let mut slot = job.child();
        if job.is_cancel_requested() {
            return Ok(None);
        }
        let mut child = command.spawn()?;
        let pipes = (child.stdout.take(), child.stderr.take());
        *slot = Some(child);
        pipes
    };
    let mut stderr: Box<dyn Read + '_> = match (tail, stderr) {
        (Some(file), _) => Box::new(Tail { file, job }),
        (None, Some(pipe)) => Box::new(pipe),
        (None, None) => return Err(io::Error::other("the diagnostics pipe is missing")),
    };

    let stdout_reader = stdout.map(|mut stdout| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        })
    });

    let mut splitter = LineSplitter::default();
    let mut buffer = [0; 4096];
    loop {
        match stderr.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => splitter.feed(&buffer[..count], &mut on_line),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    splitter.finish(&mut on_line);

    // Polled so that the slot stays free for a cancel while waiting.
    let status = loop {
        let mut slot = job.child();
        let Some(child) = slot.as_mut() else {
            return Err(io::Error::other("the child process handle was lost"));
        };
        if let Some(status) = child.try_wait()? {
            *slot = None;
            break status;
        }
        drop(slot);
        thread::sleep(Duration::from_millis(5));
    };

    let stdout = match stdout_reader {
        Some(reader) => reader
            .join()
            .map_err(|_| io::Error::other("reading the process output failed"))??,
        None => Vec::new(),
    };
    Ok(Some(Finished {
        status,
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::split_command_line;

    #[test]
    fn splits_like_the_microsoft_c_runtime() {
        let cases: [(&str, &[&str]); 6] = [
            (
                "-n -progress pipe:1  -i \"C:\\a b\\c.wav\" \"C:\\out.mp3\"",
                &[
                    "-n",
                    "-progress",
                    "pipe:1",
                    "-i",
                    "C:\\a b\\c.wav",
                    "C:\\out.mp3",
                ],
            ),
            (r#"a\\\"b "c\\" d"#, &[r#"a\"b"#, r"c\", "d"]),
            (r#""""#, &[""]),
            (r#""a""b""#, &[r#"a"b"#]),
            (r#"-vf "scale=1:2,fps=3""#, &["-vf", "scale=1:2,fps=3"]),
            ("   ", &[]),
        ];
        for (line, expected) in cases {
            assert_eq!(split_command_line(line), expected, "{line}");
        }
    }
}
