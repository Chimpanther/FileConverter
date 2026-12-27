//! Diagnostics logs (`Diagnostics/Debug.cs` and `DiagnosticsData.cs`):
//! one log per thread under `%LocalAppData%\FileConverter\Diagnostics-*`,
//! shown live in the diagnostics window and kept for a day.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};
use std::time::{Duration, SystemTime};

use fc_core::template::{DateLocale, LocalTime, format_date};

const FOLDER_PREFIX: &str = "Diagnostics-";
const RETENTION: Duration = Duration::from_secs(24 * 60 * 60);

/// The local time and the date formats, for folder names and log headers.
pub type Clock = Box<dyn Fn() -> (LocalTime, DateLocale) + Send + Sync>;

/// Where the start-up thread's lines are repeated; `true` for errors. The
/// application writes to the parent console.
pub type Echo = Box<dyn Fn(bool, &str) + Send + Sync>;

/// The log of one thread, as a tab of the diagnostics window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTab {
    pub name: String,
    pub content: String,
}

struct ThreadLog {
    tab: LogTab,
    file: Option<File>,
}

#[derive(Default)]
struct State {
    threads: HashMap<ThreadId, usize>,
    logs: Vec<ThreadLog>,
    revision: u64,
}

/// The logs of this run.
pub struct Diagnostics {
    folder: PathBuf,
    main_thread: ThreadId,
    clock: Clock,
    echo: Echo,
    state: Mutex<State>,
}

impl fmt::Debug for Diagnostics {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Diagnostics")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

/// Removes diagnostics folders created more than a day before `now`. Failures
/// are ignored.
fn delete_old_folders(user_data: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(user_data) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with(&FOLDER_PREFIX.to_ascii_lowercase()) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        // Not every file system records when something was created.
        let created = metadata.created().or_else(|_| metadata.modified());
        let expired = created
            .ok()
            .and_then(|created| now.duration_since(created).ok())
            .is_some_and(|age| age > RETENTION);
        if metadata.is_dir() && expired {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// `path`, else `path (2)`, ... that does not exist.
fn unused(path: PathBuf, extension: &str) -> PathBuf {
    let base = path.to_string_lossy().into_owned();
    let mut candidate = PathBuf::from(format!("{base}{extension}"));
    let mut index = 1_u32;
    while candidate.exists() {
        index += 1;
        candidate = PathBuf::from(format!("{base} ({index}){extension}"));
    }
    candidate
}

impl Diagnostics {
    /// Cleans up, creates this run's folder and logs where it is. The calling
    /// thread is the one whose lines are echoed.
    pub fn start(user_data: &Path, clock: Clock, echo: Echo) -> Self {
        delete_old_folders(user_data, SystemTime::now());
        let (now, _) = clock();
        let name = format!("{FOLDER_PREFIX}{}h{}m{}s", now.hour, now.minute, now.second);
        let folder = unused(user_data.join(name), "");
        // Without the folder the logs live in memory only.
        let _ = fs::create_dir_all(&folder);

        let diagnostics = Self {
            folder,
            main_thread: thread::current().id(),
            clock,
            echo,
            state: Mutex::default(),
        };
        diagnostics.log(&format!(
            "Diagnostics stored at path '{}'",
            diagnostics.folder.display()
        ));
        diagnostics
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn log(&self, message: &str) {
        self.write(false, message);
    }

    /// Logs an error; the caller shows the message box first.
    pub fn error(&self, message: &str) {
        self.write(true, &format!("Error: {message}"));
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while logging leaves usable data.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self, error: bool, message: &str) {
        let current = thread::current();
        let id = current.id();
        if id == self.main_thread {
            (self.echo)(error, message);
        }

        let mut state = self.state();
        let index = match state.threads.get(&id) {
            Some(&index) => index,
            None => {
                let count = state.logs.len();
                let name = match count {
                    0 => "Application".to_owned(),
                    _ => format!("{} ({count})", current.name().unwrap_or("")),
                };
                let log = self.open(name, count + 1);
                state.logs.push(log);
                state.threads.insert(id, count);
                count
            }
        };
        if let Some(log) = state.logs.get_mut(index) {
            append(log, message);
        }
        state.revision += 1;
    }

    fn open(&self, name: String, number: usize) -> ThreadLog {
        let path = unused(self.folder.join(format!("Diagnostics{number}")), ".log");
        let mut log = ThreadLog {
            tab: LogTab {
                name,
                content: String::new(),
            },
            file: File::create(path).ok(),
        };
        let (now, locale) = (self.clock)();
        let format = |style| format_date(&now, style, &locale).unwrap_or_default();
        append(&mut log, &format!("{} {}\n", format("D"), format("T")));
        log
    }

    /// Changes whenever something is logged.
    pub fn revision(&self) -> u64 {
        self.state().revision
    }

    /// The logs, in the order the threads first logged.
    pub fn tabs(&self) -> Vec<LogTab> {
        self.state()
            .logs
            .iter()
            .map(|log| log.tab.clone())
            .collect()
    }

    /// Writes the last line and closes the files.
    pub fn release(&self) {
        self.log("Diagnostics manager released correctly.");
        for log in &mut self.state().logs {
            log.file = None;
        }
    }
}

fn append(log: &mut ThreadLog, message: &str) {
    log.tab.content.push_str(message);
    log.tab.content.push_str("\r\n");
    if let Some(file) = &mut log.file {
        // Nowhere to report a failure to log.
        let _ = write!(file, "{message}\r\n");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn clock() -> Clock {
        Box::new(|| {
            (
                LocalTime {
                    year: 2026,
                    month: 12,
                    day: 27,
                    hour: 3,
                    minute: 4,
                    second: 5,
                    millisecond: 0,
                    utc_offset_minutes: 0,
                },
                DateLocale::invariant(),
            )
        })
    }

    fn directory(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("fc-diag-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("temporary folder");
        path
    }

    #[test]
    fn each_thread_gets_a_file_and_a_tab() {
        let root = directory("threads");
        let echoed = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&echoed);
        let diagnostics = Diagnostics::start(
            &root,
            clock(),
            Box::new(move |error, line| {
                sink.lock().expect("lock").push((error, line.to_owned()));
            }),
        );
        assert_eq!(diagnostics.folder(), root.join("Diagnostics-3h4m5s"));
        diagnostics.log("first");
        diagnostics.error("bad");
        thread::scope(|scope| {
            thread::Builder::new()
                .name("ConversionQueueThread".into())
                .spawn_scoped(scope, || diagnostics.log("queued"))
                .expect("thread");
        });
        diagnostics.release();

        let tabs = diagnostics.tabs();
        assert_eq!(tabs[0].name, "Application");
        assert_eq!(tabs[1].name, "ConversionQueueThread (1)");
        let main = fs::read_to_string(diagnostics.folder().join("Diagnostics1.log")).expect("file");
        assert_eq!(main, tabs[0].content);
        assert!(main.starts_with("Sunday, 27 December 2026 03:04:05\n\r\nDiagnostics stored"));
        assert!(main.contains("Error: bad\r\n"));
        assert!(main.ends_with("Diagnostics manager released correctly.\r\n"));
        let queue =
            fs::read_to_string(diagnostics.folder().join("Diagnostics2.log")).expect("file");
        assert!(queue.ends_with("queued\r\n"));
        // Only the first thread is echoed.
        let echoed = echoed.lock().expect("lock");
        assert!(
            echoed
                .iter()
                .any(|(error, line)| *error && line == "Error: bad")
        );
        assert!(!echoed.iter().any(|(_, line)| line == "queued"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_run_in_the_same_second_gets_its_own_folder() {
        let root = directory("unique");
        let quiet = || Box::new(|_: bool, _: &str| {}) as Echo;
        let first = Diagnostics::start(&root, clock(), quiet());
        let second = Diagnostics::start(&root, clock(), quiet());
        assert_eq!(second.folder(), root.join("Diagnostics-3h4m5s (2)"));
        assert_ne!(first.folder(), second.folder());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn folders_older_than_a_day_are_removed() {
        let root = directory("expiry");
        for name in ["Diagnostics-1h1m1s", "Other"] {
            fs::create_dir(root.join(name)).expect("folder");
        }
        delete_old_folders(&root, SystemTime::now() + RETENTION / 2);
        assert!(root.join("Diagnostics-1h1m1s").exists());
        delete_old_folders(&root, SystemTime::now() + RETENTION * 2);
        assert!(!root.join("Diagnostics-1h1m1s").exists());
        assert!(root.join("Other").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
