//! Local, pre-selection review. Held rows keep the original arrival and
//! provider identity, but cannot be selected until explicitly released.
use super::{Identity, Inbox, MAX_AGE, MAX_PENDING, Row, VecDeque};

const ROWS: usize = 40;
const TERMS: usize = 12;
const LENGTH: usize = 32;

#[derive(Default)]
pub(in crate::production::chat) struct Hold {
    pub all: bool,
    pub terms: Vec<String>,
    pub draft: String,
    pub rows: VecDeque<Row>,
    pub overflow: u64,
    pub note: &'static str,
    pub review: Option<super::super::moderation::Ticket>,
}

// Literal matching only. Fold full-width ASCII and ASCII case. Remove
// invisible separators but preserve punctuation and word boundaries.
fn normalize(text: &str) -> String {
    let mut key = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        let c = match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' => continue,
            c => c,
        };
        if c.is_whitespace() {
            space = !key.is_empty();
            continue;
        }
        if space {
            key.push(' ');
            space = false;
        }
        key.push(c.to_ascii_lowercase());
    }
    key
}

impl Hold {
    pub fn add(&mut self) -> Result<(), &'static str> {
        let term = normalize(&self.draft);
        if term.is_empty()
            || self.draft.chars().count() > LENGTH
            || self.draft.chars().any(char::is_control)
        {
            return Err("请输入 1 至 32 字的暂存词。");
        }
        if self.terms.contains(&term) {
            return Err("已经添加过该词。");
        }
        if self.terms.len() >= TERMS {
            return Err("每路最多 12 个词，请先移除一项。");
        }
        self.terms.push(term);
        self.draft.clear();
        Ok(())
    }
    pub(super) fn matches(&self, text: &str) -> bool {
        if self.all {
            return true;
        }
        if self.terms.is_empty() {
            return false;
        }
        let key = normalize(text);
        self.terms.iter().any(|term| key.contains(term))
    }
    pub(super) fn push(&mut self, row: Row) -> bool {
        if self.rows.len() >= ROWS {
            self.overflow = self.overflow.saturating_add(1);
            return false;
        }
        self.rows.push_back(row);
        true
    }
    pub(super) fn remove(&mut self, check: impl Fn(Identity) -> bool) -> u64 {
        let before = self.rows.len();
        self.rows.retain(|r| !check(r.key));
        (before - self.rows.len()) as u64
    }
}

impl Inbox {
    pub(in crate::production::chat) fn held(&self, serial: u64, now: i64) -> bool {
        self.hold
            .rows
            .iter()
            .any(|r| r.serial == serial && r.at >= now - MAX_AGE)
    }
    pub(in crate::production::chat) fn decide_held(
        &mut self,
        serial: u64,
        release: bool,
        now: i64,
    ) -> Result<(), &'static str> {
        self.expire(now);
        let index = self
            .hold
            .rows
            .iter()
            .position(|r| r.serial == serial && r.at >= now - MAX_AGE)
            .ok_or("评论已过期或已撤回。")?;
        // Approval must not push an unrelated question out of the queue.
        if release && self.pending.len() >= MAX_PENDING {
            return Err("待选区已满，请先处理其他评论。");
        }
        let row = self.hold.rows.remove(index).unwrap();
        if release {
            self.pending.push_back(row);
        } else {
            self.discarded += 1;
        }
        Ok(())
    }
}
