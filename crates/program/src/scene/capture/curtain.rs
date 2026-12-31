//! Session-only suppression of visual capture classes. No device references
//! or saved-scene edits are part of the control protocol.
pub mod hold;
pub mod regions;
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
/// Initial state for local output. Never stored in a scene or profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub picture: Mask,
    #[serde(default, skip_serializing_if = "regions::Masks::is_empty")]
    pub masks: regions::Masks,
    pub audio: crate::mix::input_mute::Locks,
}

impl Opening {
    pub fn active(&self) -> bool {
        *self != Self::default()
    }
    pub fn mute(&self) -> Option<crate::mix::input_mute::Input> {
        use crate::mix::input_mute::Input::*;
        match (self.audio.microphone, self.audio.system) {
            (true, true) => Some(Both),
            (true, false) => Some(Microphone),
            (false, true) => Some(System),
            _ => None,
        }
    }
    pub fn summary(&self) -> String {
        let mut labels = Vec::new();
        for group in [Group::Screens, Group::Cameras] {
            if self.picture.blocked(group) {
                labels.push(group.label());
            }
        }
        if let Some(input) = self.mute() {
            labels.push(input.label());
        }
        let mut text = labels.join("、");
        if !self.masks.is_empty() {
            if !text.is_empty() {
                text.push('、');
            }
            text.push_str(&self.masks.summary());
        }
        text
    }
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
    OutputMask {
        change: regions::Change,
        version: u64,
        gate: Option<u64>,
        revision: u64,
        seen_ms: u64,
    },
    SetFrozen {
        layer: u32,
        frozen: bool,
        version: u64,
        gate: u64,
        revision: u64,
        seen_ms: u64,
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
