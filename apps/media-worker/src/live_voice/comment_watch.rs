//! A local answer may only continue while its selecting desk keeps
//! observing the original source. Timestamps are from the worker clock.
use super::{Selection, State, Voice, monitor};
use serde_json::{Value, json};

const LIMIT_MS: u64 = 5000;
const STALE: &str = "comment watch expired";

fn now() -> u64 {
    monitor::origin().elapsed().as_millis() as u64
}

#[derive(Clone, Copy)]
pub(super) struct Lease {
    issued: u64,
}
impl Lease {
    pub(super) fn start(issued: u64) -> Result<Self, &'static str> {
        let lease = Self { issued };
        if lease.remaining(now()).is_none() {
            return Err(STALE);
        }
        Ok(lease)
    }
    fn remaining(self, at: u64) -> Option<u64> {
        let age = at.checked_sub(self.issued)?;
        (age < LIMIT_MS).then(|| LIMIT_MS - age)
    }
    pub(super) fn expired(self) -> bool {
        self.remaining(now()).is_none()
    }
    fn renew(&mut self, issued: u64, at: u64) -> bool {
        if self.remaining(at).is_none() || issued <= self.issued || issued > at {
            return false;
        }
        self.issued = issued;
        true
    }
}

#[derive(serde::Serialize)]
pub(super) struct Stop {
    number: u64,
    target: u8,
    turn: u64,
    reason: &'static str,
    sample_48k: Option<u64>,
    stop_us: Option<u64>,
    had_audio: Option<bool>,
}
impl Stop {
    pub(super) fn new(tag: Selection, turn: u64) -> Self {
        Self {
            number: tag.number,
            target: tag.target,
            turn,
            reason: "interrupted",
            sample_48k: None,
            stop_us: None,
            had_audio: None,
        }
    }
    pub(super) fn confirm(&mut self, event: &Value) {
        if self.sample_48k.is_none() {
            self.sample_48k = event["sample_48k"].as_u64();
            self.stop_us = event["stop_us"].as_u64();
            self.had_audio = event["had_audio"].as_bool();
        }
    }
}
impl State {
    pub(super) fn comment_reason(&mut self, reason: &'static str) {
        if let Some(stop) = &mut self.comment_stop
            && stop.sample_48k.is_none()
        {
            stop.reason = reason;
        }
    }
    fn renew_comment(&mut self, key: &str, id: u64, number: u64, issued: u64, at: u64) -> bool {
        if !self
            .turn
            .as_ref()
            .is_some_and(|t| t.id == id && t.comment.is_some_and(|tag| tag.number == number))
            || !self
                .accepted
                .iter()
                .any(|(request, generation, _)| *generation == id && request == key)
        {
            return false;
        }
        self.watch.as_mut().is_some_and(|w| w.renew(issued, at))
    }
}
impl Voice {
    pub fn renew_comment(&self, key: &str, id: u64, number: u64, issued: u64) -> bool {
        let mut s = self.state.lock().expect("live voice");
        s.renew_comment(key, id, number, issued, now())
    }
    pub fn comment_watch(&self) -> Value {
        let s = self.state.lock().expect("live voice");
        let at = now();
        let active = s.watch.zip(s.turn.as_ref()).and_then(|(lease, turn)| {
            let tag = turn.comment?;
            Some(
                json!({"number":tag.number,"target":tag.target,"generation":turn.id,
                "remaining_ms":lease.remaining(at).unwrap_or(0)}),
            )
        });
        json!({"version":1,"now_ms":at,"last":s.last_selection,"active":active,"stop":s.comment_stop})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stale_snapshot_cannot_prolong_or_revive_an_answer() {
        let mut lease = Lease { issued: 500 };
        assert_eq!(lease.remaining(499), None);
        assert_eq!(lease.remaining(5499), Some(1));
        assert!(!lease.renew(500, 5400));
        assert!(!lease.renew(5401, 5400));
        assert!(lease.renew(3000, 5400));
        assert_eq!(lease.remaining(5400), Some(2600));
        assert!(!lease.renew(7999, 8000));
        assert_eq!(lease.remaining(8000), None);
    }
}
