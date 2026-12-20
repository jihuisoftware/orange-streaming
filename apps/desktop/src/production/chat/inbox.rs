//! Per-broadcast moderation queue. Raw provider IDs never leave this module.
use orange_youtube::Event;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};

type Key = [u8; 32];
const MAX_PENDING: usize = 80;
const MAX_MARKERS: usize = 65536;
const MAX_AGE: i64 = 600;

#[derive(Clone, Copy)]
struct Identity {
    message: Key,
    author: Key,
    at: i64,
}
pub(super) struct Row {
    pub serial: u64,
    key: Identity,
    pub author: String,
    pub text: String,
    pub at: i64,
}
#[derive(Default)]
pub(super) struct Inbox {
    pub pending: VecDeque<Row>,
    pub accepted: u64,
    pub discarded: u64,
    pub gaps: u64,
    pub full: bool,
    seen: HashMap<Key, i64>,
    swept: i64,
    bans: HashMap<Key, i64>,
    selected: Option<Identity>,
    pub withdraw: bool,
}
fn key(s: &str) -> Key {
    Sha256::digest(s.as_bytes()).into()
}
impl Inbox {
    pub fn choose(&mut self, i: usize) {
        if let Some(row) = self.pending.remove(i) {
            self.selected = Some(row.key);
            self.withdraw = false;
        }
    }
    pub fn clear(&mut self) {
        self.pending.clear();
        self.withdraw |= self.selected.is_some();
        self.selected = None;
    }
    pub fn clear_through(&mut self, at: i64) {
        self.remove(|k| k.at <= at);
    }
    pub fn expire(&mut self, now: i64) {
        let before = self.pending.len();
        self.pending.retain(|p| p.at >= now - MAX_AGE);
        self.discarded += (before - self.pending.len()) as u64;
    }
    fn remove(&mut self, check: impl Fn(Identity) -> bool) {
        let before = self.pending.len();
        self.pending.retain(|row| !check(row.key));
        self.discarded += (before - self.pending.len()) as u64;
        if self.selected.is_some_and(check) {
            self.selected = None;
            self.withdraw = true;
        }
    }
    pub fn apply(&mut self, mut events: Vec<Event>, start: i64, now: i64) {
        self.expire(now);
        // EventSub forwards individual messages, so avoid scanning the entire
        // deduplication index on every notification.
        if now != self.swept {
            self.swept = now;
            self.seen.retain(|_, until| *until >= now);
            self.bans
                .retain(|_, until| until.saturating_add(MAX_AGE) >= now);
        }
        // An item deleted within this page must never evict an older
        // eligible message. Preserve relative order among the texts.
        events.sort_by_key(|event| matches!(event, Event::Text { .. }));
        for event in events {
            match event {
                Event::Text {
                    id,
                    author_id,
                    author,
                    text,
                    at,
                } => {
                    let at = at.timestamp();
                    let k = Identity {
                        message: key(&id),
                        author: key(&author_id),
                        at,
                    };
                    if at < start
                        || at < now - MAX_AGE
                        || at > now + 60
                        || self.seen.contains_key(&k.message)
                        || self.bans.get(&k.author).is_some_and(|until| at <= *until)
                    {
                        self.discarded += 1;
                        continue;
                    }
                    self.seen.insert(k.message, at + MAX_AGE);
                    if self.pending.len() >= MAX_PENDING {
                        self.pending.pop_front();
                        self.discarded += 1;
                    }
                    self.pending.push_back(Row {
                        serial: self.accepted,
                        key: k,
                        author,
                        text,
                        at,
                    });
                    self.accepted += 1;
                }
                Event::Remove(id) => {
                    let id = key(&id);
                    self.seen.insert(id, now + MAX_AGE + 60);
                    self.remove(|k| k.message == id);
                }
                Event::Ban {
                    author_id,
                    at,
                    seconds,
                } => {
                    let author = key(&author_id);
                    let until =
                        seconds.map_or(i64::MAX, |n| at.timestamp().saturating_add(i64::from(n)));
                    self.bans
                        .entry(author)
                        .and_modify(|old| *old = (*old).max(until))
                        .or_insert(until);
                    self.remove(|k| k.author == author && k.at <= until);
                }
            }
            if self.seen.len() + self.bans.len() >= MAX_MARKERS {
                // Never make a replay eligible just to keep polling.
                self.clear();
                self.full = true;
                break;
            }
        }
    }
}
