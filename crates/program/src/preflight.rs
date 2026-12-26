//! Local readiness report. The launch snapshot and its secrets never form part
//! of the response.
use serde::{Deserialize, Serialize};
mod capacity;
pub use capacity::{Capacity, Estimate, Space};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Warning,
    Failed,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Check {
    pub label: String,
    pub status: Status,
    pub detail: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<Capacity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioPlan>,
}

/// The frozen main scene's configured sends, not proof of an audible signal.
/// No device names, file identifiers or speech content cross this boundary.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioBus {
    pub microphone: bool,
    pub system: bool,
    pub presenter: bool,
    pub tone: bool,
    pub media: Vec<u32>,
}
impl AudioBus {
    pub fn silent(&self) -> bool {
        !self.microphone && !self.system && !self.presenter && !self.tone && self.media.is_empty()
    }
    pub fn sources(&self) -> String {
        let mut labels = Vec::new();
        for (on, name) in [
            (self.microphone, "麦克风"),
            (self.system, "系统声音"),
            (self.presenter, "角色发言"),
            (self.tone, "测试音"),
        ] {
            if on {
                labels.push(name.to_owned());
            }
        }
        labels.extend(self.media.iter().map(|id| format!("媒体 #{id}")));
        if labels.is_empty() {
            "没有可送出的声音".into()
        } else {
            labels.join("、")
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AudioPlan {
    pub stream: Option<AudioBus>,
    pub recording: Option<AudioBus>,
    pub monitor: AudioBus,
}
impl Report {
    pub fn add(&mut self, label: &str, status: Status, detail: impl Into<String>) {
        self.checks.push(Check {
            label: label.into(),
            status,
            detail: detail.into(),
        });
    }
    pub fn failure(&self) -> Option<&str> {
        self.checks
            .iter()
            .find(|c| c.status == Status::Failed)
            .map(|c| c.detail.as_str())
    }
    pub fn ready(&self) -> bool {
        !self.checks.is_empty() && self.failure().is_none()
    }
}
