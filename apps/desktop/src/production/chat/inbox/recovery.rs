//! Losing a page cursor breaks the chain of deletion and ban notices.
//! Retain only bounded identity markers until the first replacement page.
use super::{Identity, Inbox, MAX_AGE, Row};

pub(super) struct Prior {
    pub(super) key: Identity,
    posted_ms: i64,
    held: bool,
    screen_reply: bool,
}

impl Inbox {
    pub(in crate::production::chat) fn cursor(&self) -> u64 {
        self.accepted.saturating_add(self.restored)
    }

    pub(in crate::production::chat) fn cursor_lost(&mut self) {
        let markers = self
            .pending
            .iter()
            .map(|r| (r, false))
            .chain(self.hold.rows.iter().map(|r| (r, true)))
            .map(|(row, held)| {
                (
                    row.key.message,
                    Prior {
                        key: row.key,
                        posted_ms: row.posted_ms,
                        held,
                        screen_reply: row.screen_reply,
                    },
                )
            })
            .collect();
        // Retire the selected answer, ballot and visible rows immediately.
        // Keep replay protection, bans, local mutes and hold rules intact.
        self.clear();
        self.gaps += 1;
        self.recheck = markers;
    }

    pub(super) fn finish_recheck(&mut self) {
        self.discarded += self.recheck.len() as u64;
        self.recheck.clear();
    }

    pub(super) fn restore(
        &mut self,
        old: Prior,
        identity: Identity,
        author: String,
        text: String,
        now: i64,
    ) {
        if old.key.author != identity.author
            || old.key.at < now - MAX_AGE
            || self.muted.reject(identity.author)
        {
            self.discarded += 1;
            return;
        }
        // An old click, card or shortlist position cannot transfer to a
        // newly observed question. An earlier manual hold is still binding.
        let row = Row {
            serial: self.cursor(),
            priority: None,
            screen_reply: old.screen_reply,
            posted_ms: old.posted_ms,
            received: std::time::Instant::now(),
            key: old.key,
            author,
            text,
            at: old.key.at,
        };
        let admitted = if old.held {
            self.hold.push(row)
        } else {
            self.offer(row)
        };
        if admitted {
            self.restored += 1;
        } else {
            self.discarded += 1;
        }
    }
}
