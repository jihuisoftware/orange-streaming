//! Local civil time is resolved exactly once by the desk. Only a UTC instant
//! crosses the process boundary. Worker controls check the same clock limits.
use super::{CHANGED, Phase, Trigger};
use orange_program::scene::automation::CLOCK_GRACE_MS;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub(crate) struct Deadline {
    target: u64,
    started: Instant,
    anchor: u64,
}
impl Deadline {
    pub(crate) fn arm(trigger: Trigger) -> Result<Option<Self>, &'static str> {
        let Trigger::AtTime { .. } = trigger else {
            return Ok(None);
        };
        let started = Instant::now();
        let anchor = now_ms();
        if !trigger.upcoming(anchor) {
            return Err(CHANGED);
        }
        Ok(Some(Self {
            target: trigger.target_ms().ok_or(CHANGED)?,
            started,
            anchor,
        }))
    }
    // Change only the target. Re-arming from scratch would reset the
    // monotonic baseline and conceal a wall-clock jump.
    pub(crate) fn retarget(
        &self,
        previous: Trigger,
        until: Trigger,
    ) -> Result<(Self, u64), &'static str> {
        let Ok((now, false)) = self.poll() else {
            return Err(CHANGED);
        };
        if previous.target_ms() != Some(self.target)
            || !until.upcoming(now)
            || until.target_ms() == Some(self.target)
        {
            return Err(CHANGED);
        }
        Ok((
            Self {
                target: until.target_ms().ok_or(CHANGED)?,
                started: self.started,
                anchor: self.anchor,
            },
            now,
        ))
    }

    #[cfg(test)]
    pub(crate) fn expire(&mut self) {
        self.target = 1;
    }
    pub(crate) fn remaining(&self) -> u64 {
        self.target.saturating_sub(now_ms())
    }
    pub(crate) fn poll(&self) -> Result<(u64, bool), Phase> {
        self.check(now_ms(), self.started.elapsed().as_millis() as u64)
    }
    fn check(&self, now: u64, elapsed: u64) -> Result<(u64, bool), Phase> {
        // Never replay a missed cue on wake or after an operator resets the clock.
        if now.saturating_sub(self.target) > CLOCK_GRACE_MS {
            return Err(Phase::Missed);
        }
        if self.anchor.saturating_add(elapsed).abs_diff(now) > CLOCK_GRACE_MS {
            return Err(Phase::ClockChanged);
        }
        Ok((now, now >= self.target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::automation::{CLOCK_WINDOW_MS, Event};
    #[test]
    fn a_replacement_retains_the_original_clock_guard() {
        let at = |seconds| Trigger::AtTime {
            unix_seconds: seconds,
            offset_minutes: 0,
        };
        let target = now_ms() / 1000 + 60;
        let mut original = Deadline::arm(at(target)).unwrap().unwrap();
        let (mut changed, _) = original.retarget(at(target), at(target + 30)).unwrap();
        assert_eq!(changed.started, original.started);
        assert_eq!(changed.anchor, original.anchor);
        assert_eq!(original.target, target * 1000);
        assert_eq!(changed.target, (target + 30) * 1000);
        changed.anchor -= 10_000;
        assert!(changed.retarget(at(target + 30), at(target + 60)).is_err());
        original.expire();
        assert!(original.retarget(at(target), at(target + 30)).is_err());
    }

    #[test]
    fn trigger_window_is_absolute_with_no_implicit_next_day() {
        let target = 1_800_000_000_000;
        let trigger = Trigger::AtTime {
            unix_seconds: target / 1000,
            offset_minutes: -210,
        };
        assert!(trigger.upcoming(target - CLOCK_WINDOW_MS));
        assert!(!trigger.upcoming(target - CLOCK_WINDOW_MS - 1));
        assert!(!trigger.upcoming(target));
        assert!(!trigger.upcoming(target + 1));
        assert!(trigger.label().ends_with("UTC-03:30"));
        assert!(
            !Trigger::AtTime {
                unix_seconds: u64::MAX,
                offset_minutes: 0
            }
            .valid()
        );
        assert!(
            !Trigger::AtTime {
                unix_seconds: target / 1000,
                offset_minutes: 841
            }
            .valid()
        );
        let deadline = Deadline {
            target,
            started: Instant::now(),
            anchor: target - 10_000,
        };
        assert_eq!(deadline.check(target - 1, 9999), Ok((target - 1, false)));
        assert_eq!(deadline.check(target, 10_000), Ok((target, true)));
        assert_eq!(
            deadline.check(target + 2000, 12_000),
            Ok((target + 2000, true))
        );
        assert_eq!(deadline.check(target + 2001, 12_001), Err(Phase::Missed));
        assert_eq!(deadline.check(target, 4999), Err(Phase::ClockChanged));
        assert_eq!(
            deadline.check(target - 8000, 5000),
            Err(Phase::ClockChanged)
        );
    }
    #[test]
    fn only_valid_trigger_receipts_can_enter_history() {
        let trigger = Trigger::AtTime {
            unix_seconds: 1_800_000_000,
            offset_minutes: 480,
        };
        let ms = trigger.target_ms().unwrap();
        let event = Event {
            revision: 1,
            mix_slot: None,
            origin_version: 0,
            target: 2,
            trigger,
            transition: Default::default(),
            phase: Phase::Triggered,
            armed_48k: 0,
            sample_48k: 48000,
            triggered_48k: Some(48000),
            triggered_unix_ms: Some(ms + 35),
            early: false,
            delay_change: None,
        };
        assert!(event.valid() && event.description().contains("+35 ms"));
        assert!(
            !Event {
                triggered_unix_ms: None,
                ..event
            }
            .valid()
        );
        assert!(
            !Event {
                triggered_unix_ms: Some(ms - 1),
                ..event
            }
            .valid()
        );
        assert!(
            !Event {
                triggered_unix_ms: Some(ms + 2001),
                ..event
            }
            .valid()
        );
        assert!(
            !Event {
                trigger: Trigger::After { seconds: 1 },
                ..event
            }
            .valid()
        );
        let old = Event {
            trigger: Trigger::After { seconds: 1 },
            triggered_unix_ms: None,
            ..event
        };
        let encoded = serde_json::to_value(old).unwrap();
        assert!(encoded.get("triggered_unix_ms").is_none());
        assert!(serde_json::from_value::<Event>(encoded).unwrap().valid());
    }
}
