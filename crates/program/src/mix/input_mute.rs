//! Session-only input mutes. They sit above the editable levels and route
//! matrix. A release can remove one lock but never enable an input or a send.
use super::Levels;
use serde::{Deserialize, Serialize};
pub mod check;
mod timer;
pub use timer::{Capture, DURATIONS, TimedMicrophone, routed};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    Microphone,
    System,
    Both,
}
impl Input {
    pub fn label(self) -> &'static str {
        match self {
            Self::Microphone => "麦克风",
            Self::System => "系统声",
            Self::Both => "麦克风和系统声",
        }
    }
    fn union(self, other: Self) -> Self {
        if self == other { self } else { Self::Both }
    }
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Locks {
    pub microphone: bool,
    pub system: bool,
}
impl Locks {
    pub fn holds(self, input: Input) -> bool {
        match input {
            Input::Microphone => self.microphone,
            Input::System => self.system,
            Input::Both => self.microphone && self.system,
        }
    }
    fn set(&mut self, input: Input, on: bool) {
        if input != Input::System {
            self.microphone = on;
        }
        if input != Input::Microphone {
            self.system = on;
        }
    }
    /// Disable the routes as well as the faders so the router discards
    /// pre-release audio on every bus, including the monitor.
    pub fn apply(self, mut levels: Levels) -> Levels {
        levels.microphone.muted |= self.microphone;
        levels.system.muted |= self.system;
        let routes = &mut levels.routes;
        for row in [
            &mut routes.stream,
            &mut routes.recording,
            &mut routes.monitor,
        ] {
            row.microphone &= !self.microphone;
            row.system &= !self.system;
        }
        levels
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    TimedMicrophone(TimedMicrophone),
    Mute {
        input: Input,
    },
    Release {
        input: Input,
        revision: u64,
        mix: u64,
        gate: u64,
        through_48k: u64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Timed { seconds: u8 },
    Relocked,
    Muted,
    Released,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub sample_48k: u64,
    pub input: Input,
    pub outcome: Outcome,
    pub locks: Locks,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0
            && match self.outcome {
                Outcome::Timed { seconds } => {
                    self.input == Input::Microphone
                        && !self.locks.microphone
                        && DURATIONS.contains(&seconds)
                }
                Outcome::Relocked => self.input != Input::System && self.locks.holds(self.input),
                Outcome::Muted => self.locks.holds(self.input),
                Outcome::Released => self.input != Input::Both && !self.locks.holds(self.input),
                Outcome::Cancelled => self.input != Input::Both && self.locks.holds(self.input),
            }
    }
    pub fn description(self) -> String {
        let action = match self.outcome {
            Outcome::Timed { seconds } => {
                return format!(
                    "节目 {:.3} 秒 · 麦克风限时解锁 · 最长 {seconds} 秒",
                    self.sample_48k as f64 / 48000.
                );
            }
            Outcome::Relocked => "已恢复静音锁，限时解锁结束",
            Outcome::Muted => "已锁定静音",
            Outcome::Released => "已解除静音锁，沿用混音设置",
            Outcome::Cancelled => "未解除，仍锁定静音",
        };
        format!(
            "节目 {:.3} 秒 · {}{action}",
            self.sample_48k as f64 / 48000.,
            self.input.label()
        )
    }
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub through_48k: u64,
    pub last: Option<Event>,
    pub pending: bool,
}
impl Status {
    pub fn valid(self) -> bool {
        self.last
            .is_none_or(|e| e.valid() && e.sample_48k < self.through_48k)
    }
    pub fn locks(self) -> Locks {
        self.last.map(|e| e.locks).unwrap_or_default()
    }
    pub fn revision(self) -> u64 {
        self.last.map_or(0, |e| e.revision)
    }
}

/// Only the local question controller receives the ticket. The sample
/// denotes the first block mixed with both programme inputs locked.
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub ticket: u64,
    pub sample_48k: Option<u64>,
}
impl Question {
    pub fn confirmed(self, expected: u64, status: Status) -> bool {
        self.ticket != 0
            && self.ticket == expected
            && status.valid()
            && status.locks().holds(Input::Both)
            && self.sample_48k.is_some_and(|at| {
                at < status.through_48k && status.last.is_some_and(|e| e.sample_48k >= at)
            })
    }
}

/// The worker supplies a permit only while primary output is running,
/// the mixer revision is applied and no input replacement is pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permit {
    pub mix: u64,
    pub gate: u64,
}

#[derive(Default)]
pub struct Controller {
    published: Status,
    queued: Option<Edit>,
    applying: Option<Event>,
    timer: Option<timer::Window>,
}
impl Controller {
    pub fn status(&self) -> Status {
        Status {
            pending: self.queued.is_some() || self.applying.is_some(),
            ..self.published
        }
    }
    fn matches(&self, edit: Edit, permit: Option<Permit>) -> bool {
        if let Edit::TimedMicrophone(t) = edit {
            return DURATIONS.contains(&t.seconds) && self.matches(t.release(), permit);
        }
        let Edit::Release {
            input,
            revision,
            mix,
            gate,
            through_48k,
        } = edit
        else {
            return false;
        };
        let last = self.published;
        input != Input::Both
            && last.locks().holds(input)
            && last.revision() == revision
            && permit == Some(Permit { mix, gate })
            && through_48k > 0
            && last
                .through_48k
                .checked_sub(through_48k)
                .is_some_and(|age| age < 3 * 48000)
            && last.last.is_some_and(|e| e.sample_48k < through_48k)
    }
    pub fn request(&mut self, edit: Edit, permit: Option<Permit>) -> Result<(), &'static str> {
        self.queued = Some(match edit {
            Edit::Mute { input } => {
                // A mute supersedes an uncommitted release. Two quick
                // button presses before the next block must both survive.
                let combined = match self.queued {
                    Some(Edit::Mute { input: prior }) => input.union(prior),
                    _ => input,
                };
                Edit::Mute { input: combined }
            }
            Edit::Release { .. } | Edit::TimedMicrophone(_)
                if self.matches(edit, permit)
                    && self.applying.is_none()
                    && self.queued.is_none_or(|old| old == edit) =>
            {
                edit
            }
            _ => return Err("input mute changed"),
        });
        Ok(())
    }
    pub fn begin(&mut self, sample: u64, permit: Option<Permit>) -> Locks {
        self.begin_block(
            sample..sample,
            permit,
            true,
            None,
            std::time::Instant::now(),
        )
    }
    pub fn finish(&mut self, through_48k: u64) -> Option<Event> {
        self.published.through_48k = through_48k;
        let e = self.applying.take()?;
        self.published.last = Some(e);
        Some(e)
    }
}
