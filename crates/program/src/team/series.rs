//! A finite set of explicit UTC instants, expanded in the operator's time
//! zone before inspection. No timezone rules are needed on a playout node.
use super::preflight::{self, Estimate, Issue, Request};
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 31;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub first: Request,
    pub following: Vec<i64>,
    pub prefer_model: bool,
}

impl Plan {
    pub fn starts(&self) -> impl Iterator<Item = i64> + '_ {
        std::iter::once(self.first.start).chain(self.following.iter().copied())
    }

    /// The structural checks also apply to retries after an occurrence has
    /// aired. The rolling start horizon only applies to new reservations.
    pub fn valid(&self) -> bool {
        let r = &self.first;
        if self.following.is_empty()
            || self.following.len() >= LIMIT
            || r.start <= 0
            || self.prefer_model && r.model.is_empty()
            || r.window(r.start).is_none()
        {
            return false;
        }
        let mut previous = r.start;
        for &at in &self.following {
            if at
                .checked_sub(previous)
                .is_none_or(|delta| delta < r.duration_secs)
                || at.checked_add(r.duration_secs).is_none()
            {
                return false;
            }
            previous = at;
        }
        true
    }

    pub fn in_horizon(&self, now: i64) -> bool {
        self.valid()
            && self.first.window(now).is_some()
            && now
                .checked_add(366 * 86400)
                .is_some_and(|end| self.following.last().is_some_and(|at| *at <= end))
    }

    pub fn preferred_model(&self) -> Option<&str> {
        self.prefer_model.then_some(self.first.model.as_str())
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Slot {
    pub starts: i64,
    pub peak: i64,
    pub issues: Vec<Issue>,
    /// Committed amount includes preceding occurrences in this UTC month.
    pub estimate: Estimate,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub plan: Plan,
    /// Shared source, worker inventory and the first window's inspection.
    pub first: preflight::Report,
    pub later: Vec<Slot>,
}

impl Report {
    pub fn matches(&self, plan: &Plan) -> bool {
        self.plan == *plan
            && self.first.request == plan.first
            && self.first.starts == plan.first.start
            && self
                .later
                .iter()
                .map(|s| s.starts)
                .eq(plan.following.iter().copied())
    }
    pub fn clear(&self) -> bool {
        self.first.issues.is_empty() && self.later.iter().all(|s| s.issues.is_empty())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Receipt {
    pub room: i64,
    pub ids: Vec<i64>,
    pub replayed: bool,
    pub budget_warnings: Vec<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{Action, Role};

    fn plan() -> Plan {
        Plan {
            first: Request {
                room: 1,
                revision: 2,
                route: 3,
                start: 1000,
                duration_secs: 60,
                model: String::new(),
            },
            following: vec![1060, 1120],
            prefer_model: false,
        }
    }

    #[test]
    fn series_is_bounded_future_only_and_half_open() {
        let mut p = plan();
        assert!(p.in_horizon(1000));
        assert!(!p.in_horizon(1001));
        assert!(p.valid());
        for times in [
            vec![],
            vec![1059],
            vec![1060, 1060],
            vec![1060, 0],
            vec![i64::MAX],
            vec![3000, 1900],
        ] {
            p.following = times;
            assert!(!p.valid());
        }
        p.following = (1..LIMIT as i64).map(|i| 1000 + i * 86400).collect();
        assert!(p.in_horizon(999));
        p.following.push(1000 + 31 * 86400);
        assert!(!p.valid());
        p.following = vec![1000 + 366 * 86400];
        assert!(!p.in_horizon(999));
        assert!(p.in_horizon(1000));
        p.first.start = 0;
        assert!(!p.valid());
    }

    #[test]
    fn series_permissions_and_model_preference_are_explicit() {
        let mut p = plan();
        p.prefer_model = true;
        assert!(!p.valid());
        p.first.model = "demo:3b".into();
        assert!(p.valid());
        assert_eq!(p.preferred_model(), Some("demo:3b"));
        let check = Action::CheckSeries { plan: p.clone() };
        let submit = Action::BookSeries {
            plan: p,
            request_id: "a".repeat(32),
        };
        assert_eq!(check.permission(), Role::Operator);
        assert_eq!(submit.permission(), Role::Operator);
        assert!(!check.changes_data() && submit.changes_data());
    }
}
