//! A manual boundary belongs to one recording run and the part visible to
//! the operator. The session is checked by the worker command envelope.
mod recovery;
pub use recovery::RecoveryReport;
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

/// Optional one-shot policy. The desktop resolves the chosen folder during
/// its write probe. The writer must see the same path when the trigger fires.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub trigger: Trigger,
    pub canonical: std::path::PathBuf,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    After { seconds: u32 },
    LowSpace { headroom_mib: u32 },
    StorageFault,
}

impl Trigger {
    pub fn valid(self) -> bool {
        match self {
            Self::StorageFault => true,
            Self::After { seconds } => (2..=86_400).contains(&seconds),
            Self::LowSpace { headroom_mib } => (64..=65_536).contains(&headroom_mib),
        }
    }

    pub fn threshold(self, reserve_mib: u32) -> Option<u64> {
        match self {
            Self::After { .. } | Self::StorageFault => None,
            Self::LowSpace { headroom_mib } => {
                Some((u64::from(reserve_mib) + u64::from(headroom_mib)) * super::MIB)
            }
        }
    }
}

/// A directory change is one split. The active recording supplies all
/// format, view, timing, reserve and retention settings.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Relocate {
    pub split: Request,
    pub directory: std::path::PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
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
    Refused,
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
