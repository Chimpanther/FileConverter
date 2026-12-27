//! What the conversion window shows: job rows, the estimated time left, the
//! taskbar indicator and the countdown before the application exits
//! (`ConversionJobControl.xaml`, `MainViewModel.cs` and their converters).

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use fc_engine::{JobFailure, JobState, JobStatus};
use fc_i18n::{Key, Strings};

/// Hands `show` what arrives while `running`, then whatever is still queued.
/// This is for the time after the event loop has ended, when nothing posted to
/// it runs any more: a job's notice must still reach the user and the log.
pub fn drain<T>(reports: &Receiver<T>, running: impl Fn() -> bool, mut show: impl FnMut(T)) {
    const POLL: Duration = Duration::from_millis(50);
    while running() {
        match reports.recv_timeout(POLL) {
            Ok(report) => show(report),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    reports.try_iter().for_each(show);
}

/// One row of the conversion window.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub output_path: String,
    pub input_path: String,
    pub error: String,
    /// What the job is doing.
    pub label: String,
    /// Selects the colours and the icon.
    pub state: JobState,
    pub progress: f32,
    /// Empty until an estimate is possible.
    pub remaining: String,
    pub cancel_enabled: bool,
}

/// The localised text of a failure.
pub fn failure_text(failure: &JobFailure, strings: &Strings) -> String {
    let Some(key) = failure.resource_key().and_then(Key::from_name) else {
        return failure.to_string();
    };
    let text = strings.get(key);
    match failure.argument() {
        Some(argument) => text.replace("{0}", &argument),
        None => text.to_owned(),
    }
}

impl Row {
    /// The row for a job. The estimate uses `now`; like the original it is
    /// only recomputed when the job changes, so keep the row until then.
    pub fn new(status: &JobStatus, strings: &Strings, now: Instant) -> Self {
        let label = status
            .stage
            .resource_key()
            .and_then(Key::from_name)
            .map_or_else(|| status.stage.text(), |key| strings.get(key));
        let elapsed = status
            .started_at
            .map(|started| now.saturating_duration_since(started));
        Self {
            output_path: status.output_path.clone(),
            input_path: status.input_path.clone(),
            error: status
                .failure
                .as_ref()
                .map(|failure| failure_text(failure, strings))
                .unwrap_or_default(),
            label: label.to_owned(),
            state: status.state,
            progress: status.progress,
            remaining: remaining_time(status.state, status.progress, elapsed),
            cancel_enabled: status.cancelable,
        }
    }
}

/// `~h:mm:ss` left, assuming constant speed; empty during the first ten
/// seconds. FFmpeg progress can exceed 1, which gives a negative time.
pub fn remaining_time(state: JobState, progress: f32, elapsed: Option<Duration>) -> String {
    let Some(elapsed) = elapsed else {
        return String::new();
    };
    // `partial_cmp` keeps a NaN progress on the estimating side, as in .NET.
    if progress <= 0.0 || state != JobState::InProgress || elapsed.as_secs_f64() < 10.0 {
        return String::new();
    }
    let progress = f64::from(progress);
    let seconds = ((1.0 - progress) * elapsed.as_secs_f64() / progress).floor();
    if !seconds.is_finite() {
        return String::new();
    }
    format!("~{}", time_span(seconds as i64))
}

/// .NET `TimeSpan.ToString("g")` for whole seconds.
fn time_span(total: i64) -> String {
    let sign = if total < 0 { "-" } else { "" };
    let total = total.unsigned_abs();
    let (days, hours) = (total / 86_400, total / 3600 % 24);
    let (minutes, seconds) = (total / 60 % 60, total % 60);
    if days > 0 {
        format!("{sign}{days}:{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{sign}{hours}:{minutes:02}:{seconds:02}")
    }
}

/// The colour of the taskbar indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Indicator {
    #[default]
    None,
    Normal,
    Error,
}

/// The first failed or running job in list order decides the colour; the value
/// is the mean progress of all jobs.
pub fn taskbar<'a>(jobs: impl IntoIterator<Item = (JobState, f32)> + 'a) -> (Indicator, f32) {
    let mut indicator = None;
    let (mut sum, mut count) = (0.0_f32, 0_u16);
    for (state, progress) in jobs {
        if indicator.is_none() {
            indicator = match state {
                JobState::Failed => Some(Indicator::Error),
                JobState::InProgress => Some(Indicator::Normal),
                _ => None,
            };
        }
        sum += progress;
        count = count.saturating_add(1);
    }
    let value = if count > 0 {
        (sum / f32::from(count)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (indicator.unwrap_or_default(), value)
}

/// What the countdown does next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CountdownStep {
    /// Show the message for this many seconds, then call
    /// [`Countdown::tick`] in one second.
    Wait(f32),
    /// Show the last message and exit.
    Exit(f32),
}

/// The delay between the last successful job and the exit.
#[derive(Debug, Clone, Copy)]
pub struct Countdown {
    remaining: f32,
}

impl Countdown {
    pub fn start(seconds: f32) -> (Self, CountdownStep) {
        let countdown = Self { remaining: seconds };
        (countdown, countdown.step())
    }

    pub fn tick(&mut self) -> CountdownStep {
        self.remaining -= 1.0;
        self.step()
    }

    fn step(&self) -> CountdownStep {
        if self.remaining > 0.0 {
            CountdownStep::Wait(self.remaining)
        } else {
            CountdownStep::Exit(self.remaining)
        }
    }
}

#[cfg(test)]
mod tests {
    use fc_engine::JobStage;

    use super::*;

    fn status(state: JobState) -> JobStatus {
        JobStatus {
            state,
            stage: JobStage::InQueue,
            progress: 0.0,
            input_path: "C:\\a.wav".into(),
            output_path: "C:\\a.mp3".into(),
            failure: None,
            cancelable: false,
            started_at: None,
            holds_cd_drive: false,
        }
    }

    #[test]
    fn drain_delivers_what_arrives_while_running_and_what_is_left() {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(1).expect("open");
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            send.send(2).expect("open");
            std::thread::sleep(Duration::from_millis(120));
            send.send(3).expect("open");
            // Kept open, as the job listeners keep theirs.
            send
        });
        let mut seen = Vec::new();
        drain(&receive, || !worker.is_finished(), |value| seen.push(value));
        assert_eq!(seen, [1, 2, 3]);
        drop(worker.join());
    }

    #[test]
    fn rows_are_localised() {
        let french = Strings::for_culture("fr-FR");
        let mut failed = status(JobState::Failed);
        failed.stage = JobStage::Done;
        failed.failure = Some(JobFailure::CdDriveUnreadable('E'));
        let row = Row::new(&failed, &french, Instant::now());
        assert_eq!(row.label, "Réussi");
        assert!(row.error.contains('E') && !row.error.contains("{0}"));

        failed.failure = Some(JobFailure::Ffmpeg("x: Invalid data".into()));
        let row = Row::new(&failed, &french, Instant::now());
        assert_eq!(row.error, "x: Invalid data");
    }

    #[test]
    fn the_estimate_needs_ten_seconds_and_progress() {
        let at = |seconds| Some(Duration::from_secs(seconds));
        let running = JobState::InProgress;
        assert_eq!(remaining_time(running, 0.5, at(9)), "");
        assert_eq!(remaining_time(running, 0.0, at(60)), "");
        assert_eq!(remaining_time(JobState::Done, 0.5, at(60)), "");
        assert_eq!(remaining_time(running, 0.5, None), "");
        assert_eq!(remaining_time(running, 0.25, at(20)), "~0:01:00");
        assert_eq!(remaining_time(running, 0.001, at(100)), "~1:3:44:59");
        assert_eq!(remaining_time(running, 1.1, at(110)), "~-0:00:11");
    }

    #[test]
    fn the_first_failed_or_running_job_colours_the_taskbar() {
        use JobState::{Done, Failed, InProgress, Ready};
        assert_eq!(
            taskbar([(Done, 1.0), (InProgress, 0.5), (Failed, 0.0)]),
            (Indicator::Normal, 0.5)
        );
        assert_eq!(
            taskbar([(Failed, 0.0), (InProgress, 0.5)]).0,
            Indicator::Error
        );
        assert_eq!(taskbar([(Done, 1.0), (Ready, 0.0)]).0, Indicator::None);
        assert_eq!(taskbar([]), (Indicator::None, 0.0));
    }

    #[test]
    fn the_countdown_steps_once_a_second() {
        let (mut countdown, step) = Countdown::start(2.5);
        assert_eq!(step, CountdownStep::Wait(2.5));
        assert_eq!(countdown.tick(), CountdownStep::Wait(1.5));
        assert_eq!(countdown.tick(), CountdownStep::Wait(0.5));
        assert_eq!(countdown.tick(), CountdownStep::Exit(-0.5));
        assert_eq!(Countdown::start(0.0).1, CountdownStep::Exit(0.0));
    }
}
