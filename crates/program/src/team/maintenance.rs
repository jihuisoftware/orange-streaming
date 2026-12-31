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

/// Simultaneous demand for distinct alternate nodes in [starts, ends).
/// No slot is booked. This is a snapshot of eligibility at checked_at.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Gap {
    pub starts: i64,
    pub ends: i64,
    pub demand: usize,
    /// Shortfall if the current live suggestions are followed.
    pub missing: usize,
    /// Best possible shortfall if the live suggestions are reconsidered.
    pub minimum_missing: usize,
    pub without_candidate: usize,
    /// Unmatched shows and the shows competing for their viable nodes.
    pub involved: Vec<i64>,
}

/// A complete assignment for one checked interval of a single show.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Placement {
    pub show: i64,
    pub target: Suggestion,
}

/// Independent groups can have different outcomes. Only publish a placement
/// when all competing shows in the group can keep one node throughout.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Continuity {
    pub placements: Vec<Placement>,
    pub conflicts: Vec<Vec<i64>>,
    pub unresolved: Vec<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Coverage {
    pub peak_demand: usize,
    pub excluded: usize,
    pub gaps: Vec<Gap>,
    /// Absent when the service only supports independent window matching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuity: Option<Continuity>,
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
    /// Absent for partial snapshots and servers without overlap analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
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
