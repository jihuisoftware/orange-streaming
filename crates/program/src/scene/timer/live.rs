//! Transport for individual on-screen clocks. All anchors are expressed
//! relative to scene entry, including any incoming transition.
use crate::end_timer::{MAX_SECONDS, duration};
use serde::{Deserialize, Serialize};

const RATE: u64 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Pause,
    Resume,
    Restart,
    Set { seconds: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Link {
    Free,
    Automatic { revision: u64 },
    Playlist { run: u64, final_hold: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub layer: u32,
    pub link: Link,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    at: u64,
    position: u64,
    pub paused: bool,
}

impl Anchor {
    pub fn elapsed(self, now: u64) -> u64 {
        if self.paused {
            self.position
        } else {
            self.position.saturating_add(now.saturating_sub(self.at))
        }
    }

    pub fn remaining(self, now: u64, seconds: u32) -> u64 {
        (u64::from(seconds) * RATE).saturating_sub(self.elapsed(now))
    }

    pub fn deadline(self, seconds: u32) -> Option<u64> {
        (!self.paused).then(|| {
            self.at
                .saturating_add((u64::from(seconds) * RATE).saturating_sub(self.position))
        })
    }

    pub fn display(self, now: u64, countdown: Option<u32>) -> u32 {
        match countdown {
            Some(n) => self.remaining(now, n).div_ceil(RATE) as u32,
            None => (self.elapsed(now) / RATE).min(u64::from(MAX_SECONDS)) as u32,
        }
    }

    /// Pause preserves the fractional second. A manual position is a
    /// displayed reading, so its interpretation depends on the direction.
    pub fn change(
        self,
        now: u64,
        countdown: Option<u32>,
        link: Link,
        action: Action,
    ) -> Option<Self> {
        let current = self.elapsed(now);
        let finished = current >= u64::from(countdown.unwrap_or(MAX_SECONDS)) * RATE;
        let mut updated = Self {
            position: current,
            at: now,
            ..self
        };
        match action {
            Action::Pause if !self.paused && !finished => updated.paused = true,
            Action::Resume if self.paused && !finished => updated.paused = false,
            Action::Restart if link == Link::Free => updated.position = 0,
            Action::Set { seconds } if link == Link::Free => {
                let position = match countdown {
                    Some(n) if (1..=n).contains(&seconds) => n - seconds,
                    None if seconds < MAX_SECONDS => seconds,
                    _ => return None,
                };
                updated.position = u64::from(position) * RATE;
            }
            _ => return None,
        }
        Some(updated)
    }
}

/// Never include timer text, scene names or paths in this record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u64,
    pub revision: u64,
    pub layer: u32,
    pub countdown: Option<u32>,
    pub action: Action,
    pub link: Link,
    pub applied: bool,
    pub sample_48k: u64,
    pub reading: u32,
    pub paused: bool,
}

impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0
            && self.layer > 0
            && self
                .countdown
                .is_none_or(|s| (1..=MAX_SECONDS).contains(&s))
            && self.reading <= self.countdown.unwrap_or(MAX_SECONDS)
            && match self.link {
                Link::Free => true,
                Link::Automatic { revision } => revision > 0 && self.countdown.is_some(),
                Link::Playlist { run, .. } => run > 0 && self.countdown.is_some(),
            }
            && match self.action {
                Action::Pause => !self.applied || self.paused,
                Action::Resume => !self.applied || !self.paused,
                Action::Restart => {
                    self.link == Link::Free
                        && (!self.applied || self.reading == self.countdown.unwrap_or(0))
                }
                Action::Set { seconds } => {
                    self.link == Link::Free
                        && (!self.applied || self.reading == seconds)
                        && self
                            .countdown
                            .map_or(seconds < MAX_SECONDS, |s| (1..=s).contains(&seconds))
                }
            }
    }
    pub fn description(self) -> String {
        let action = match self.action {
            Action::Pause => "暂停",
            Action::Resume => "继续",
            Action::Restart => "重置",
            Action::Set { .. } => "调整读数",
        };
        let outcome = if self.applied { "" } else { "未执行" };
        format!(
            "计时器 #{} · {action}{outcome} · {} · 节目 {:.3} 秒",
            self.layer,
            duration(self.reading),
            self.sample_48k as f64 / RATE as f64
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_pauses_keep_subsecond_progress_and_pledged_zero() {
        let link = Link::Playlist {
            run: 1,
            final_hold: true,
        };
        let edit = |a: Anchor, s, action| a.change(s, Some(3), link, action).unwrap();
        let paused = edit(Anchor::default(), 37_760, Action::Pause);
        assert_eq!(paused.deadline(3), None);
        assert_eq!(paused.elapsed(150_000), 37_760);
        assert_eq!(paused.display(150_000, Some(3)), 3);
        for op in [Action::Pause, Action::Restart, Action::Set { seconds: 1 }] {
            assert!(paused.change(150_000, Some(3), link, op).is_none());
        }
        let playing = edit(paused, 150_000, Action::Resume);
        let again = edit(playing, 170_560, Action::Pause);
        assert_eq!(again.display(174_000, Some(3)), 2);
        let last = edit(again, 190_000, Action::Resume);
        let due = last.deadline(3).unwrap();
        assert_eq!(due, 144_000 + 150_000 - 37_760 + 190_000 - 170_560);
        assert_eq!(last.remaining(due - 1, 3), 1);
        assert_eq!(last.remaining(due, 3), 0);
        assert!(last.change(due, Some(3), link, Action::Pause).is_none());
    }

    #[test]
    fn positions_are_directional_and_reset_does_not_resume() {
        let clock = Anchor::default();
        for (duration, bad) in [(Some(60), 0), (Some(60), 61), (None, MAX_SECONDS)] {
            assert!(
                clock
                    .change(0, duration, Link::Free, Action::Set { seconds: bad })
                    .is_none()
            );
        }
        for duration in [Some(60), None] {
            let paused = clock
                .change(1500, duration, Link::Free, Action::Pause)
                .unwrap();
            let set = paused
                .change(3000, duration, Link::Free, Action::Set { seconds: 12 })
                .unwrap();
            assert_eq!(set.display(47000, duration), 12);
            let resumed = set
                .change(48000, duration, Link::Free, Action::Resume)
                .unwrap();
            assert_eq!(
                resumed.display(96000, duration),
                if duration.is_some() { 11 } else { 13 }
            );
            let reset = set
                .change(96000, duration, Link::Free, Action::Restart)
                .unwrap();
            assert!(reset.paused);
            assert_eq!(reset.elapsed(144000), 0);
        }
    }
}
