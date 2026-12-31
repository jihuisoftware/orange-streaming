//! What a team member recognized on an external receiver after a restart.
//! A sender report alone must never create a confirmation.
use crate::{canvas::Canvas, viewing::Receiver};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    Primary,
    Backup,
    Slate,
    Presenter,
}
impl Picture {
    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "主场景",
            Self::Backup => "备用场景",
            Self::Slate => "保护画面",
            Self::Presenter => "主持画面",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recognition {
    pub picture: Picture,
    pub revision: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Offer {
    pub connection: i64,
    pub expected: Recognition,
    /// None for legacy workers that only report the video clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_recent: Option<bool>,
    pub loopback: bool,
}
impl Offer {
    pub fn accepts(self, receiver: Receiver, sound: bool) -> bool {
        (!self.loopback || receiver == Receiver::ControlledReceiver)
            && (!sound || self.audio_recent != Some(false))
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Confirmation {
    pub sequence: i64,
    pub connection: i64,
    pub recognized: Recognition,
    pub sound: bool,
    pub at_utc: String,
    pub elapsed_ms: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Target {
    pub destination: String,
    pub canvas: Canvas,
    pub loopback: bool,
    pub video_reported: bool,
    pub first_video_report_ms: Option<i64>,
    pub controlled: Option<Confirmation>,
    pub platform: Option<Confirmation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<Offer>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Transfer,
    LeaseExpired,
    Stopped,
    Unknown,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Summary {
    pub origin: Origin,
    pub targets: Vec<Target>,
}
