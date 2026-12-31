//! The recording deadline belongs to one job. Expiry, edits and stopping
//! the writer are serialized by the same lock as admitting its last frame.
use super::{Job, Recorder};
use orange_program::end_timer::{Action, Change, Event, RecordingEdit, RecordingEvent};
use serde_json::json;
use std::time::Instant;

const CHANGED: &str = "recording timer changed";

impl Job {
    fn report_timer(&self, action: Action) {
        if let (Some((run, _)), Some(history)) = (&self.shared.run, &self.shared.history) {
            let event = RecordingEvent {
                run: *run,
                timer: Event {
                    revision: self.stop_timer.snapshot(Instant::now()).revision,
                    elapsed_ms: history.elapsed_ms(),
                    action,
                },
            };
            history.observe(&json!({"recording_timer_event":event}));
        }
    }

    fn active_for_timer(&self) -> bool {
        self.tx.is_some()
            && !self.thread.is_finished()
            && self.shared.progress.lock().unwrap().failure.is_none()
    }

    pub(super) fn stop_recording(&mut self) {
        self.cancel_wait();
        self.finish_audio();
        self.replay.disable();
        self.tx = None;
    }

    pub(super) fn stop_if_due(&mut self) -> bool {
        if let Some(reason) = self.cutoff.as_ref().and_then(|c| c.due())
            && self.active_for_timer()
        {
            self.close_window(reason);
            self.timer_elapsed = reason == orange_program::end_timer::start::Close::Deadline;
            self.stop_recording();
            return true;
        }
        if self
            .stop_timer
            .deadline()
            .is_some_and(|end| Instant::now() >= end)
            && self.active_for_timer()
        {
            self.report_timer(Action::Elapsed);
            self.timer_elapsed = true;
            self.stop_recording();
            return true;
        }
        false
    }
}

impl Recorder {
    pub fn set_timer(&self, edit: RecordingEdit) -> Result<u64, &'static str> {
        let mut guard = self.job.lock().unwrap();
        Self::check(guard.as_ref(), Some(edit.run))?;
        let job = guard
            .as_mut()
            .filter(|j| j.active_for_timer() && j.cutoff.is_none())
            .ok_or(CHANGED)?;
        job.stop_timer
            .edit(edit.timer, Instant::now())
            .map_err(|_| CHANGED)?;
        job.report_timer(match edit.timer.change {
            Change::Arm { seconds } => Action::Armed { seconds },
            Change::Cancel => Action::Cancelled,
        });
        self.timer_changed.notify_one();
        Ok(job.stop_timer.snapshot(Instant::now()).revision)
    }

    // This future also runs for paused recorders and idle external inputs.
    // A notification is only a wakeup. Always inspect the current job again
    // after an edit, timeout, controller reconnect or recording restart.
    pub async fn wait_for_timer(&self) {
        loop {
            let until = {
                let mut guard = self.job.lock().unwrap();
                match guard.as_mut() {
                    Some(job) => {
                        if job.stop_if_due() {
                            return;
                        }
                        job.cutoff
                            .as_ref()
                            .map(|c| c.wake())
                            .or_else(|| job.stop_timer.deadline())
                            .filter(|_| job.active_for_timer())
                    }
                    None => None,
                }
            };
            match until {
                None => self.timer_changed.notified().await,
                Some(end) => tokio::select! {
                    _=self.timer_changed.notified()=>{},
                    _=tokio::time::sleep_until(end.into())=>{},
                },
            }
        }
    }
}
