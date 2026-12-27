//! The conversion queue (`ConversionService.cs`).
//!
//! All jobs are prepared first, in order. Then they are started strictly in
//! order, at most [`concurrency`] at a time; while a job reads an audio CD (or
//! any file on a CD drive) no other job starts. Finally the queue reports
//! whether everything succeeded and which files belong on the clipboard.

use std::any::Any;
use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use fc_core::Settings;
use fc_engine::{Job, JobEvent, JobHandle, JobListener, JobNotice, JobState};

/// How often the queue looks at the jobs even without a change notification.
const POLL: Duration = Duration::from_millis(50);

/// What the queue needs to watch and control a job from other threads.
pub trait JobControl: Clone + Send + Sync + 'static {
    fn state(&self) -> JobState;
    /// While set on a running job, no other job may start.
    fn holds_cd_drive(&self) -> bool;
    fn output_path(&self) -> String;
    fn cancel(&self);
    /// Marks the job failed because what ran it stopped unexpectedly.
    fn abort(&self, message: &str);
    fn set_listener(&self, listener: JobListener);
}

/// A job the queue can run. [`fc_engine::Job`] is the implementation the
/// application uses.
pub trait QueueJob: Send + 'static {
    type Handle: JobControl;

    fn handle(&self) -> Self::Handle;
    /// Name of the thread that runs the job, shown in diagnostics.
    fn thread_name(&self) -> &'static str;
    fn prepare(&mut self);
    /// Converts; blocks until the job is over.
    fn run(&mut self);
}

impl JobControl for JobHandle {
    fn state(&self) -> JobState {
        JobHandle::state(self)
    }

    fn holds_cd_drive(&self) -> bool {
        JobHandle::holds_cd_drive(self)
    }

    fn output_path(&self) -> String {
        JobHandle::output_path(self)
    }

    fn cancel(&self) {
        JobHandle::cancel(self);
    }

    fn abort(&self, message: &str) {
        JobHandle::abort(self, message);
    }

    fn set_listener(&self, listener: JobListener) {
        JobHandle::set_listener(self, listener);
    }
}

impl QueueJob for Job {
    type Handle = JobHandle;

    fn handle(&self) -> JobHandle {
        Job::handle(self)
    }

    fn thread_name(&self) -> &'static str {
        self.class_name()
    }

    fn prepare(&mut self) {
        Job::prepare(self);
    }

    fn run(&mut self) {
        Job::run(self);
    }
}

/// How the queue runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueOptions {
    /// The setting; 0 or less means half the logical processors.
    pub max_simultaneous_conversions: i32,
    pub copy_files_to_clipboard: bool,
    /// Pause after starting a job before the next one may start. The original
    /// pauses 50 ms, which gives the first of two jobs with the same output
    /// time to create it.
    pub start_interval: Duration,
}

impl Default for QueueOptions {
    fn default() -> Self {
        Self {
            max_simultaneous_conversions: 0,
            copy_files_to_clipboard: false,
            start_interval: Duration::from_millis(50),
        }
    }
}

impl From<&Settings> for QueueOptions {
    fn from(settings: &Settings) -> Self {
        Self {
            max_simultaneous_conversions: settings.max_simultaneous_conversions,
            copy_files_to_clipboard: settings.copy_files_to_clipboard,
            ..Self::default()
        }
    }
}

/// The number of jobs that may run at once.
pub fn concurrency(setting: i32, processors: usize) -> usize {
    usize::try_from(setting)
        .ok()
        .filter(|&count| count > 0)
        .unwrap_or_else(|| (processors / 2).max(1))
}

/// The result of a whole queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueOutcome {
    /// Every job is done; only then may the application exit on its own.
    pub all_succeeded: bool,
    /// The files to put on the clipboard, when the setting asks for it: one
    /// output of every started job, including failed ones.
    pub clipboard: Option<Vec<String>>,
}

/// Reported to the observer. Indices are positions in the list of jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEvent {
    /// Every job is prepared; conversions are about to start.
    Prepared,
    Started(usize),
    /// Something in the job's status changed.
    Changed(usize),
    Notice(usize, JobNotice),
    /// No job is waiting or running any more.
    Finished(QueueOutcome),
}

/// Called on the queue's and the jobs' threads. It must not block; a user
/// interface forwards the event to its own thread.
type Observer = Arc<dyn Fn(QueueEvent) + Send + Sync>;

/// A queue running in the background.
pub struct QueueHandle<H> {
    jobs: Vec<H>,
    scheduler: JoinHandle<QueueOutcome>,
}

impl<H> fmt::Debug for QueueHandle<H> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("QueueHandle")
            .field("jobs", &self.jobs.len())
            .finish_non_exhaustive()
    }
}

impl<H: JobControl> QueueHandle<H> {
    /// The jobs, in the order they were given: for status and cancel.
    pub fn jobs(&self) -> &[H] {
        &self.jobs
    }

    /// Whether [`wait`](Self::wait) would return without blocking.
    pub fn is_finished(&self) -> bool {
        self.scheduler.is_finished()
    }

    /// Blocks until every job's thread has returned, including failed jobs
    /// that are still cleaning up after the queue reported it finished.
    pub fn wait(self) -> QueueOutcome {
        self.scheduler.join().unwrap_or(QueueOutcome {
            all_succeeded: false,
            clipboard: None,
        })
    }
}

/// Prepares and runs `jobs` on a background thread.
///
/// # Errors
///
/// Fails when the queue thread cannot be created.
pub fn start<J: QueueJob>(
    jobs: Vec<J>,
    options: QueueOptions,
    observer: impl Fn(QueueEvent) + Send + Sync + 'static,
) -> io::Result<QueueHandle<J::Handle>> {
    let observer: Observer = Arc::new(observer);
    // One pending signal is enough: the queue looks at every job when woken.
    let (wake, woken) = sync_channel(1);
    let handles: Vec<J::Handle> = jobs.iter().map(QueueJob::handle).collect();
    for (index, handle) in handles.iter().enumerate() {
        let (observer, wake) = (Arc::clone(&observer), wake.clone());
        handle.set_listener(Arc::new(move |event| match event {
            JobEvent::Changed => {
                // Full means the queue is already going to look.
                let _ = wake.try_send(());
                observer(QueueEvent::Changed(index));
            }
            JobEvent::Notice(notice) => observer(QueueEvent::Notice(index, notice)),
        }));
    }

    let scheduler = Scheduler {
        handles: handles.clone(),
        options,
        observer,
        wake,
        woken,
    };
    let scheduler = thread::Builder::new()
        .name("ConversionQueueThread".to_owned())
        .spawn(move || scheduler.run(jobs))?;
    Ok(QueueHandle {
        jobs: handles,
        scheduler,
    })
}

struct Worker {
    thread: JoinHandle<()>,
    returned: Arc<AtomicBool>,
}

impl Worker {
    fn has_returned(&self) -> bool {
        self.returned.load(Ordering::Acquire)
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unexpected internal error")
}

struct Scheduler<H> {
    handles: Vec<H>,
    options: QueueOptions,
    observer: Observer,
    wake: SyncSender<()>,
    woken: Receiver<()>,
}

impl<H: JobControl> Scheduler<H> {
    fn run<J: QueueJob<Handle = H>>(self, mut jobs: Vec<J>) -> QueueOutcome {
        for (job, handle) in jobs.iter_mut().zip(&self.handles) {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| job.prepare())) {
                handle.abort(panic_message(payload.as_ref()));
            }
        }
        (self.observer)(QueueEvent::Prepared);

        let processors = thread::available_parallelism().map_or(1, usize::from);
        let slot_count = concurrency(self.options.max_simultaneous_conversions, processors);
        let mut slots: Vec<Option<Worker>> = (0..slot_count).map(|_| None).collect();
        let mut waiting: Vec<Option<J>> = jobs.into_iter().map(Some).collect();
        let mut files: Vec<String> = Vec::new();

        loop {
            let states: Vec<JobState> = self.handles.iter().map(JobControl::state).collect();
            if !states
                .iter()
                .any(|state| matches!(state, JobState::Ready | JobState::InProgress))
            {
                break;
            }
            let cd_drive_busy =
                self.handles.iter().zip(&states).any(|(handle, &state)| {
                    state == JobState::InProgress && handle.holds_cd_drive()
                });

            let next = states.iter().position(|&state| state == JobState::Ready);
            if let Some(index) = next.filter(|_| !cd_drive_busy)
                && let Some(slot) = slots
                    .iter_mut()
                    .find(|slot| slot.as_ref().is_none_or(Worker::has_returned))
                && let Some(job) = waiting[index].take()
            {
                if let Some(previous) = slot.take() {
                    // Already returned; a panic was handled inside.
                    let _ = previous.thread.join();
                }
                let output = self.handles[index].output_path();
                if !files.contains(&output) {
                    files.push(output);
                }
                *slot = self.launch(index, job);
                thread::sleep(self.options.start_interval);
                continue;
            }

            // A timeout and a signal are handled alike: look again.
            let _ = self.woken.recv_timeout(POLL);
        }

        let outcome = QueueOutcome {
            all_succeeded: self
                .handles
                .iter()
                .all(|handle| handle.state() == JobState::Done),
            clipboard: (self.options.copy_files_to_clipboard && !files.is_empty()).then_some(files),
        };
        (self.observer)(QueueEvent::Finished(outcome.clone()));
        // Jobs that failed early may still be running; wait for their cleanup.
        for worker in slots.into_iter().flatten() {
            let _ = worker.thread.join();
        }
        outcome
    }

    /// Starts a job and waits until it has left `Ready`.
    fn launch<J: QueueJob<Handle = H>>(&self, index: usize, mut job: J) -> Option<Worker> {
        let handle = self.handles[index].clone();
        let returned = Arc::new(AtomicBool::new(false));
        let (worker_handle, worker_returned, wake) =
            (handle.clone(), Arc::clone(&returned), self.wake.clone());
        let spawned = thread::Builder::new()
            .name(job.thread_name().to_owned())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| job.run()));
                if let Err(payload) = result {
                    worker_handle.abort(panic_message(payload.as_ref()));
                } else if matches!(
                    worker_handle.state(),
                    JobState::Ready | JobState::InProgress
                ) {
                    worker_handle.abort("the job stopped without a result");
                }
                worker_returned.store(true, Ordering::Release);
                let _ = wake.try_send(());
            });
        let worker = match spawned {
            Ok(thread) => Worker { thread, returned },
            Err(error) => {
                handle.abort(&error.to_string());
                return None;
            }
        };
        (self.observer)(QueueEvent::Started(index));
        while handle.state() == JobState::Ready && !worker.has_returned() {
            let _ = self.woken.recv_timeout(POLL);
        }
        Some(worker)
    }
}

#[cfg(test)]
mod tests {
    use super::concurrency;

    #[test]
    fn zero_or_less_means_half_the_processors() {
        assert_eq!(concurrency(2, 16), 2);
        assert_eq!(concurrency(40, 2), 40);
        assert_eq!(concurrency(0, 16), 8);
        assert_eq!(concurrency(-1, 7), 3);
        assert_eq!(concurrency(0, 1), 1);
    }
}
