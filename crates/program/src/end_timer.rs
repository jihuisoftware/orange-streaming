//! Session-local countdown for stopping the whole programme. Values describe
//! elapsed time, never a timezone or a machine-specific clock epoch.
pub mod publication;
pub mod start;
use serde::{Deserialize, Serialize};

pub const MAX_HOURS: u32 = 999;
pub const MAX_SECONDS: u32 = (MAX_HOURS + 1) * 3600 - 1;

pub fn duration(seconds: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Arm { seconds: u32 },
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub expected: u64,
    pub change: Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub remaining_ms: Option<u64>,
}

/// Session identity is checked by the control channel. Each recording run
/// also owns its own revision sequence, independent of the show timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingEdit {
    pub run: u64,
    pub timer: Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingEvent {
    pub run: u64,
    pub timer: Event,
}
impl RecordingEvent {
    pub fn valid(&self) -> bool {
        self.run > 0 && self.timer.valid()
    }
    pub fn description(&self) -> String {
        format!("第 {} 次录制 · {}", self.run, self.timer.description())
    }
}

/// Persist only timer metadata. The time origin is the journal for this
/// session, so machine clock changes do not change the measured interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Armed { seconds: u32 },
    Cancelled,
    Elapsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub elapsed_ms: u64,
    pub action: Action,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && match self.action {
                Action::Armed { seconds } => (1..=MAX_SECONDS).contains(&seconds),
                _ => true,
            }
    }
    pub fn description(&self) -> String {
        let detail = match self.action {
            Action::Armed { seconds } => format!("开始倒计时 {}", duration(seconds)),
            Action::Cancelled => "已取消".into(),
            Action::Elapsed => "已到时，开始收尾".into(),
        };
        format!(
            "本场经过 {} ms · 第 {} 版 · {detail}",
            self.elapsed_ms, self.revision
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duration_keeps_long_shows_and_partial_edits_cannot_cancel() {
        assert_eq!(duration(24 * 3600 + 61), "24:01:01");
        assert_eq!(duration(MAX_SECONDS), "999:59:59");
        assert!(serde_json::from_str::<Edit>(r#"{"expected":1}"#).is_err());
        assert!(
            serde_json::from_str::<Edit>(r#"{"expected":2,"change":{"operation":"arm"}}"#).is_err()
        );
    }
}
