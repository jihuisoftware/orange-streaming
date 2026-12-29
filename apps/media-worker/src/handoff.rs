//! A room-local gate shared by controller commands and the host audio clock.
//! Never hold it over rendering, encoding, network I/O, or voice synthesis.
use crate::monitor;
use serde_json::{Value, json};
use std::{
    sync::{Mutex, MutexGuard},
    time::Instant,
};

#[derive(Default)]
pub struct Handoff(Mutex<State>);

#[derive(Default)]
pub struct State {
    revision: u64,
    human: bool,
    requested: Option<Instant>,
    applied: Option<(u64, u64)>,
}

impl Handoff {
    // Fence off delayed voice commands without changing who is in control.
    pub fn invalidate(&self) {
        let mut s = self.0.lock().unwrap();
        s.revision = s.revision.saturating_add(1);
    }
    pub fn change(
        &self,
        expected: u64,
        human: bool,
        apply: impl FnOnce(),
    ) -> Result<u64, &'static str> {
        let mut s = self.0.lock().unwrap();
        if s.revision != expected {
            return if expected.checked_add(1) == Some(s.revision) && s.human == human {
                Ok(s.revision)
            } else {
                Err("handoff changed")
            };
        }
        if s.human == human {
            return Ok(s.revision);
        }
        if s.requested.is_some() {
            return Err("handoff pending");
        }
        s.revision = s.revision.checked_add(1).ok_or("handoff changed")?;
        s.requested = Some(Instant::now());
        s.human = human;
        s.applied = None;
        apply();
        Ok(s.revision)
    }
    /// Keep the audio clock out until the selected script cursor and the
    /// presenter role agree. Failed preparation never releases the operator.
    pub fn script_return(
        &self,
        expected: u64,
        play: bool,
        apply: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<u64, &'static str> {
        let mut s = self.0.lock().unwrap();
        if s.revision != expected || !s.human {
            return Err("handoff changed");
        }
        if s.requested.is_some() {
            return Err("handoff pending");
        }
        let next = expected
            .checked_add(u64::from(play))
            .ok_or("handoff changed")?;
        apply()?;
        if play {
            s.revision = next;
            s.human = false;
            s.applied = None;
            s.requested = Some(Instant::now());
        }
        Ok(next)
    }

    pub fn role_command(&self, revision: u64) -> Result<MutexGuard<'_, State>, &'static str> {
        let s = self.0.lock().unwrap();
        if s.human {
            return Err("human in control");
        }
        if s.requested.is_some() {
            return Err("handoff pending");
        }
        if s.revision != revision {
            return Err("handoff changed");
        }
        Ok(s)
    }
    pub fn frame<T>(&self, produce: impl FnOnce(bool) -> T) -> (u64, T) {
        let s = self.0.lock().unwrap();
        (s.revision, produce(s.human))
    }
    // A previously issued frame could still be in an encoder. Only acknowledge
    // after the block made with the requested revision has reached all outputs.
    fn acknowledge(&self, revision: u64, sample: u64) -> Option<Value> {
        let mut s = self.0.lock().unwrap();
        if revision != s.revision {
            return None;
        }
        let ms = s.requested.take()?.elapsed().as_millis() as u64;
        s.applied = Some((sample, ms));
        Some(json!({"handoff_event":{"human":s.human,"revision":revision,
            "sample_48k":sample,"elapsed_ms":ms}}))
    }
    pub fn encoded(&self, revision: u64, sample: u64) {
        if let Some(event) = self.acknowledge(revision, sample) {
            monitor::report(event);
        }
    }
    pub fn snapshot(&self) -> Value {
        let s = self.0.lock().unwrap();
        json!({"human":s.human,"revision":s.revision,"pending":s.requested.is_some(),
            "sample_48k":s.applied.map(|a|a.0),"elapsed_ms":s.applied.map(|a|a.1)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_return_waits_for_takeover_and_rejects_stale_or_failed_attempts() {
        let gate = Handoff::default();
        assert!(gate.script_return(0, true, || panic!()).is_err());
        gate.change(0, true, || {}).unwrap();
        assert!(gate.script_return(1, false, || panic!()).is_err());
        gate.acknowledge(1, 1920).unwrap();
        let held = gate.snapshot();
        assert_eq!(gate.script_return(1, false, || Ok(())), Ok(1));
        assert!(gate.script_return(1, true, || Err("not ready")).is_err());
        assert_eq!(gate.snapshot(), held);
        gate.invalidate();
        assert!(gate.script_return(1, true, || panic!()).is_err());
        assert_eq!(gate.script_return(2, true, || Ok(())), Ok(3));
        assert!(gate.script_return(2, true, || panic!()).is_err());
        assert!(gate.role_command(3).is_err());
        assert!(gate.acknowledge(2, 3840).is_none());
        assert!(gate.acknowledge(3, 5760).is_some());
        assert!(gate.role_command(3).is_ok());
    }

    #[test]
    fn only_a_newly_published_frame_can_confirm_handoff_and_old_commands_stay_fenced() {
        let gate = Handoff::default();
        let (old, blocked) = gate.frame(|h| h);
        assert!(!blocked);
        assert_eq!(gate.change(0, true, || {}), Ok(1));
        assert_eq!(gate.change(0, true, || panic!()), Ok(1));
        assert!(gate.acknowledge(old, 0).is_none());
        assert_eq!(gate.change(1, false, || panic!()), Err("handoff pending"));
        assert!(gate.role_command(1).is_err());
        let (rev, blocked) = gate.frame(|h| h);
        assert!(blocked);
        assert_eq!(
            gate.acknowledge(rev, 1920).unwrap()["handoff_event"]["human"],
            true
        );
        assert!(gate.acknowledge(rev, 3840).is_none());
        assert_eq!(gate.snapshot()["sample_48k"], 1920);
        assert_eq!(gate.change(1, false, || {}), Ok(2));
        assert!(gate.role_command(2).is_err());
        assert!(gate.acknowledge(2, 5760).is_some());
        assert_eq!(gate.change(0, true, || panic!()), Err("handoff changed"));
        assert!(gate.role_command(0).is_err());
        assert!(gate.role_command(2).is_ok());
    }
}
