//! Session-only suppression of visual capture classes. No device references
//! or saved-scene edits are part of the control protocol.
use super::Kind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Screens,
    Cameras,
}
impl Group {
    pub fn of(kind: Kind) -> Self {
        match kind {
            Kind::Camera => Self::Cameras,
            Kind::Window | Kind::Display => Self::Screens,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Screens => "窗口和显示器",
            Self::Cameras => "摄像头",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mask {
    pub screens: bool,
    pub cameras: bool,
}
impl Mask {
    pub fn blocked(self, group: Group) -> bool {
        match group {
            Group::Screens => self.screens,
            Group::Cameras => self.cameras,
        }
    }
    pub fn set(&mut self, group: Group, value: bool) {
        match group {
            Group::Screens => self.screens = value,
            Group::Cameras => self.cameras = value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Block {
        group: Group,
    },
    Release {
        group: Group,
        version: u64,
        gate: u64,
        revision: u64,
        seen_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub mask: Mask,
    pub revision: u64,
    pub pending: bool,
    pub declined: bool,
    pub sample_48k: Option<u64>,
    pub now_ms: u64,
    pub unavailable: Mask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sample_48k: u64,
    pub revision: u64,
    pub mask: Mask,
}
impl Event {
    pub fn description(self) -> String {
        let state = |hidden| if hidden { "遮挡" } else { "开放" };
        format!(
            "窗口和显示器{} · 摄像头{} · {} ms",
            state(self.mask.screens),
            state(self.mask.cameras),
            self.sample_48k / 48
        )
    }
}
