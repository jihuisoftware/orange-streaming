//! One monotonic start deadline per session. Arming does not create a job,
//! buffer pre-roll or touch storage. The writer does the final disk checks.
use super::{Fault, Issue, Recorder, Recording};
use orange_program::end_timer::{
    MAX_SECONDS,
    start::{Action, Edit, Event, Status},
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
    when: Instant,
    after_run: u64,
    recording: Recording,
    canonical: PathBuf,
}

#[derive(Default)]
pub(super) struct State {
    revision: u64,
    plan: Option<Plan>,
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

    pub fn start_status(&self) -> Status {
        let state = self.scheduled_start.lock().unwrap();
        Status {
            revision: state.revision,
            remaining_ms: state
                .plan
                .as_ref()
                .map(|p| p.when.saturating_duration_since(Instant::now()).as_millis() as u64),
            target: state.plan.as_ref().map(|p| (&p.recording).into()),
            declined: state.declined,
        }
    }

    // All changes and immediate starts take the schedule lock before job.
    pub fn edit_start(&self, edit: Edit) -> Result<u64, &'static str> {
        let mut state = self.scheduled_start.lock().unwrap();
        let revision = state.revision.checked_add(1).ok_or(CHANGED)?;
        let action = match edit {
            Edit::Arm {
                expected,
                after_run,
                seconds,
                recording,
                canonical,
            } => {
                if expected != state.revision
                    || state.armed()
                    || !(1..=MAX_SECONDS).contains(&seconds)
                    || !canonical.is_absolute()
                    || canonical.as_os_str().len() > 4096
                {
                    return Err(CHANGED);
                }
                let job = self.job.lock().unwrap();
                Self::check(job.as_ref(), Some(after_run))?;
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
                state.plan = Some(Plan {
                    when: Instant::now() + Duration::from_secs(seconds.into()),
                    after_run,
                    recording,
                    canonical,
                });
                Action::Armed { seconds }
            }
            Edit::Cancel { expected } => {
                if expected != state.revision || !state.armed() {
                    return Err(CHANGED);
                }
                state.plan = None;
                Action::Cancelled
            }
        };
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
                .map(|p| p.when);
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
        if state.plan.as_ref().is_none_or(|p| Instant::now() < p.when) {
            return;
        }
        let plan = state.plan.take().unwrap();
        state.declined = self
            .start_inner(plan.recording, Some(plan.after_run), Some(plan.canonical))
            .is_err();
        self.report_start(
            state.revision,
            if state.declined {
                Action::Declined
            } else {
                Action::Triggered
            },
        );
    }
}
