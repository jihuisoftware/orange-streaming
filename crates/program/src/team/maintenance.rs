//! Read-only, team-scoped preview of a logical node leaving service.
//! No worker identity, route credentials, draft or model tag crosses the API.
use super::preflight::Obstacle;
use serde::{Deserialize, Serialize};

pub const HORIZON: i64 = 24 * 60 * 60;
pub const PER_GROUP: usize = 128;
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Sending,
    Starting,
    Stopping,
    Unreachable,
    Unsupported,
    Leaving,
    Incoming,
    Recovery,
    Upcoming,
}
impl State {
    pub fn checks_workers(self) -> bool {
        matches!(self, Self::Sending | Self::Recovery | Self::Upcoming)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Suggestion {
    pub node: i64,
    pub name: String,
    pub with_model: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub show: i64,
    pub room: i64,
    pub route: i64,
    pub starts: i64,
    pub ends: i64,
    pub generation: i32,
    pub state: State,
    /// Distinct alternate nodes, not the number of registered processes.
    pub alternatives: usize,
    pub with_model: Option<usize>,
    pub suggestion: Option<Suggestion>,
    /// Observations across workers, never a union of their capabilities.
    pub obstacles: Vec<Obstacle>,
    pub old_worker: bool,
    pub pending_target: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub room: i64,
    pub node: i64,
    pub revision: i64,
    pub draining: bool,
    pub checked_at: i64,
    pub active_total: i64,
    pub queued_total: i64,
    pub entries: Vec<Entry>,
}
impl Report {
    pub fn truncated(&self) -> bool {
        self.active_total > PER_GROUP as i64 || self.queued_total > PER_GROUP as i64
    }
}

#[test]
fn impact_is_an_admin_read_and_cannot_be_used_as_a_drain_request() {
    use super::{Action, Role};
    let op = Action::NodeImpact {
        room: 1,
        node: 2,
        revision: 3,
    };
    assert_eq!(op.permission(), Role::Admin);
    assert!(!op.changes_data());
    let mut value = serde_json::to_value(op).unwrap();
    assert_eq!(value["operation"], "node_impact");
    value["drain"] = true.into();
    assert!(serde_json::from_value::<Action>(value).is_err());
}
