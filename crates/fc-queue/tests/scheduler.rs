//! The scheduler with scripted jobs: each job waits for the test's commands,
//! so every ordering decision is observable without timing assumptions. The
//! "does not start" checks wait a while, which can only hide a defect on a
//! very slow machine, never report a false one.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fc_engine::{JobEvent, JobListener, JobState};
use fc_queue::{JobControl, QueueEvent, QueueJob, QueueOptions, QueueOutcome, start};

const SOON: Duration = Duration::from_secs(10);
const A_WHILE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
enum Command {
    /// Return from `run` with this final state.
    Finish(JobState),
    /// Report a final state but keep the thread busy.
    Settle(JobState),
    ReleaseCdDrive,
    Panic,
    /// Return from `run` without reaching a final state.
    Vanish,
}

#[derive(Clone)]
struct Probe {
    index: usize,
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    state: JobState,
    holds_cd: bool,
    output: String,
    cancelled: bool,
    abort_message: Option<String>,
    listener: Option<JobListener>,
}

impl Probe {
    fn change(&self, change: impl FnOnce(&mut Inner)) {
        let listener = {
            let mut inner = self.inner.lock().unwrap();
            change(&mut inner);
            inner.listener.clone()
        };
        if let Some(listener) = listener {
            listener(JobEvent::Changed);
        }
    }
}

impl JobControl for Probe {
    fn state(&self) -> JobState {
        self.inner.lock().unwrap().state
    }

    fn holds_cd_drive(&self) -> bool {
        self.inner.lock().unwrap().holds_cd
    }

    fn output_path(&self) -> String {
        self.inner.lock().unwrap().output.clone()
    }

    fn cancel(&self) {
        self.change(|inner| {
            if inner.state == JobState::InProgress {
                inner.cancelled = true;
                inner.state = JobState::Failed;
            }
        });
    }

    fn abort(&self, message: &str) {
        self.change(|inner| {
            inner.state = JobState::Failed;
            inner.abort_message = Some(message.to_owned());
        });
    }

    fn set_listener(&self, listener: JobListener) {
        self.inner.lock().unwrap().listener = Some(listener);
    }
}

struct FakeJob {
    probe: Probe,
    prepared_state: JobState,
    holds_cd: bool,
    log: Sender<String>,
    commands: Receiver<Command>,
}

impl QueueJob for FakeJob {
    type Handle = Probe;

    fn handle(&self) -> Probe {
        self.probe.clone()
    }

    fn thread_name(&self) -> &'static str {
        "FakeJob"
    }

    fn prepare(&mut self) {
        self.log
            .send(format!("prepare {}", self.probe.index))
            .unwrap();
        let (state, holds_cd) = (self.prepared_state, self.holds_cd);
        self.probe.change(|inner| {
            inner.state = state;
            inner.holds_cd = holds_cd;
        });
    }

    fn run(&mut self) {
        self.probe
            .change(|inner| inner.state = JobState::InProgress);
        self.log.send(format!("run {}", self.probe.index)).unwrap();
        loop {
            match self.commands.recv_timeout(SOON).expect("a command") {
                Command::Finish(state) => {
                    self.probe.change(|inner| inner.state = state);
                    return;
                }
                Command::Settle(state) => self.probe.change(|inner| inner.state = state),
                Command::ReleaseCdDrive => self.probe.change(|inner| inner.holds_cd = false),
                Command::Panic => panic!("the job blew up"),
                Command::Vanish => return,
            }
        }
    }
}

struct Script {
    probes: Vec<Probe>,
    commands: Vec<Sender<Command>>,
    log: Receiver<String>,
}

impl Script {
    fn next(&self) -> String {
        self.log.recv_timeout(SOON).expect("the queue to progress")
    }

    fn nothing_happens(&self) {
        assert_eq!(self.log.recv_timeout(A_WHILE).ok(), None);
    }

    fn tell(&self, job: usize, command: Command) {
        self.commands[job].send(command).unwrap();
    }
}

#[derive(Clone, Copy)]
struct Spec {
    prepared: JobState,
    holds_cd: bool,
    output: &'static str,
}

fn ready(output: &'static str) -> Spec {
    Spec {
        prepared: JobState::Ready,
        holds_cd: false,
        output,
    }
}

fn jobs(specs: &[Spec]) -> (Vec<FakeJob>, Script) {
    let (log, log_receiver) = channel();
    let mut script = Script {
        probes: Vec::new(),
        commands: Vec::new(),
        log: log_receiver,
    };
    let jobs = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let probe = Probe {
                index,
                inner: Arc::new(Mutex::new(Inner {
                    state: JobState::Unknown,
                    holds_cd: false,
                    output: spec.output.to_owned(),
                    cancelled: false,
                    abort_message: None,
                    listener: None,
                })),
            };
            let (commands, receiver) = channel();
            script.probes.push(probe.clone());
            script.commands.push(commands);
            FakeJob {
                probe,
                prepared_state: spec.prepared,
                holds_cd: spec.holds_cd,
                log: log.clone(),
                commands: receiver,
            }
        })
        .collect();
    (jobs, script)
}

fn options(max: i32) -> QueueOptions {
    QueueOptions {
        max_simultaneous_conversions: max,
        copy_files_to_clipboard: true,
        start_interval: Duration::ZERO,
    }
}

#[test]
fn all_jobs_are_prepared_first_and_start_in_order_within_the_limit() {
    let (jobs, script) = jobs(&[ready("a"), ready("b"), ready("c")]);
    let queue = start(jobs, options(2), |_| {}).unwrap();

    for index in 0..3 {
        assert_eq!(script.next(), format!("prepare {index}"));
    }
    assert_eq!(script.next(), "run 0");
    assert_eq!(script.next(), "run 1");
    script.nothing_happens();

    script.tell(1, Command::Finish(JobState::Done));
    assert_eq!(script.next(), "run 2");
    script.tell(0, Command::Finish(JobState::Done));
    script.tell(2, Command::Finish(JobState::Done));

    assert_eq!(
        queue.wait(),
        QueueOutcome {
            all_succeeded: true,
            clipboard: Some(vec!["a".into(), "b".into(), "c".into()]),
        }
    );
}

#[test]
fn a_job_reading_a_disc_blocks_every_start_until_it_releases_the_drive() {
    let reading = Spec {
        holds_cd: true,
        ..ready("a")
    };
    let (jobs, script) = jobs(&[reading, ready("b"), ready("c")]);
    let queue = start(jobs, options(4), |_| {}).unwrap();
    for _ in 0..3 {
        script.next();
    }

    assert_eq!(script.next(), "run 0");
    script.nothing_happens();
    script.tell(0, Command::ReleaseCdDrive);
    // Both wait for the flag, not for the job to end.
    assert_eq!(script.next(), "run 1");
    assert_eq!(script.next(), "run 2");
    for job in 0..3 {
        script.tell(job, Command::Finish(JobState::Done));
    }
    assert!(queue.wait().all_succeeded);
}

#[test]
fn a_disc_job_may_start_while_other_jobs_run() {
    let reading = Spec {
        holds_cd: true,
        ..ready("b")
    };
    let (jobs, script) = jobs(&[ready("a"), reading, ready("c")]);
    let queue = start(jobs, options(4), |_| {}).unwrap();
    for _ in 0..3 {
        script.next();
    }
    assert_eq!(script.next(), "run 0");
    assert_eq!(script.next(), "run 1");
    script.nothing_happens();
    script.tell(1, Command::Finish(JobState::Done));
    assert_eq!(script.next(), "run 2");
    script.tell(0, Command::Finish(JobState::Done));
    script.tell(2, Command::Finish(JobState::Done));
    queue.wait();
}

#[test]
fn jobs_that_failed_preparation_are_skipped_and_failures_prevent_success() {
    let broken = Spec {
        prepared: JobState::Failed,
        ..ready("never")
    };
    let (jobs, script) = jobs(&[broken, ready("same"), ready("same")]);
    let queue = start(jobs, options(1), |_| {}).unwrap();
    for _ in 0..3 {
        script.next();
    }
    assert_eq!(script.next(), "run 1");
    script.tell(1, Command::Finish(JobState::Failed));
    assert_eq!(script.next(), "run 2");
    script.tell(2, Command::Finish(JobState::Done));
    // Listed once, although the first of them failed.
    assert_eq!(
        queue.wait(),
        QueueOutcome {
            all_succeeded: false,
            clipboard: Some(vec!["same".into()]),
        }
    );
}

#[test]
fn a_failed_job_keeps_its_slot_and_does_not_delay_the_report() {
    let (events, received) = channel();
    let (jobs, script) = jobs(&[ready("a"), ready("b")]);
    let events = Mutex::new(events);
    let queue = start(jobs, options(1), move |event| {
        if let QueueEvent::Finished(outcome) = event {
            events.lock().unwrap().send(outcome).unwrap();
        }
    })
    .unwrap();
    script.next();
    script.next();
    assert_eq!(script.next(), "run 0");

    script.tell(0, Command::Settle(JobState::Failed));
    script.nothing_happens();
    script.tell(0, Command::Finish(JobState::Failed));
    assert_eq!(script.next(), "run 1");

    // Reported as soon as no job waits or runs, while the thread still works.
    script.tell(1, Command::Settle(JobState::Failed));
    let outcome = received.recv_timeout(SOON).unwrap();
    assert!(!outcome.all_succeeded);
    script.tell(1, Command::Finish(JobState::Failed));
    assert_eq!(queue.wait(), outcome);
}

#[test]
fn jobs_can_be_cancelled_and_crashes_do_not_stop_the_queue() {
    let (jobs, script) = jobs(&[ready("a"), ready("b"), ready("c"), ready("d")]);
    let queue = start(jobs, options(1), |_| {}).unwrap();
    for _ in 0..4 {
        script.next();
    }

    assert_eq!(script.next(), "run 0");
    queue.jobs()[0].cancel();
    assert!(script.probes[0].inner.lock().unwrap().cancelled);
    script.tell(0, Command::Finish(JobState::Failed));

    assert_eq!(script.next(), "run 1");
    script.tell(1, Command::Panic);
    assert_eq!(script.next(), "run 2");
    script.tell(2, Command::Vanish);
    assert_eq!(script.next(), "run 3");
    script.tell(3, Command::Finish(JobState::Done));

    assert!(!queue.wait().all_succeeded);
    let message = |job: usize| {
        script.probes[job]
            .inner
            .lock()
            .unwrap()
            .abort_message
            .clone()
    };
    assert_eq!(message(1).as_deref(), Some("the job blew up"));
    assert_eq!(
        message(2).as_deref(),
        Some("the job stopped without a result")
    );
    assert_eq!(message(3), None);
}

#[test]
fn events_follow_the_queue_and_the_clipboard_is_optional() {
    let (events, received) = channel();
    let events = Mutex::new(events);
    let (jobs, script) = jobs(&[ready("a")]);
    let without_clipboard = QueueOptions {
        copy_files_to_clipboard: false,
        ..options(0)
    };
    let queue = start(jobs, without_clipboard, move |event| {
        if !matches!(event, QueueEvent::Changed(_)) {
            events.lock().unwrap().send(event).unwrap();
        }
    })
    .unwrap();
    script.next();
    script.next();
    script.tell(0, Command::Finish(JobState::Done));
    let outcome = queue.wait();
    assert_eq!(outcome.clipboard, None);
    assert_eq!(
        received.try_iter().collect::<Vec<_>>(),
        [
            QueueEvent::Prepared,
            QueueEvent::Started(0),
            QueueEvent::Finished(outcome),
        ]
    );
}

#[test]
fn an_empty_queue_succeeds() {
    let (jobs, _script) = jobs(&[]);
    assert_eq!(
        start(jobs, options(1), |_| {}).unwrap().wait(),
        QueueOutcome {
            all_succeeded: true,
            clipboard: None,
        }
    );
}
