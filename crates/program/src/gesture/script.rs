//! Cues on the visual cursor of a single spoken segment. Keep the times
//! relative to that segment when moving it or transferring a room.
use super::Action;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;
pub const LIMIT: usize = 8;
pub const MAX_MS: u32 = 3_600_000;
pub const MIN_GAP_MS: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub at_ms: u32,
    pub action: Action,
}

pub fn valid(marks: &[Mark]) -> bool {
    marks.len() <= LIMIT
        && marks.iter().all(|m| m.at_ms <= MAX_MS)
        && marks
            .windows(2)
            .all(|w| w[1].at_ms >= w[0].at_ms + MIN_GAP_MS)
}

/// Choose the first visual frame at or after the offset. At both supported
/// frame rates, the minimum separation ensures at most one mark per frame.
pub fn due(marks: &[Mark], start: usize, step: usize, duration: usize) -> Option<Mark> {
    if start >= duration || step == 0 {
        return None;
    }
    marks.iter().copied().find(|m| {
        let at = u64::from(m.at_ms) * 48;
        at <= start as u64 && start as u64 - at < step as u64
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Started,
    Stopped,
    Unsupported,
    ManualPriority,
    Idle,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    /// One-based list position. None means the original room opening.
    pub segment: Option<u8>,
    pub cycle: u64,
    pub visit: u64,
    pub mark: Mark,
    pub sample_48k: u64,
    pub outcome: Outcome,
    pub gesture_revision: Option<u64>,
}

impl Receipt {
    pub fn valid(self) -> bool {
        self.segment
            .is_none_or(|v| (1..=crate::rundown::Rundown::MAX as u8).contains(&v))
            && self.cycle > 0
            && self.visit > 0
            && self.mark.at_ms <= MAX_MS
            && self.gesture_revision.is_none_or(|r| r > 0)
            && self.gesture_revision.is_some()
                == matches!(self.outcome, Outcome::Started | Outcome::Stopped)
            && match self.outcome {
                Outcome::Started | Outcome::Unsupported => self.mark.action != Action::Stop,
                Outcome::Stopped | Outcome::Idle => self.mark.action == Action::Stop,
                _ => true,
            }
    }
    pub fn description(self) -> String {
        let source = self
            .segment
            .map_or_else(|| "开场词".into(), |n| format!("第 {n} 段"));
        let result = match self.outcome {
            Outcome::Started => "已触发",
            Outcome::Stopped => "已结束编排动作",
            Outcome::Unsupported => "当前形象不支持",
            Outcome::ManualPriority => "现场动作优先",
            Outcome::Idle => "没有编排动作可结束",
            Outcome::Unavailable => "形象暂不可用",
        };
        format!(
            "{source} · 第 {} 轮 · 段内 {:.3} 秒 · {} · {result} · 节目 {:.3} 秒",
            self.cycle,
            self.mark.at_ms as f64 / 1000.,
            self.mark.action.label(),
            self.sample_48k as f64 / 48000.
        )
    }
}
