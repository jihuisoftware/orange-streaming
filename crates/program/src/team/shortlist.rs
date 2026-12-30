//! Ordering shared by the local inbox and team console. The queue stores
//! only references to pending rows. It never holds a second copy of text.
pub mod topics;
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 20;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Add,
    Remove,
    First,
    Earlier,
    Later,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub revision: i64,
    pub ids: Vec<i64>,
}

impl Change {
    pub fn key(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
            Self::First => "first",
            Self::Earlier => "earlier",
            Self::Later => "later",
        }
    }

    /// Reject stale, duplicate and no-op edits before changing the order.
    pub fn apply<T: Copy + Eq>(self, ids: &mut Vec<T>, id: T) -> bool {
        if ids.len() > LIMIT || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return false;
        }
        let index = ids.iter().position(|item| *item == id);
        match (self, index) {
            (Self::Add, None) if ids.len() < LIMIT => ids.push(id),
            (Self::Remove, Some(i)) => {
                ids.remove(i);
            }
            (Self::First, Some(i)) if i > 0 => ids[..=i].rotate_right(1),
            (Self::Earlier, Some(i)) if i > 0 => ids.swap(i - 1, i),
            (Self::Later, Some(i)) if i + 1 < ids.len() => ids.swap(i, i + 1),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AudienceFeed, AudienceOp};
    use super::*;
    use serde_json::json;
    #[test]
    fn shortlist_bounds_stale_keys_and_neighbours() {
        let mut ids = (1..=LIMIT).collect();
        assert!(!Change::Add.apply(&mut ids, LIMIT + 1));
        assert!(Change::Remove.apply(&mut ids, 3));
        assert!(!Change::Add.apply(&mut ids, 4));
        assert!(Change::Add.apply(&mut ids, 3));
        assert!(Change::First.apply(&mut ids, 3));
        assert_eq!(&ids[..4], &[3, 1, 2, 4]);
        assert!(!Change::Earlier.apply(&mut ids, 3));
        assert!(!Change::Later.apply(&mut ids, LIMIT));
        assert!(Change::Later.apply(&mut ids, 3));
        assert!(Change::Earlier.apply(&mut ids, 2));
        assert_eq!(ids, (1..=LIMIT).collect::<Vec<_>>());
        let mut duplicate = vec![1, 1, 2];
        assert!(!Change::Remove.apply(&mut duplicate, 1));
        assert_eq!(duplicate, [1, 1, 2]);
    }
    #[test]
    fn shortlist_older_feeds_and_private_protocol_fields() {
        let old = json!({"video":"v","state":"live","reason":"","online":true,"received":2,"discarded":0,"gaps":0,"pending":[],"selected":[]});
        let feed: AudienceFeed = serde_json::from_value(old).unwrap();
        assert!(feed.shortlist.is_none());
        let mut request = json!({"kind":"shortlist","comment":42,"change":"earlier","expected":{"revision":1,"ids":[41,42]}});
        let op: AudienceOp = serde_json::from_value(request.clone()).unwrap();
        assert_eq!(serde_json::to_value(op).unwrap(), request);
        request["expected"]["text"] = "private".into();
        assert!(serde_json::from_value::<AudienceOp>(request).is_err());
    }
}
