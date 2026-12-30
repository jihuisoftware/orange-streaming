//! Verify only the packages attached to a saved room. The server resolves
//! digests from its own selection and returns no package contents.
use super::Room;
use serde::{Deserialize, Serialize};

pub const PATH: &str = "/v1/team/package-check";
pub const TIMEOUT_SECS: u64 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub team: i64,
    pub room: i64,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Verified,
    Incomplete,
    Mismatch,
    InvalidMetadata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub selection: Selection,
    pub checked_at: i64,
    pub primary: Option<Outcome>,
    pub backup: Option<Outcome>,
    pub actor: Option<Outcome>,
}
impl Report {
    pub fn matches(&self, team: i64, room: &Room) -> bool {
        self.checked_at > 0
            && self.selection
                == (Selection {
                    team,
                    room: room.id,
                    revision: room.revision,
                })
            && self.primary.is_some() == room.scene.is_some()
            && self.backup.is_some() == room.backup.is_some()
            && self.actor.is_some() == room.asset.is_some()
    }
}
