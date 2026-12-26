//! Retain only scoped message and author hashes for the duration of a poll.
//! Queue eviction, scrolling or skipping a comment must not change a vote.
use super::{HashMap, Identity, Inbox, Key};
use orange_program::scene::card::poll::{MAX_CHOICES, MAX_VOTERS};

struct Vote {
    key: Identity,
    choice: usize,
}
pub(super) struct Ballots {
    start_ms: i64,
    end_ms: i64,
    choices: usize,
    by_author: HashMap<Key, Vote>,
    counts: [u32; MAX_CHOICES],
    overflow: bool,
}

impl Ballots {
    pub(super) fn receive(&mut self, key: Identity, at_ms: i64, text: &str) -> bool {
        let index = match text.trim() {
            "1" | "１" => 0,
            "2" | "２" => 1,
            "3" | "３" => 2,
            "4" | "４" => 3,
            _ => return false,
        };
        if index >= self.choices
            || !(self.start_ms..self.end_ms).contains(&at_ms)
            || at_ms > chrono::Utc::now().timestamp_millis()
        {
            return false;
        }
        let full = self.by_author.len() >= MAX_VOTERS as usize;
        if let std::collections::hash_map::Entry::Vacant(slot) = self.by_author.entry(key.author) {
            if full {
                self.overflow = true;
            } else {
                slot.insert(Vote { key, choice: index });
                self.counts[index] += 1;
            }
        }
        true
    }

    pub(super) fn remove(&mut self, check: &impl Fn(Identity) -> bool) {
        self.by_author.retain(|_, vote| {
            if check(vote.key) {
                self.counts[vote.choice] -= 1;
                false
            } else {
                true
            }
        });
    }
}

impl Inbox {
    pub(in crate::production::chat) fn start_poll(
        &mut self,
        start_ms: i64,
        end_ms: i64,
        choices: usize,
    ) {
        self.votes = Some(Ballots {
            start_ms,
            end_ms,
            choices,
            by_author: HashMap::new(),
            counts: [0; MAX_CHOICES],
            overflow: false,
        });
    }

    pub(in crate::production::chat) fn close_poll(&mut self, at_ms: i64) {
        if let Some(v) = &mut self.votes {
            v.end_ms = v.end_ms.min(at_ms);
        }
    }

    pub(in crate::production::chat) fn totals(&self) -> Result<&[u32], &'static str> {
        let v = self.votes.as_ref().ok_or("投票来源已变化")?;
        if v.overflow {
            return Err("单路有效人数超过 4096，已取消投票");
        }
        Ok(&v.counts[..v.choices])
    }

    pub(in crate::production::chat) fn end_poll(&mut self) {
        self.votes = None;
    }
}
