//! Two mixer memories owned by a single local programme. Only the worker
//! copies levels. Clients submit a slot and the revisions they reviewed.
pub(in crate::mix) mod fade;
use super::Levels;
pub use fade::Fade;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    A,
    B,
}

fn immediate(ms: &u16) -> bool {
    *ms == 0
}

pub const MAX_FADE_MS: u16 = 10_000;

fn valid_fade(action: Action, ms: u16) -> bool {
    ms == 0 || (action == Action::Recall && (100..=MAX_FADE_MS).contains(&ms))
}

impl Edit {
    pub fn valid(self) -> bool {
        valid_fade(self.action, self.fade_ms)
    }
}

impl Slot {
    pub fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Store,
    Recall,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(default, skip_serializing_if = "immediate")]
    pub fade_ms: u16,
    pub action: Action,
    pub slot: Slot,
    pub revision: u64,
    pub mix: u64,
    pub gate: u64,
    pub locks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub slots: [Option<Levels>; 2],
    pub ready: bool,
}

impl Status {
    pub fn stored(self, slot: Slot, master_muted: bool) -> Option<Levels> {
        let mut levels = self.slots[slot.index()]?;
        if !levels.valid() || levels.mute_all {
            return None;
        }
        levels.mute_all = master_muted;
        Some(levels)
    }
}

/// The timestamp is the last completed block boundary at command acceptance.
/// An accepted recall still needs the worker's applied mix acknowledgement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    #[serde(default, skip_serializing_if = "immediate")]
    pub fade_ms: u16,
    pub action: Action,
    pub slot: Slot,
    pub revision: u64,
    pub mix: u64,
    pub through_48k: u64,
}
impl Receipt {
    pub fn valid(self) -> bool {
        valid_fade(self.action, self.fade_ms)
            && self.revision > 0
            && self.through_48k > 0
            && (self.action != Action::Recall || self.mix > 0)
    }
    pub fn description(self) -> String {
        let action = match self.action {
            Action::Store => "已保存",
            Action::Recall => "已接受调用",
            Action::Clear => "已清除",
        };
        let fade = if self.fade_ms == 0 {
            String::new()
        } else {
            format!(" · 推子渐变 {} ms", self.fade_ms)
        };
        format!(
            "{action}混音 {:?}{fade} · 混音版本 {} · 节目 {:.3} 秒",
            self.slot,
            self.mix,
            self.through_48k as f64 / 48_000.
        )
    }
}
