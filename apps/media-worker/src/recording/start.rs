//! One countdown or approved local time window per session. Arming does not create a job,
//! buffer pre-roll or touch storage. The writer does the final disk checks.
use super::{Fault, Issue, Recorder, Recording, window::Clocks};
use orange_program::end_timer::{
    MAX_SECONDS,
    start::{Action, Edit, Event, Skip, Status, Windows},
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const CHANGED: &str = "recording start changed";

struct Plan {
    when: When,
    after_run: u64,
    recording: Recording,
    canonical: PathBuf,
}

enum When {
    After(Instant),
    Window(Clocks),
}

impl When {
    fn wake(&self) -> Instant {
        match self {
            Self::After(t) => *t,
            Self::Window(c) => c.wake(),
        }
    }
    fn remaining_ms(&self) -> u64 {
        match self {
            Self::After(t) => t.saturating_duration_since(Instant::now()).as_millis() as u64,
            Self::Window(c) => c.remaining_ms(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    revision: u64,
    plan: Option<Plan>,
    pub(super) skipped: Option<Skip>,
    pub(super) declined: bool,
}
impl State {
    pub(super) fn armed(&self) -> bool {
        self.plan.is_some()
    }
}

pub(super) fn check_folder(spec: &Recording, approved: &Path) -> Result<(), Issue> {
    if spec.directory.canonicalize().ok().as_deref() != Some(approved) || !approved.is_dir() {
        return Err(Fault::Directory.into());
    }
    spec.check_space(orange_sessions::storage::available(approved))?;
    Ok(())
}

impl Recorder {
    fn report_start(&self, revision: u64, action: Action) {
        if let Some(history) = &self.history {
            let event = Event {
                revision,
                elapsed_ms: history.elapsed_ms(),
                action,
            };
            history.observe(&serde_json::json!({"recording_start_event":event}));
        }
    }

    #[cfg(test)]
    pub fn start_status(&self) -> Status {
        self.start_snapshot().0
    }

    pub fn start_snapshot(&self) -> (Status, Windows) {
        let state = self.scheduled_start.lock().unwrap();
        let status = Status {
            revision: state.revision,
            remaining_ms: state.plan.as_ref().map(|p| p.when.remaining_ms()),
            target: state.plan.as_ref().map(|p| (&p.recording).into()),
            declined: state.declined,
        };
        let pending = state.plan.as_ref().and_then(|p| match &p.when {
            When::Window(clocks) => Some(clocks.stop.window),
            When::After(_) => None,
        });
        (
            status,
            Windows {
                revision: state.revision,
                pending,
                skipped: state.skipped,
            },
        )
    }

    // All changes and immediate starts take the schedule lock before job.
    pub fn edit_start(&self, edit: Edit) -> Result<u64, &'static str> {
        let mut state = self.scheduled_start.lock().unwrap();
        let revision = state.revision.checked_add(1).ok_or(CHANGED)?;
        let (expected, plan, action) = match edit {
            Edit::Arm {
                expected,
                after_run,
                seconds,
                recording,
                canonical,
            } => {
                if !(1..=MAX_SECONDS).contains(&seconds) {
                    return Err(CHANGED);
                }
                let when = When::After(Instant::now() + Duration::from_secs(seconds.into()));
                (
                    expected,
                    Some(Plan {
                        when,
                        after_run,
                        recording,
                        canonical,
                    }),
                    Action::Armed { seconds },
                )
            }
            Edit::Window {
                expected,
                after_run,
                window,
                recording,
                canonical,
            } => {
                let when = When::Window(Clocks::arm(window, revision)?);
                (
                    expected,
                    Some(Plan {
                        when,
                        after_run,
                        recording,
                        canonical,
                    }),
                    Action::WindowArmed { window },
                )
            }
            Edit::Cancel { expected } => (expected, None, Action::Cancelled),
        };
        if expected != state.revision || plan.is_some() == state.armed() {
            return Err(CHANGED);
        }
        if let Some(p) = &plan {
            if !p.canonical.is_absolute() || p.canonical.as_os_str().len() > 4096 {
                return Err(CHANGED);
            }
            let job = self.job.lock().unwrap();
            Self::check(job.as_ref(), Some(p.after_run))?;
            if job.as_ref().is_some_and(|j| !j.thread.is_finished())
                || self
                    .retiring
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|j| !j.thread.is_finished())
                || self.clean_failed.load(Ordering::Acquire)
            {
                return Err("recording busy");
            }
        }
        state.plan = plan;
        state.skipped = None;
        state.revision = revision;
        state.declined = false;
        self.report_start(revision, action);
        self.start_changed.notify_one();
        Ok(revision)
    }

    pub fn end_start(&self) {
        let mut state = self.scheduled_start.lock().unwrap();
        if state.plan.take().is_some() {
            self.report_start(state.revision, Action::Ended);
            self.start_changed.notify_one();
        }
    }

    /// A wakeup does not authorize a start. Always recheck a cancellation
    /// or replacement which raced the previous timer.
    pub async fn wait_for_start(&self) {
        loop {
            let until = self
                .scheduled_start
                .lock()
                .unwrap()
                .plan
                .as_ref()
                .map(|p| p.when.wake());
            match until {
                None => self.start_changed.notified().await,
                Some(end) if Instant::now() >= end => return,
                Some(end) => tokio::select! {
                    _ = self.start_changed.notified() => {},
                    _ = tokio::time::sleep_until(end.into()) => {},
                },
            }
        }
    }

    pub fn start_due(&self) {
        let mut state = self.scheduled_start.lock().unwrap();
        let Some(plan) = state.plan.as_ref() else {
            return;
        };
        let action = match &plan.when {
            When::After(t) if Instant::now() < *t => return,
            When::After(_) => Action::Triggered,
            When::Window(c) => match c.start() {
                Ok(None) => return,
                Ok(Some(observed_ms)) => Action::WindowStarted {
                    window: c.stop.window,
                    observed_ms,
                },
                Err(reason) => {
                    state.plan = None;
                    state.skipped = Some(reason);
                    self.report_start(state.revision, Action::WindowSkipped { reason });
                    return;
                }
            },
        };
        let plan = state.plan.take().unwrap();
        let cutoff = match plan.when {
            When::After(_) => None,
            When::Window(c) => Some(c.stop),
        };
        state.declined = self
            .start_inner(
                plan.recording,
                Some(plan.after_run),
                Some(plan.canonical),
                cutoff,
            )
            .is_err();
        self.report_start(
            state.revision,
            if state.declined {
                Action::Declined
            } else {
                action
            },
        );
        self.timer_changed.notify_one();
    }
}
