//! Optional package verification for saved rooms or queued bookings.
//! The server resolves every digest. No package data travels to the desk.
use super::{Room, Show, preflight::Obstacle};
use serde::{Deserialize, Serialize};

pub const PATH: &str = "/v1/team/package-check";
pub const TIMEOUT_SECS: u64 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub team: i64,
    pub room: i64,
    pub revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booking: Option<BookingKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookingKey {
    pub id: i64,
    pub route: i64,
    pub time_revision: i64,
    pub starts: i64,
    pub ends: i64,
}

impl Selection {
    pub fn queued(team: i64, s: &Show) -> Option<Self> {
        if s.state != "queued" || s.attempts != 0 {
            return None;
        }
        Some(Self {
            team,
            room: s.room,
            revision: s.revision,
            booking: Some(BookingKey {
                id: s.id,
                route: s.route,
                time_revision: s.time_revision?,
                starts: s.starts,
                ends: s.ends,
            }),
        })
    }
}

/// Count distinct nodes separately. Multiple workers on a single host
/// cannot provide independent recovery if that host is lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readiness {
    pub checked_at: i64,
    pub ready_workers: usize,
    pub ready_nodes: usize,
    pub with_model: Option<usize>,
    pub obstacles: Vec<Obstacle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Verified,
    Incomplete,
    Mismatch,
    InvalidMetadata,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub selection: Selection,
    pub checked_at: i64,
    pub primary: Option<Outcome>,
    pub backup: Option<Outcome>,
    pub actor: Option<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness: Option<Readiness>,
}
impl Report {
    fn has_packages(&self, primary: bool, backup: bool, actor: bool) -> bool {
        self.primary.is_some() == primary
            && self.backup.is_some() == backup
            && self.actor.is_some() == actor
    }
    pub fn matches(&self, team: i64, room: &Room) -> bool {
        self.checked_at > 0
            && self.readiness.is_none()
            && self.selection
                == (Selection {
                    team,
                    room: room.id,
                    revision: room.revision,
                    booking: None,
                })
            && self.has_packages(
                room.scene.is_some(),
                room.backup.is_some(),
                room.asset.is_some(),
            )
    }
    pub fn matches_show(&self, team: i64, s: &Show) -> bool {
        let Some(r) = &self.readiness else {
            return false;
        };
        self.checked_at > 0
            && r.checked_at >= self.checked_at
            && r.checked_at < s.ends
            && Some(self.selection) == Selection::queued(team, s)
            && self.has_packages(
                s.scene_digest.is_some(),
                s.backup_digest.is_some(),
                s.asset_digest.is_some(),
            )
            && r.ready_nodes <= r.ready_workers
            && (r.ready_nodes == 0) == (r.ready_workers == 0)
            && r.with_model.is_some() == s.preferred_model.is_some()
            && r.with_model.is_none_or(|n| n <= r.ready_workers)
    }
}
