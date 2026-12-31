//! A held image belongs to a single scene visit. The control protocol
//! identifies layers by number and never contains the source or its pixels.
use super::Group;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Live,
    Frozen,
    Blank,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub layer: u32,
    pub group: Group,
    pub phase: Phase,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub layer: u32,
    pub blank: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sample_48k: u64,
    pub revision: u64,
    pub layers: Vec<Marker>,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && self.layers.len() <= crate::scene::MAX_LAYERS
            && self.layers.iter().all(|l| l.layer != 0)
            && self
                .layers
                .windows(2)
                .all(|pair| pair[0].layer < pair[1].layer)
    }
    pub fn description(&self) -> String {
        let labels = self
            .layers
            .iter()
            .map(|m| format!("#{} {}", m.layer, if m.blank { "已清空" } else { "已定格" }))
            .collect::<Vec<_>>();
        let description = if labels.is_empty() {
            "当前场景无定格".into()
        } else {
            labels.join("、")
        };
        format!("{description} · {} ms", self.sample_48k / 48)
    }
}
