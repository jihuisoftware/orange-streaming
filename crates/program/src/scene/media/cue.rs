//! A private, single-use media position on an active scene. All positions
//! use the original file clock. Only a confirmed jump changes playback.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub version: u64,
    pub gate: u64,
    pub media_revision: u64,
    pub layer: u32,
    pub source_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Prepare,
    Discard,
    Play,
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub target: Target,
    pub revision: u64,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preparing,
    Ready,
    Queued,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub target: Target,
    pub phase: Phase,
    pub expires_48k: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Playing,
    Held,
    Discarded,
    Changed,
    Expired,
    Failed,
}
impl Outcome {
    pub fn applied(self) -> bool {
        matches!(self, Self::Playing | Self::Held)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Playing => "已定位并播放",
            Self::Held => "已定位并暂停",
            Self::Discarded => "已放弃定位",
            Self::Changed => "播出内容已变更，定位已取消",
            Self::Expired => "定位已过期",
            Self::Failed => "定位失败，原素材继续",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub target: Target,
    pub revision: u64,
    pub sample_48k: u64,
    pub outcome: Outcome,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && self.target.layer > 0
            && self.target.source_ms.checked_mul(48).is_some()
    }
    pub fn description(&self) -> String {
        format!(
            "场景版本 {} · 素材 #{} · {} · 原片 {:.3} 秒 · 节目 {:.3} 秒",
            self.target.version,
            self.target.layer,
            self.outcome.label(),
            self.target.source_ms as f64 / 1000.,
            self.sample_48k as f64 / 48000.
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub slot: Option<Slot>,
    pub last: Option<Event>,
}
