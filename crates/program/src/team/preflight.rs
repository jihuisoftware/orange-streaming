//! Read-only checks for one saved room revision, route and time window.
//! No route credentials, worker identifiers or other teams' details cross
//! this boundary. A fresh booking still has to acquire all scheduling locks.
use super::Booking;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub room: i64,
    pub revision: i64,
    pub route: i64,
    pub start: i64,
    pub duration_secs: i64,
    #[serde(default)]
    pub model: String,
}

impl From<&Booking> for Request {
    fn from(b: &Booking) -> Self {
        Self {
            room: b.room,
            revision: b.revision,
            route: b.route,
            start: b.start,
            duration_secs: b.duration_secs,
            model: b.preferred_model.clone().unwrap_or_default(),
        }
    }
}

pub fn valid_model(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
        && !name.ends_with(":cloud")
        && !name.ends_with("-cloud")
}

impl Request {
    pub fn window(&self, now: i64) -> Option<(i64, i64)> {
        if !(1..=7 * 86400).contains(&self.duration_secs)
            || !(self.model.is_empty() || valid_model(&self.model))
        {
            return None;
        }
        let start = if self.start == 0 { now } else { self.start };
        if start < now || start > now.checked_add(366 * 86400)? {
            return None;
        }
        Some((start, start.checked_add(self.duration_secs)?))
    }

    pub fn matches(&self, b: &Booking) -> bool {
        self.room == b.room
            && self.route == b.route
            && self.revision == b.revision
            && self.duration_secs == b.duration_secs
            && self.start == b.start
            && self.model == b.preferred_model.as_deref().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    MissingSource,
    ActorMismatch,
    InvalidRundown,
    NoSceneWorker,
    NoCaptureGrant,
    RoomConflict,
    TargetConflict,
    Capacity,
    Budget,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    Offline,
    Draining,
    Occupied,
    Full,
    Protocol,
    Capture,
    Voice,
    VoiceUnknown,
    ActorVersion,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelState {
    NotAdvertised,
    Stale,
    Unavailable,
    Missing,
    Present,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Worker {
    pub node: i64,
    pub name: String,
    pub obstacles: Vec<Obstacle>,
    pub model: Option<ModelState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Estimate {
    pub month: String,
    pub committed_fen: i64,
    pub additional_fen: i64,
    pub budget_fen: i64,
    pub deny_over_budget: bool,
}

impl Estimate {
    pub fn over(&self) -> bool {
        self.budget_fen > 0
            && self.committed_fen.saturating_add(self.additional_fen) > self.budget_fen
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub request: Request,
    pub checked_at: i64,
    pub starts: i64,
    pub ends: i64,
    pub outputs: usize,
    pub capacity: i32,
    pub peak: i64,
    pub issues: Vec<Issue>,
    pub estimate: Estimate,
    pub workers: Vec<Worker>,
    // A byte count checks the stored package layout only, not its digest.
    pub primary_complete: Option<bool>,
    pub backup_complete: Option<bool>,
    pub actor_complete: Option<bool>,
    pub needs_capture: bool,
    pub presenter: bool,
    pub named_voice: bool,
}

impl Report {
    pub fn ready_nodes(&self) -> usize {
        self.workers
            .iter()
            .filter(|w| w.obstacles.is_empty())
            .map(|w| w.node)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }
    pub fn ready_workers(&self) -> usize {
        self.workers
            .iter()
            .filter(|w| w.obstacles.is_empty())
            .count()
    }
    pub fn with_model(&self) -> usize {
        self.workers
            .iter()
            .filter(|w| w.obstacles.is_empty() && w.model == Some(ModelState::Present))
            .count()
    }
    pub fn incomplete_storage(&self) -> bool {
        [
            self.primary_complete,
            self.backup_complete,
            self.actor_complete,
        ]
        .contains(&Some(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_follow_service_time_and_never_reserve_a_model() {
        let mut req = Request {
            room: 1,
            route: 2,
            revision: 3,
            start: 0,
            duration_secs: 60,
            model: String::new(),
        };
        assert_eq!(req.window(1000), Some((1000, 1060)));
        req.start = 999;
        assert!(req.window(1000).is_none());
        req.start = 1000 + 366 * 86400;
        req.duration_secs = 7 * 86400;
        assert!(req.window(1000).is_some());
        req.start += 1;
        assert!(req.window(1000).is_none());
        req.start = 0;
        req.duration_secs += 1;
        assert!(req.window(1000).is_none());
        for s in ["name:cloud", "remote-cloud", "abc def", "demo\n", ""] {
            assert!(!valid_model(s));
        }
        assert!(valid_model("demo:3b"));
        let op = super::super::Action::CheckBooking { check: req };
        assert_eq!(op.permission(), super::super::Role::Operator);
        assert!(!op.changes_data());
    }
}
