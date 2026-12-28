//! An operator may wake one backoff timer. Never carry a click across a
//! different schedule, publisher generation, destination or wait.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    pub show: i64,
    pub generation: i32,
    pub destination: String,
    pub ticket: u64,
}

impl Wait {
    pub fn valid_for(&self, show: i64, generation: i32, destination: &str) -> bool {
        self.show == show
            && show > 0
            && self.generation == generation
            && generation > 0
            && self.destination == destination
            && (1..=64).contains(&destination.len())
            && destination
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && self.ticket != 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub wait: Wait,
    pub remaining_ms: u64,
}

impl Offer {
    /// The displayed time is an estimate. Only the publisher owns the
    /// monotonic deadline and can atomically consume the ticket.
    pub fn remaining(&self, age_ms: u64) -> Option<u64> {
        let remaining = self.remaining_ms.checked_sub(age_ms)?;
        (self.remaining_ms <= 4000 && remaining > 0).then_some(remaining)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{Action, LiveCue, Role};
    #[test]
    fn retry_scope_is_part_of_the_request_and_requires_an_operator() {
        let wait = Wait {
            show: 8,
            generation: 3,
            destination: "main_01".into(),
            ticket: 1,
        };
        assert!(wait.valid_for(8, 3, "main_01"));
        assert!(!wait.valid_for(8, 4, "main_01"));
        assert!(!wait.valid_for(9, 3, "main_01") && !wait.valid_for(8, 3, "other"));
        for name in ["", "bad/new", "rtmp://invalid", &"a".repeat(65)] {
            assert!(
                !Wait {
                    destination: name.into(),
                    ..wait.clone()
                }
                .valid_for(8, 3, name)
            );
        }
        let op = Action::LiveCue {
            id: 8,
            generation: 3,
            request_id: "a".repeat(32),
            cue: LiveCue::RetryOutput { wait: wait.clone() },
        };
        assert_eq!(op.permission(), Role::Operator);
        assert!(op.changes_data());
        let mut value = serde_json::to_value(op).unwrap();
        assert_eq!(value["cue"]["kind"], "retry_output");
        assert!(serde_json::from_value::<Action>(value.clone()).is_ok());
        value["cue"]["wait"]["url"] = "extra".into();
        assert!(serde_json::from_value::<Action>(value).is_err());
    }

    #[test]
    fn remaining_time_expires_at_the_timer_boundary() {
        let mut offer = Offer {
            wait: Wait {
                show: 1,
                generation: 1,
                destination: "a".into(),
                ticket: 12,
            },
            remaining_ms: 4000,
        };
        assert_eq!(offer.remaining(3999), Some(1));
        assert_eq!(offer.remaining(4000), None);
        assert_eq!(offer.remaining(u64::MAX), None);
        offer.remaining_ms = 4001;
        assert_eq!(offer.remaining(5), None);
    }
}
