//! Remote controls for a frozen team presenter script. Command indices
//! always refer to the segment list for this generation, never a room draft.
use crate::rundown::{Kind, Rundown};
use serde::{Deserialize, Serialize};

/// Only a version-matched supervisor can opt in to remote operation.
/// An older worker rejects the unknown field instead of replaying speech.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    Automatic,
    AwaitSegment,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Pause,
    Resume,
    Skip,
    PlayFrom { index: usize },
}
impl Operation {
    pub fn label(self) -> String {
        match self {
            Self::Pause => "暂停节目单".into(),
            Self::Resume => "继续节目单".into(),
            Self::Skip => "跳过本段".into(),
            Self::PlayFrom { index } => format!("从第 {} 段播出", index.saturating_add(1)),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    AwaitingSegment,
    WaitingOutput,
    Preparing,
    Playing,
    Pausing,
    Paused,
    Held,
    Interrupted,
    Failed,
    Completed,
    Human,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::AwaitingSegment => "接管后等待选段",
            Self::WaitingOutput => "等待输出",
            Self::Preparing => "准备语音",
            Self::Playing => "播报中",
            Self::Pausing => "正在暂停",
            Self::Paused => "已暂停",
            Self::Held => "等待恢复",
            Self::Interrupted => "插播中",
            Self::Failed => "合成失败",
            Self::Completed => "已播完",
            Self::Human => "真人接管",
        }
    }
}

/// Compact heartbeat data. Titles, text and synthesis errors stay off
/// the media status channel.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub state: State,
    pub revision: u64,
    pub cycle: u64,
    pub count: usize,
    pub index: Option<usize>,
    pub position_ms: u64,
    pub total_ms: Option<u64>,
    pub looping: bool,
    pub inserting: bool,
}
impl Progress {
    pub fn valid(self) -> bool {
        (1..=Rundown::MAX + 1).contains(&self.count)
            && self.cycle > 0
            && self.index.is_none_or(|i| i < self.count)
            && self.index.is_none()
                == matches!(self.state, State::Completed | State::AwaitingSegment)
            && self.total_ms.is_none_or(|n| self.position_ms <= n)
    }
    pub fn allows(self, op: Operation) -> bool {
        if !self.valid() || matches!(self.state, State::Human | State::Pausing) {
            return false;
        }
        match op {
            Operation::Pause => matches!(
                self.state,
                State::Playing | State::WaitingOutput | State::Preparing | State::Interrupted
            ),
            Operation::Resume => {
                !self.inserting && matches!(self.state, State::Paused | State::Held | State::Failed)
            }
            Operation::Skip => {
                !self.inserting && self.index.is_some() && self.state != State::Interrupted
            }
            Operation::PlayFrom { index } => {
                !self.inserting && self.state != State::Interrupted && index < self.count
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub title: String,
    pub kind: Kind,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Programme {
    pub progress: Progress,
    pub segments: Vec<Entry>,
    pub fresh: bool,
    pub pending: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_presenter_needs_an_explicit_valid_segment() {
        let mut p = Progress {
            state: State::AwaitingSegment,
            revision: 0,
            cycle: 1,
            count: 2,
            index: None,
            position_ms: 0,
            total_ms: None,
            looping: true,
            inserting: false,
        };
        for op in [
            Operation::Resume,
            Operation::Pause,
            Operation::Skip,
            Operation::PlayFrom { index: 2 },
        ] {
            assert!(!p.allows(op))
        }
        assert!(p.allows(Operation::PlayFrom { index: 1 }));
        p.state = State::Completed;
        assert!(!p.allows(Operation::Resume));
        p.state = State::Paused;
        assert!(!p.valid());
        p.index = Some(0);
        assert!(p.allows(Operation::Resume));
        p.inserting = true;
        assert!(!p.allows(Operation::Resume));
        assert!(!p.allows(Operation::PlayFrom { index: 0 }));
        p.state = State::Interrupted;
        assert!(p.allows(Operation::Pause));
        assert!(!p.allows(Operation::Skip));
    }
}
