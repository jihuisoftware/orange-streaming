//! A manual boundary belongs to one recording run and the part visible to
//! the operator. The session is checked by the worker command envelope.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub run: u64,
    pub part: u32,
    pub revision: u64,
    pub cancel: bool,
    /// Explicit acknowledgement of the current rolling retention policy.
    pub keep_recent: Option<u16>,
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Waiting,
    Queued,
    Sealing,
    Complete,
    Cancelled,
    Superseded,
    Failed,
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Status {
    pub phase: Phase,
    pub revision: u64,
    pub from_part: u32,
    pub ready: bool,
}
impl Status {
    pub fn busy(self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Queued | Phase::Sealing)
    }
}
