//! Two mixer memories owned by a single local programme. Only the worker
//! copies levels. Clients submit a slot and the revisions they reviewed.
use super::Levels;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    A,
    B,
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
    pub action: Action,
    pub slot: Slot,
    pub revision: u64,
    pub mix: u64,
    pub through_48k: u64,
}
impl Receipt {
    pub fn valid(self) -> bool {
        self.revision > 0 && self.through_48k > 0 && (self.action != Action::Recall || self.mix > 0)
    }
    pub fn description(self) -> String {
        let action = match self.action {
            Action::Store => "已保存",
            Action::Recall => "已接受调用",
            Action::Clear => "已清除",
        };
        format!(
            "{action}混音 {:?} · 混音版本 {} · 节目 {:.3} 秒",
            self.slot,
            self.mix,
            self.through_48k as f64 / 48_000.
        )
    }
}
