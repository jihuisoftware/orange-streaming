//! Per-broadcast moderation queue. Raw provider IDs never leave this module.
mod hold;
mod muting;
mod pace;
mod recovery;
mod votes;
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
    pub priority: Option<usize>,
    pub screen_reply: bool,
    pub posted_ms: i64,
    pub received: std::time::Instant,
    key: Identity,
    pub author: String,
    pub text: String,
    pub at: i64,
}
impl Row {
    pub(super) fn account(&self) -> [u8; 32] {
        self.key.author
    }
}
#[derive(Default)]
pub(super) struct Inbox {
    votes: Option<votes::Ballots>,
    pub pace: pace::Pace,
    muted: muting::Muted,
    pub hold: hold::Hold,
    pub room: String,
    pub pending: VecDeque<Row>,
    pub accepted: u64,
    pub discarded: u64,
    pub gaps: u64,
    restored: u64,
    recheck: HashMap<Key, recovery::Prior>,
    pub full: bool,
    seen: HashMap<Key, i64>,
    swept: i64,
    bans: HashMap<Key, i64>,
    selected: Option<(Identity, u64, u64)>,
    pub withdraw: Option<u64>,
}
fn key(room: &str, s: &str) -> Key {
    // Keep replay and moderation markers across reconnects without sharing
    // a ban or message ID with another room on the same destination.
    Sha256::new()
        .chain_update(room.as_bytes())
        .chain_update([0])
        .chain_update(s.as_bytes())
        .finalize()
        .into()
}
/// Account markers stay inside the inbox. One account has one vote in
/// the ranking per destination, independent of its display name.
pub(super) fn topics(
    rows: &[(super::RowId, &Row)],
    sources: &std::collections::BTreeMap<usize, super::Source>,
    now: i64,
) -> Vec<orange_program::team::shortlist::topics::Group<(super::RowId, u64)>> {
    orange_program::team::shortlist::topics::group(rows.iter().filter_map(|&(id, row)| {
        let source = sources.get(&id.target)?;
        (source.connected() && row.at >= now - MAX_AGE).then_some((
            (id, source.poll_epoch),
            (id.target, row.key.author),
            row.text.as_str(),
        ))
    }))
}

impl Inbox {
    pub fn available(&self, serial: u64, now: i64) -> bool {
        self.pending
            .iter()
            .any(|r| r.serial == serial && r.at >= now - MAX_AGE)
            || self
                .selected
                .is_some_and(|(identity, _, seq)| seq == serial && identity.at >= now - MAX_AGE)
    }
    pub fn selected(&self, number: u64) -> bool {
        self.selected.is_some_and(|(_, id, _)| id == number)
    }
    pub fn choose(&mut self, i: usize, number: u64) {
        if let Some(row) = self.pending.remove(i) {
            self.selected = Some((row.key, number, row.serial));
        }
    }
    pub fn clear(&mut self) {
        self.end_poll();
        self.finish_recheck();
        self.pending.clear();
        self.hold.rows.clear();
        if let Some((_, number, _)) = self.selected.take() {
            self.withdraw = Some(number);
        }
    }
    pub fn clear_through(&mut self, at: i64) {
        self.remove(|k| k.at <= at);
    }
    pub fn expire(&mut self, now: i64) {
        let before = self.pending.len();
        self.pending.retain(|p| p.at >= now - MAX_AGE);
        self.discarded += self.hold.remove(|k| k.at < now - MAX_AGE);
        self.discarded += (before - self.pending.len()) as u64;
    }
    fn remove(&mut self, check: impl Fn(Identity) -> bool) {
        if let Some(votes) = &mut self.votes {
            votes.remove(&check);
        }
        self.remove_questions(check);
    }
    fn remove_questions(&mut self, check: impl Fn(Identity) -> bool) {
        let before = self.pending.len();
        self.recheck.retain(|_, item| !check(item.key));
        self.pending.retain(|row| !check(row.key));
        self.discarded += self.hold.remove(&check);
        self.discarded += (before - self.pending.len()) as u64;
        if let Some((k, number, _)) = self.selected
            && check(k)
        {
            self.selected = None;
            self.withdraw = Some(number);
        }
    }
    fn offer(&mut self, row: Row) -> bool {
        if self.hold.matches(&row.text) {
            return self.hold.push(row);
        }
        if self.pending.len() >= MAX_PENDING {
            // Only ordinary traffic yields to a new arrival.
            let Some(index) = self.pending.iter().position(|r| r.priority.is_none()) else {
                return false;
            };
            self.pending.remove(index);
            self.discarded += 1;
        }
        self.pending.push_back(row);
        true
    }
    pub fn apply(&mut self, mut events: Vec<Event>, start: i64, now: i64) {
        self.expire(now);
        // EventSub forwards individual messages, so avoid scanning the entire
        // deduplication index on every notification.
        if now != self.swept {
            self.swept = now;
            self.pace.expire(now);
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
                    let at_ms = at.timestamp_millis();
                    let at = at.timestamp();
                    let k = Identity {
                        message: key(&self.room, &id),
                        author: key(&self.room, &author_id),
                        at,
                    };
                    let prior = self.recheck.remove(&k.message);
                    if at < start
                        || at < now - MAX_AGE
                        || at > now + 60
                        || (prior.is_none() && self.seen.contains_key(&k.message))
                        || self.bans.get(&k.author).is_some_and(|until| at <= *until)
                    {
                        self.discarded += 1;
                        continue;
                    }
                    if let Some(old) = prior {
                        self.restore(old, k, author, text, now);
                        continue;
                    }
                    self.seen.insert(k.message, at + MAX_AGE);
                    // Count exact ballots without flooding the moderation queue
                    // or retaining the author's name. Keep normal dedup limits.
                    if self
                        .votes
                        .as_mut()
                        .is_some_and(|v| v.receive(k, at_ms, &text))
                    {
                        self.accepted += 1;
                    } else if self.muted.reject(k.author) {
                        // A local mute filters ordinary questions. Keep the replay
                        // marker, and keep valid votes independent of this choice.
                        self.discarded += 1;
                    } else if !self.pace.admit(k.author, now) {
                        // The message is already in the replay index. Never
                        // re-admit a throttled item from a subsequent page.
                        self.discarded += 1;
                    } else {
                        let row = Row {
                            posted_ms: at_ms,
                            serial: self.cursor(),
                            priority: None,
                            screen_reply: false,
                            received: std::time::Instant::now(),
                            key: k,
                            author,
                            text,
                            at,
                        };
                        if self.offer(row) {
                            self.accepted += 1;
                        } else {
                            self.discarded += 1;
                        }
                    }
                }
                Event::Remove(id) => {
                    let id = key(&self.room, &id);
                    self.seen.insert(id, now + MAX_AGE + 60);
                    self.remove(|k| k.message == id);
                }
                Event::Ban {
                    author_id,
                    at,
                    seconds,
                } => {
                    let author = key(&self.room, &author_id);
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
        self.finish_recheck();
    }
}
