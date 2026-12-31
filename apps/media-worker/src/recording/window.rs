//! The two approved endpoints share a clock baseline. The closing boundary
//! follows the recording run, even when paused or starved of keyframes.
use super::Job;
use crate::scenes::Deadline;
use orange_program::{
    end_timer::start::{Action, Close, Event, Skip, Window},
    scene::automation::Phase,
};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const CHECK: Duration = Duration::from_millis(100);

pub(super) struct Clocks {
    begin: Deadline,
    pub stop: Cutoff,
}

pub(super) struct Cutoff {
    pub window: Window,
    revision: u64,
    end: Deadline,
    limit: Instant,
}

impl Clocks {
    #[cfg(test)]
    pub(super) fn expire_start(&mut self) {
        self.begin.expire();
    }
    pub fn arm(window: Window, revision: u64) -> Result<Self, &'static str> {
        let invalid = "invalid recording window";
        if !window.valid() {
            return Err(invalid);
        }
        let begin = Deadline::arm(window.start)
            .map_err(|_| invalid)?
            .ok_or(invalid)?;
        let limit_from = Instant::now();
        let (end, now) = begin
            .retarget(window.start, window.end)
            .map_err(|_| invalid)?;
        let limit =
            limit_from + Duration::from_millis(window.end.target_ms().ok_or(invalid)? - now);
        Ok(Self {
            begin,
            stop: Cutoff {
                window,
                revision,
                end,
                limit,
            },
        })
    }
    pub fn start(&self) -> Result<Option<u64>, Skip> {
        match self.begin.poll() {
            Err(Phase::ClockChanged) => Err(Skip::ClockChanged),
            Err(_) => Err(Skip::Missed),
            _ if self.stop.due().is_some() => Err(Skip::Missed),
            Ok((observed, true)) if self.stop.window.admits(observed) => Ok(Some(observed)),
            Ok((_, true)) => Err(Skip::Missed),
            Ok((_, false)) => Ok(None),
        }
    }
    pub fn remaining_ms(&self) -> u64 {
        self.begin.remaining()
    }
    pub fn wake(&self) -> Instant {
        let delay = if self.start() == Ok(None) {
            Duration::from_millis(self.remaining_ms()).min(CHECK)
        } else {
            Duration::ZERO
        };
        Instant::now() + delay
    }
}

impl Cutoff {
    pub fn remaining_ms(&self) -> u64 {
        self.end.remaining().min(
            self.limit
                .saturating_duration_since(Instant::now())
                .as_millis() as u64,
        )
    }
    pub fn wake(&self) -> Instant {
        Instant::now() + Duration::from_millis(self.remaining_ms()).min(CHECK)
    }
    pub fn due(&self) -> Option<Close> {
        match self.end.poll() {
            Ok((_, true)) => Some(Close::Deadline),
            Err(_) => Some(Close::ClockGuard),
            Ok((_, false)) => (Instant::now() >= self.limit).then_some(Close::Deadline),
        }
    }
}

impl Job {
    pub(super) fn close_window(&mut self, reason: Close) {
        let Some(limit) = self.cutoff.take() else {
            return;
        };
        self.window_closed = Some(reason);
        if let Some((run, _)) = &self.shared.run
            && let Some(history) = &self.shared.history
        {
            let event = Event {
                revision: limit.revision,
                elapsed_ms: history.elapsed_ms(),
                action: Action::WindowClosed { run: *run, reason },
            };
            history.observe(&serde_json::json!({"recording_start_event":event}));
        }
    }
}
