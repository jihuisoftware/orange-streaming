//! Protect an existing part from a single recording run's rolling policy.
//! No paths or file handles cross the command boundary.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keep {
    pub run: u64,
    pub part: u32,
    pub limit: u16,
}
impl Keep {
    pub fn valid(self) -> bool {
        self.run > 0
            && self.run <= i64::MAX as u64
            && self.part > 0
            && (1..=100).contains(&self.limit)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub part: u32,
    pub duration_ms: u64,
    pub closed: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Status {
    pub count: u32,
    pub last: Option<u32>,
    pub pending: usize,
    pub unconfirmed: u32,
    pub candidates: Vec<Candidate>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_uses_only_a_valid_identity_and_an_explicit_policy() {
        let mut v = serde_json::json!({"run":1,"part":2,"limit":3});
        let keep: Keep = serde_json::from_value(v.clone()).unwrap();
        assert!(keep.valid());
        for bad in [
            Keep { part: 0, ..keep },
            Keep { run: 0, ..keep },
            Keep { limit: 0, ..keep },
            Keep { limit: 101, ..keep },
        ] {
            assert!(!bad.valid());
        }
        v["path"] = "unexpected".into();
        assert!(serde_json::from_value::<Keep>(v).is_err());
    }
}
