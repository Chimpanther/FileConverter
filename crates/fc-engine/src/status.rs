//! The observable state of a job, shared between the thread that runs it and
//! the threads that watch or cancel it.

use std::fmt;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Instant;

use crate::failure::{JobFailure, JobNotice, JobStage};

/// `ConversionState` of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JobState {
    /// Not prepared yet.
    #[default]
    Unknown,
    Ready,
    InProgress,
    Done,
    Failed,
}

/// A consistent snapshot of a job.
#[derive(Debug, Clone, PartialEq)]
pub struct JobStatus {
    pub state: JobState,
    pub stage: JobStage,
    /// Fraction done. FFmpeg jobs can exceed 1.
    pub progress: f32,
    /// The file being read; the `_TEMP` name when the input was renamed.
    pub input_path: String,
    /// The output being written (for several outputs, the current one); empty
    /// before preparation produced one.
    pub output_path: String,
    pub failure: Option<JobFailure>,
    /// Whether [`JobHandle::cancel`] would do something now.
    pub cancelable: bool,
    pub started_at: Option<Instant>,
    /// While set, no other job may be started.
    pub holds_cd_drive: bool,
}

/// What happened, for listeners. The details are in [`JobHandle::status`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEvent {
    Changed,
    Notice(JobNotice),
}

/// Called on whichever thread changed the job. It must not block.
pub type JobListener = Arc<dyn Fn(JobEvent) + Send + Sync>;

/// What a sub-job copies to the job that owns it while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mirror {
    Nothing,
    Progress,
    ProgressAndStage,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic inside a job is caught and reported; the data stays usable.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct Inner {
    status: JobStatus,
    /// Set once the result is decided; cancelling is too late then.
    committing: bool,
}

pub(crate) struct Shared {
    inner: Mutex<Inner>,
    cancel_requested: AtomicBool,
    /// The running child process, so that cancelling can kill it.
    child: Mutex<Option<Child>>,
    listener: OnceLock<JobListener>,
    sub_jobs: Mutex<Vec<Arc<Shared>>>,
    parent: Option<(Weak<Shared>, Mirror)>,
    user_can_cancel: bool,
    /// Set on a sub-job whose success settles its owner's result too.
    decides_for_owner: AtomicBool,
}

impl fmt::Debug for Shared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Shared")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl Shared {
    pub(crate) fn new(input: &str, user_can_cancel: bool) -> Arc<Self> {
        Arc::new(Self::build(input, user_can_cancel, None))
    }

    /// A sub-job of this job; cancelling this job also cancels it.
    pub(crate) fn sub_job(
        self: &Arc<Self>,
        input: &str,
        user_can_cancel: bool,
        mirror: Mirror,
    ) -> Arc<Self> {
        let parent = Some((Arc::downgrade(self), mirror));
        let sub = Arc::new(Self::build(input, user_can_cancel, parent));
        lock(&self.sub_jobs).push(Arc::clone(&sub));
        sub
    }

    fn build(input: &str, user_can_cancel: bool, parent: Option<(Weak<Self>, Mirror)>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                status: JobStatus {
                    state: JobState::Unknown,
                    stage: JobStage::PrepareConversion,
                    progress: 0.0,
                    input_path: input.to_owned(),
                    output_path: String::new(),
                    failure: None,
                    cancelable: false,
                    started_at: None,
                    holds_cd_drive: false,
                },
                committing: false,
            }),
            cancel_requested: AtomicBool::new(false),
            child: Mutex::new(None),
            listener: OnceLock::new(),
            sub_jobs: Mutex::new(Vec::new()),
            parent,
            user_can_cancel,
            decides_for_owner: AtomicBool::new(false),
        }
    }

    fn parent(&self) -> Option<(Arc<Self>, Mirror)> {
        self.parent
            .as_ref()
            .and_then(|(parent, mirror)| Some((parent.upgrade()?, *mirror)))
    }

    fn emit(&self, event: JobEvent) {
        if let Some(listener) = self.listener.get() {
            listener(event);
        }
    }

    fn update<R>(&self, change: impl FnOnce(&mut Inner) -> R) -> R {
        let result = {
            let mut inner = lock(&self.inner);
            let result = change(&mut inner);
            inner.status.cancelable = self.user_can_cancel
                && inner.status.state == JobState::InProgress
                && !inner.committing;
            result
        };
        self.emit(JobEvent::Changed);
        result
    }

    pub(crate) fn status(&self) -> JobStatus {
        lock(&self.inner).status.clone()
    }

    pub(crate) fn state(&self) -> JobState {
        lock(&self.inner).status.state
    }

    fn holds_cd_drive(&self) -> bool {
        lock(&self.inner).status.holds_cd_drive
    }

    fn output_path(&self) -> String {
        lock(&self.inner).status.output_path.clone()
    }

    pub(crate) fn failure(&self) -> Option<JobFailure> {
        lock(&self.inner).status.failure.clone()
    }

    pub(crate) fn set_input_path(&self, path: &str) {
        self.update(|inner| path.clone_into(&mut inner.status.input_path));
    }

    pub(crate) fn set_output_path(&self, path: &str) {
        self.update(|inner| path.clone_into(&mut inner.status.output_path));
    }

    pub(crate) fn set_holds_cd_drive(&self, holds: bool) {
        self.update(|inner| inner.status.holds_cd_drive = holds);
    }

    pub(crate) fn set_stage(&self, stage: JobStage) {
        let running = self.update(|inner| {
            inner.status.stage = stage;
            inner.status.state == JobState::InProgress
        });
        if running && let Some((parent, Mirror::ProgressAndStage)) = self.parent() {
            parent.set_stage(stage);
        }
    }

    pub(crate) fn set_progress(&self, progress: f32) {
        let running = self.update(|inner| {
            inner.status.progress = progress;
            inner.status.state == JobState::InProgress
        });
        if running
            && let Some((parent, Mirror::Progress | Mirror::ProgressAndStage)) = self.parent()
        {
            parent.set_progress(progress);
        }
    }

    /// The first failure wins.
    pub(crate) fn fail(&self, failure: JobFailure) {
        self.update(|inner| Self::fail_locked(inner, failure));
    }

    fn fail_locked(inner: &mut Inner, failure: JobFailure) {
        if inner.status.state != JobState::Failed {
            inner.status.state = JobState::Failed;
            inner.status.stage = JobStage::Failed;
            inner.status.failure = Some(failure);
        }
    }

    pub(crate) fn mark_ready(&self) {
        self.update(|inner| {
            if inner.status.state == JobState::Unknown {
                inner.status.state = JobState::Ready;
            }
            if inner.status.state != JobState::Failed {
                inner.status.stage = JobStage::InQueue;
            }
        });
    }

    /// `Ready` to `InProgress`; `false` when the job was not ready.
    pub(crate) fn begin(&self) -> bool {
        self.update(|inner| {
            let ready = inner.status.state == JobState::Ready;
            if ready {
                inner.status.state = JobState::InProgress;
                inner.status.started_at = Some(Instant::now());
            }
            ready
        })
    }

    /// For a sub-job that applies the input action itself: from the moment it
    /// commits, its owner cannot be cancelled either, and it fails instead if
    /// the owner already was.
    pub(crate) fn decide_for_owner(&self) {
        self.decides_for_owner.store(true, Ordering::SeqCst);
    }

    /// Decides the result of the conversion: `false` if it failed, otherwise
    /// `true`, after which it can no longer be cancelled.
    pub(crate) fn commit(&self) -> bool {
        if self.decides_for_owner.load(Ordering::SeqCst)
            && self.state() != JobState::Failed
            && let Some((owner, _)) = self.parent()
            && !owner.commit()
        {
            self.fail(owner.failure().unwrap_or(JobFailure::Canceled));
        }
        self.update(|inner| {
            inner.committing = inner.status.state != JobState::Failed;
            inner.committing
        })
    }

    pub(crate) fn finish(&self) {
        self.update(|inner| {
            inner.status.progress = 1.0;
            inner.status.state = JobState::Done;
            inner.status.stage = JobStage::Done;
        });
    }

    /// Notices of sub-jobs are reported by the job that owns them.
    pub(crate) fn notice(&self, notice: JobNotice) {
        match self.parent() {
            Some((parent, _)) => parent.notice(notice),
            None => self.emit(JobEvent::Notice(notice)),
        }
    }

    pub(crate) fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel_requested
    }

    pub(crate) fn is_cancel_requested(&self) -> bool {
        self.cancel_requested.load(Ordering::SeqCst)
    }

    pub(crate) fn child(&self) -> MutexGuard<'_, Option<Child>> {
        lock(&self.child)
    }

    pub(crate) fn cancel(&self) {
        let accepted = self.update(|inner| {
            let accepted = self.user_can_cancel
                && inner.status.state == JobState::InProgress
                && !inner.committing;
            if accepted {
                self.cancel_requested.store(true, Ordering::SeqCst);
                Self::fail_locked(inner, JobFailure::Canceled);
            }
            accepted
        });
        if !accepted {
            return;
        }
        if let Some(child) = self.child().as_mut() {
            // Fails only when the process has already exited.
            let _ = child.kill();
        }
        // Cloned so that no lock is held while the sub-jobs report.
        let sub_jobs: Vec<_> = lock(&self.sub_jobs).iter().map(Arc::clone).collect();
        for sub_job in sub_jobs {
            sub_job.cancel();
        }
    }
}

/// Watches and cancels a job from any thread.
#[derive(Debug, Clone)]
pub struct JobHandle {
    shared: Arc<Shared>,
}

impl JobHandle {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }

    pub fn status(&self) -> JobStatus {
        self.shared.status()
    }

    pub fn state(&self) -> JobState {
        self.shared.state()
    }

    /// Whether the job keeps others from starting because it reads a disc.
    pub fn holds_cd_drive(&self) -> bool {
        self.shared.holds_cd_drive()
    }

    /// The current output, or `""`; see [`JobStatus::output_path`].
    pub fn output_path(&self) -> String {
        self.shared.output_path()
    }

    /// Fails a running job with [`JobFailure::Canceled`]; its outputs are
    /// deleted when its thread returns. Does nothing for queued or finished
    /// jobs and for Office conversions.
    pub fn cancel(&self) {
        self.shared.cancel();
    }

    /// Registers the listener; only the first registration counts.
    pub fn set_listener(&self, listener: JobListener) {
        let _ = self.shared.listener.set(listener);
    }

    /// Marks the job failed when whatever ran it stopped unexpectedly.
    pub fn abort(&self, message: &str) {
        if !matches!(self.shared.state(), JobState::Done | JobState::Failed) {
            self.shared.fail(JobFailure::Exception(message.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_failure_wins() {
        let shared = Shared::new("C:\\a.wav", true);
        shared.fail(JobFailure::IncompatibleInput);
        shared.fail(JobFailure::Canceled);
        assert_eq!(shared.failure(), Some(JobFailure::IncompatibleInput));
        assert_eq!(shared.status().stage, JobStage::Failed);
    }

    #[test]
    fn only_running_jobs_can_be_cancelled() {
        let shared = Shared::new("C:\\a.wav", true);
        shared.cancel();
        assert_eq!(shared.state(), JobState::Unknown);
        shared.mark_ready();
        shared.cancel();
        assert_eq!(shared.state(), JobState::Ready);
        assert!(shared.begin());
        assert!(shared.status().cancelable);
        shared.cancel();
        assert_eq!(shared.failure(), Some(JobFailure::Canceled));
        assert!(shared.is_cancel_requested());
    }

    #[test]
    fn office_jobs_cannot_be_cancelled() {
        let shared = Shared::new("C:\\a.docx", false);
        shared.mark_ready();
        assert!(shared.begin());
        assert!(!shared.status().cancelable);
        shared.cancel();
        assert_eq!(shared.state(), JobState::InProgress);
    }

    #[test]
    fn a_committed_job_ignores_cancel() {
        let shared = Shared::new("C:\\a.wav", true);
        shared.mark_ready();
        assert!(shared.begin());
        assert!(shared.commit());
        shared.cancel();
        shared.finish();
        assert_eq!(shared.state(), JobState::Done);
        assert_eq!(shared.failure(), None);
    }

    fn running(shared: Arc<Shared>) -> Arc<Shared> {
        shared.mark_ready();
        assert!(shared.begin());
        shared
    }

    #[test]
    fn a_step_that_decides_for_its_owner_makes_it_uncancellable() {
        let owner = running(Shared::new("C:\\a.avi", true));
        let step = running(owner.sub_job("C:\\a.avi", true, Mirror::Nothing));
        step.decide_for_owner();
        assert!(owner.status().cancelable);
        assert!(step.commit());
        assert!(!owner.status().cancelable);
        owner.cancel();
        assert_eq!(owner.failure(), None);
    }

    #[test]
    fn a_step_that_decides_for_its_owner_fails_when_the_owner_was_cancelled() {
        let owner = running(Shared::new("C:\\a.avi", true));
        // Cancelled before the step started, so the cancel did not reach it.
        let step = owner.sub_job("C:\\a.avi", true, Mirror::Nothing);
        owner.cancel();
        let step = running(step);
        step.decide_for_owner();
        assert!(!step.commit());
        assert_eq!(step.failure(), Some(JobFailure::Canceled));
    }

    #[test]
    fn a_failed_step_leaves_its_owner_cancellable() {
        let owner = running(Shared::new("C:\\a.avi", true));
        let step = running(owner.sub_job("C:\\a.avi", true, Mirror::Nothing));
        step.decide_for_owner();
        step.fail(JobFailure::FfmpegLaunchFailed);
        assert!(!step.commit());
        assert!(owner.status().cancelable);
    }

    #[test]
    fn running_sub_jobs_mirror_to_their_owner_and_are_cancelled_with_it() {
        let owner = Shared::new("C:\\a.jpg", true);
        owner.mark_ready();
        assert!(owner.begin());
        let sub = owner.sub_job("C:\\b.png", true, Mirror::ProgressAndStage);
        sub.set_progress(0.5);
        assert_eq!(owner.status().progress, 0.0, "not running yet");
        sub.mark_ready();
        assert!(sub.begin());
        sub.set_progress(0.25);
        sub.set_stage(JobStage::ReadDocument);
        assert_eq!(owner.status().progress, 0.25);
        assert_eq!(owner.status().stage, JobStage::ReadDocument);
        owner.cancel();
        assert_eq!(sub.failure(), Some(JobFailure::Canceled));
    }
}
