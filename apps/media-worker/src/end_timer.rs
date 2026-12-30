//! A single worker-owned, monotonic deadline survives controller loss.
//! An update wakes the waiter even if it previously had no deadline.
use orange_program::end_timer::{Action, Change, Edit, Event, MAX_SECONDS, Status};
use serde_json::json;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Default)]
pub(crate) struct State {
    revision: u64,
    until: Option<Instant>,
}
impl State {
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.until
    }
    pub(crate) fn edit(&mut self, edit: Edit, now: Instant) -> Result<(), &'static str> {
        if edit.expected != self.revision || self.until.is_some_and(|end| now >= end) {
            return Err("end timer changed");
        }
        let until = match edit.change {
            Change::Arm { seconds } if (1..=MAX_SECONDS).contains(&seconds) => {
                Some(now + Duration::from_secs(seconds.into()))
            }
            Change::Arm { .. } => return Err("invalid end timer"),
            Change::Cancel if self.until.is_some() => None,
            Change::Cancel => return Err("end timer changed"),
        };
        self.revision = self.revision.checked_add(1).ok_or("end timer changed")?;
        self.until = until;
        Ok(())
    }

    pub(crate) fn snapshot(&self, now: Instant) -> Status {
        Status {
            revision: self.revision,
            remaining_ms: self.until.map(|end| {
                end.saturating_duration_since(now)
                    .as_nanos()
                    .div_ceil(1_000_000) as u64
            }),
        }
    }
}

pub struct Timer {
    state: Mutex<State>,
    changed: Notify,
    history: orange_sessions::Reporter,
}

impl Timer {
    pub fn new(history: orange_sessions::Reporter, seconds: Option<u32>) -> Self {
        let timer = Self {
            state: Mutex::default(),
            changed: Notify::new(),
            history,
        };
        if let Some(seconds) = seconds {
            timer
                .edit(Edit {
                    expected: 0,
                    change: Change::Arm { seconds },
                })
                .expect("validated launch timer");
        }
        timer
    }
    pub fn edit(&self, edit: Edit) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        state.edit(edit, Instant::now())?;
        let operation = match edit.change {
            Change::Arm { seconds } => Action::Armed { seconds },
            Change::Cancel => Action::Cancelled,
        };
        self.report(state.revision, operation);
        self.changed.notify_one();
        Ok(state.revision)
    }
    fn report(&self, revision: u64, action: Action) {
        let event = Event {
            revision,
            elapsed_ms: self.history.elapsed_ms(),
            action,
        };
        self.history.observe(&json!({"end_timer_event":event}));
    }
    pub fn snapshot(&self) -> Status {
        self.state.lock().unwrap().snapshot(Instant::now())
    }
    pub async fn wait(timer: Option<&Self>) {
        let Some(timer) = timer else {
            return std::future::pending().await;
        };
        loop {
            let until = {
                let state = timer.state.lock().unwrap();
                if state.until.is_some_and(|end| Instant::now() >= end) {
                    timer.report(state.revision, Action::Elapsed);
                    return;
                }
                state.until
            };
            match until {
                None => timer.changed.notified().await,
                Some(end) => tokio::select! {
                    _=tokio::time::sleep_until(end.into())=>{},
                    _=timer.changed.notified()=>{},
                },
            }
            // A sleep and an edit may become ready together. Re-read the
            // latest revision under the same lock before deciding to stop.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn arm(expected: u64, seconds: u32) -> Edit {
        Edit {
            expected,
            change: Change::Arm { seconds },
        }
    }
    #[test]
    fn edits_use_the_latest_revision_and_cannot_revive_an_expired_timer() {
        let start = Instant::now();
        let mut s = State::default();
        let cancel = Edit {
            expected: 0,
            change: Change::Cancel,
        };
        assert!(s.edit(cancel, start).is_err());
        for n in [0, MAX_SECONDS + 1, u32::MAX] {
            assert!(s.edit(arm(0, n), start).is_err());
        }
        assert_eq!(
            s.snapshot(start),
            Status {
                revision: 0,
                remaining_ms: None
            }
        );
        s.edit(arm(0, 20), start).unwrap();
        let t = start + Duration::from_secs(5);
        assert_eq!(s.snapshot(t).remaining_ms, Some(15000));
        assert!(s.edit(arm(0, 20), t).is_err());
        assert!(s.edit(cancel, t).is_err());
        s.edit(arm(1, 30), t).unwrap();
        let past_first = start + Duration::from_secs(21);
        assert_eq!(s.snapshot(past_first).remaining_ms, Some(14000));
        s.edit(
            Edit {
                expected: 2,
                ..cancel
            },
            past_first,
        )
        .unwrap();
        assert_eq!(
            s.snapshot(start + Duration::from_secs(40)).remaining_ms,
            None
        );
        s.edit(arm(3, 1), start + Duration::from_secs(50)).unwrap();
        let deadline = start + Duration::from_secs(51);
        assert_eq!(
            s.snapshot(deadline - Duration::from_nanos(1)).remaining_ms,
            Some(1)
        );
        assert!(
            s.edit(
                Edit {
                    expected: 4,
                    ..cancel
                },
                deadline
            )
            .is_err()
        );
        assert!(s.edit(arm(4, MAX_SECONDS), deadline).is_err());
        assert_eq!(
            s.snapshot(deadline),
            Status {
                revision: 4,
                remaining_ms: Some(0)
            }
        );
    }
}
