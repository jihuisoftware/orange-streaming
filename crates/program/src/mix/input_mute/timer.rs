//! A temporary microphone release can only remove an existing lock.
//! The programme clock limits the audio sent, and monotonic time prevents
//! a stalled worker from restarting an expired contribution.
use super::{Controller, Edit, Event, Input, Locks, Outcome, Permit};
use serde::{Deserialize, Serialize};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

pub const DURATIONS: [u8; 4] = [5, 15, 30, 60];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub instance: u64,
    pub reconnects: u64,
    #[serde(default, skip_serializing_if = "no_breaks")]
    pub signal_breaks: u64,
}
fn no_breaks(n: &u64) -> bool {
    *n == 0
}
impl Capture {
    pub fn current(status: &serde_json::Value) -> Option<Self> {
        if status["active"] != true {
            return None;
        }
        Some(Self {
            instance: status["instance"].as_u64()?,
            reconnects: status["reconnects"].as_u64()?,
            signal_breaks: match status.get("signal_breaks") {
                Some(n) => n.as_u64()?,
                None => 0,
            },
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TimedMicrophone {
    pub seconds: u8,
    pub capture: Capture,
    pub revision: u64,
    pub mix: u64,
    pub gate: u64,
    pub through_48k: u64,
}
impl TimedMicrophone {
    pub(super) fn release(self) -> Edit {
        Edit::Release {
            input: Input::Microphone,
            revision: self.revision,
            mix: self.mix,
            gate: self.gate,
            through_48k: self.through_48k,
        }
    }
}

pub(super) struct Window {
    accepted: TimedMicrophone,
    until: u64,
    deadline: Instant,
}
impl Window {
    fn new(t: TimedMicrophone, span: &Range<u64>, now: Instant) -> Option<Self> {
        let seconds = u64::from(t.seconds);
        let until = span.start.checked_add(seconds * 48000)?;
        let deadline = now.checked_add(Duration::from_secs(seconds))?;
        (span.start < span.end && span.end <= until).then_some(Self {
            accepted: t,
            until,
            deadline,
        })
    }
}

pub fn routed(levels: &super::Levels) -> bool {
    let r = &levels.routes;
    !levels.mute_all
        && levels.microphone.gain() > 0
        && (r.stream.microphone || r.recording.microphone || r.monitor.microphone)
}

impl Controller {
    pub fn needs_capture(&self) -> bool {
        self.timer.is_some() || matches!(self.queued, Some(Edit::TimedMicrophone(_)))
    }
    pub fn timed_capture(&self) -> Option<Capture> {
        self.timer.as_ref().map(|t| t.accepted.capture)
    }

    pub fn remaining_ms(&self, now: Instant) -> Option<u64> {
        let t = self.timer.as_ref()?;
        let samples = t.until.saturating_sub(self.published.through_48k);
        let wall = t.deadline.saturating_duration_since(now).as_millis() as u64;
        Some(samples.div_ceil(48).min(wall))
    }

    fn stage_lock(&mut self, sample: u64, locks: Locks, input: Input, outcome: Outcome) -> Locks {
        self.applying = Some(Event {
            input,
            outcome,
            locks,
            sample_48k: sample,
            revision: self.published.revision().saturating_add(1),
        });
        locks
    }

    /// Automatic protection wins if a system release and the deadline land
    /// together. A simultaneous request for more silence must still apply.
    fn relock(&mut self, sample: u64, other: Option<Edit>) -> Locks {
        self.timer = None;
        let mut locks = self.published.locks();
        let mut input = Input::Microphone;
        if let Some(Edit::Mute { input: requested }) = other {
            input = input.union(requested);
        }
        locks.set(input, true);
        self.stage_lock(sample, locks, input, Outcome::Relocked)
    }

    /// Check again after reading PCM. If capture changed during a read, drop
    /// the whole block from every microphone send before the router sees it.
    pub fn check_capture(&mut self, sample: u64, observed: Option<Capture>) -> Option<Locks> {
        if self.timer.is_none() || self.timed_capture() == observed {
            return None;
        }
        let mute = self
            .applying
            .filter(|e| e.outcome == Outcome::Muted)
            .map(|e| Edit::Mute { input: e.input });
        Some(self.relock(sample, mute))
    }

    pub fn begin_block(
        &mut self,
        span: Range<u64>,
        permit: Option<Permit>,
        fresh: bool,
        capture: Option<Capture>,
        now: Instant,
    ) -> Locks {
        let sample = span.start;
        let queued = self.queued.take();
        if let Some(w) = &self.timer
            && (permit
                != Some(Permit {
                    mix: w.accepted.mix,
                    gate: w.accepted.gate,
                })
                || capture != Some(w.accepted.capture)
                || sample != self.published.through_48k
                || span.end <= sample
                || span.end > w.until
                || now >= w.deadline)
        {
            return self.relock(sample, queued);
        }
        let mut locks = self.published.locks();
        let Some(edit) = queued else { return locks };
        let (input, outcome) = match edit {
            Edit::Mute { input } => {
                if input != Input::System {
                    self.timer = None;
                }
                locks.set(input, true);
                (input, Outcome::Muted)
            }
            Edit::Release { input, .. } if fresh && self.matches(edit, permit) => {
                locks.set(input, false);
                (input, Outcome::Released)
            }
            Edit::Release { input, .. } => (input, Outcome::Cancelled),
            Edit::TimedMicrophone(t) => {
                if fresh
                    && self.matches(edit, permit)
                    && sample == self.published.through_48k
                    && capture == Some(t.capture)
                    && let Some(window) = Window::new(t, &span, now)
                {
                    self.timer = Some(window);
                    locks.microphone = false;
                    (Input::Microphone, Outcome::Timed { seconds: t.seconds })
                } else {
                    (Input::Microphone, Outcome::Cancelled)
                }
            }
        };
        self.stage_lock(sample, locks, input, outcome)
    }
}
