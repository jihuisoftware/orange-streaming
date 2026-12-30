//! Source-local question filtering. A mute retains no display name, raw
//! provider identifier or message text. The ticket is meaningful only here.
use super::{HashMap, Inbox, Key, MAX_AGE};
use std::time::Instant;

const LIMIT: usize = 64;
#[derive(Clone, Copy)]
pub(in crate::production::chat) struct Entry {
    pub number: u64,
    pub since: Instant,
    pub filtered: u64,
}
#[derive(Default)]
pub(super) struct Muted(HashMap<Key, Entry>);

impl Muted {
    pub(super) fn reject(&mut self, key: Key) -> bool {
        if let Some(entry) = self.0.get_mut(&key) {
            entry.filtered = entry.filtered.saturating_add(1);
            true
        } else {
            false
        }
    }
}

impl Inbox {
    fn author(&self, serial: u64, now: i64) -> Option<Key> {
        let cutoff = now.saturating_sub(MAX_AGE);
        self.pending
            .iter()
            .find(|r| r.serial == serial && r.at >= cutoff)
            .map(|r| r.key.author)
            .or_else(|| {
                self.selected
                    .filter(|(id, _, seq)| *seq == serial && id.at >= cutoff)
                    .map(|(id, _, _)| id.author)
            })
    }
    pub(in crate::production::chat) fn selected_serial(&self, number: u64) -> Option<u64> {
        self.selected
            .filter(|(_, n, _)| *n == number)
            .map(|(_, _, serial)| serial)
    }
    pub(in crate::production::chat) fn held_for(&self, serial: u64, now: i64) -> usize {
        self.author(serial, now).map_or(0, |author| {
            self.hold
                .rows
                .iter()
                .filter(|row| row.key.author == author)
                .count()
        })
    }
    // Return the affected questions, shortlist entries and selection number.
    pub(in crate::production::chat) fn mute_impact(
        &self,
        serial: u64,
        now: i64,
    ) -> Option<(usize, usize, Option<u64>)> {
        let author = self.author(serial, now)?;
        let mut rows = 0;
        let mut ranked = 0;
        for row in self.pending.iter().filter(|r| r.key.author == author) {
            rows += 1;
            ranked += usize::from(row.priority.is_some());
        }
        Some((
            rows,
            ranked,
            self.selected
                .filter(|(id, _, _)| id.author == author)
                .map(|(_, n, _)| n),
        ))
    }
    pub(in crate::production::chat) fn mute(
        &mut self,
        serial: u64,
        now: i64,
    ) -> Result<u64, &'static str> {
        let author = self
            .author(serial, now)
            .ok_or("原评论已过期或撤回，请重新选择。")?;
        if self.muted.0.len() >= LIMIT {
            return Err("此路已屏蔽 64 个账号，请先解除一项。");
        }
        let number = serial.checked_add(1).ok_or("评论编号已用完。")?;
        self.muted.0.insert(
            author,
            Entry {
                number,
                since: Instant::now(),
                filtered: 0,
            },
        );
        self.remove_questions(|id| id.author == author);
        Ok(number)
    }
    pub(in crate::production::chat) fn mutes(&self) -> Vec<Entry> {
        let mut items = self.muted.0.values().copied().collect::<Vec<_>>();
        items.sort_unstable_by_key(|e| std::cmp::Reverse((e.since, e.number)));
        items
    }
    pub(in crate::production::chat) fn unmute(&mut self, number: u64) {
        self.muted.0.retain(|_, entry| entry.number != number);
    }
    pub(in crate::production::chat) fn reset_local_filters(&mut self) {
        self.hold = Default::default();
        self.muted.0.clear();
    }
}
