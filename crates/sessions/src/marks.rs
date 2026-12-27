//! Private operator bookmarks. The recording writer supplies the path and
//! segment clock. Only the authenticated control request supplies the label.
use super::{Reporter, Transaction, Work, mpsc, params};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

pub const LIMIT: u32 = 4096;
pub const MAX_NOTE: usize = 60;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS recording_marks(
 session TEXT NOT NULL, number INTEGER NOT NULL, path TEXT NOT NULL,
 run INTEGER NOT NULL, part INTEGER NOT NULL, at_ms INTEGER NOT NULL,
 category TEXT NOT NULL, note TEXT NOT NULL,
 PRIMARY KEY(session,number),
 FOREIGN KEY(session,path) REFERENCES local_recordings(session,path));";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    Highlight,
    Interaction,
    Product,
    Review,
}
impl Category {
    pub const ALL: [Self; 4] = [
        Self::Highlight,
        Self::Interaction,
        Self::Product,
        Self::Review,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Highlight => "精彩",
            Self::Interaction => "互动",
            Self::Product => "商品",
            Self::Review => "待复查",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Highlight => "highlight",
            Self::Interaction => "interaction",
            Self::Product => "product",
            Self::Review => "review",
        }
    }
}

// Consume the expected revision once per session, including failed writes.
// A delayed retry must never bookmark a different point in the recording.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub seen_ms: u64,
    pub run: u64,
    pub part: u32,
    pub category: Category,
    #[serde(default)]
    pub note: String,
}
fn valid_note(note: &str) -> bool {
    note.chars().count() <= MAX_NOTE
        && !note.chars().any(|c| {
            c.is_control()
                || matches!(c,'\u{2028}'|'\u{2029}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}
impl Request {
    pub fn valid(&self) -> bool {
        self.version < LIMIT && self.run > 0 && self.part > 0 && valid_note(&self.note)
    }
}

pub struct Mark {
    pub number: u32,
    pub path: String,
    pub run: u64,
    pub part: u32,
    pub at_ms: u64,
    pub category: Category,
    pub note: String,
}

impl Reporter {
    /// A full or disconnected journal must never delay the media writer.
    /// A positive acknowledgement follows the SQLite commit.
    pub fn bookmark(
        &self,
        request: Request,
        path: String,
        at_ms: u64,
    ) -> Option<mpsc::Receiver<bool>> {
        if !request.valid()
            || path.is_empty()
            || request.run > i64::MAX as u64
            || at_ms > u64::from(u32::MAX)
            || !self.status().0
        {
            return None;
        }
        let mark = Mark {
            number: request.version + 1,
            path,
            run: request.run,
            part: request.part,
            at_ms,
            category: request.category,
            note: request.note.trim().to_owned(),
        };
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx.try_send(Work::Bookmark(mark, tx)).ok()?;
        Some(rx)
    }
}
pub(super) fn save(tx: &Transaction<'_>, session: &str, m: Mark) -> rusqlite::Result<bool> {
    // The first file observation is enqueued before the segment is exposed.
    // If that observation was lost, do not create a dangling marker.
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO recording_marks(session,number,path,run,part,at_ms,category,note)
        SELECT r.session,?2,r.path,?4,?5,?6,?7,?8 FROM local_recordings r
        WHERE r.session=?1 AND r.path=?3 AND NOT EXISTS(
          SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path)",
        params![
            session,
            m.number,
            m.path,
            m.run,
            m.part,
            m.at_ms,
            m.category.key(),
            m.note
        ],
    )?;
    Ok(inserted == 1)
}

pub(super) fn load(tx: &Transaction<'_>, session: &str) -> rusqlite::Result<Vec<Mark>> {
    let mut q = tx.prepare(
        "SELECT number,path,run,part,at_ms,category,note
        FROM recording_marks WHERE session=?1 ORDER BY number DESC LIMIT ?2",
    )?;
    q.query_map(params![session, LIMIT], |r| {
        let name: String = r.get(5)?;
        let Some(category) = Category::ALL.into_iter().find(|c| c.key() == name) else {
            return Ok(None);
        };
        let note: String = r.get(6)?;
        if !valid_note(&note) {
            return Ok(None);
        }
        Ok(Some(Mark {
            number: r.get(0)?,
            path: r.get(1)?,
            run: r.get(2)?,
            part: r.get(3)?,
            at_ms: r.get(4)?,
            category,
            note,
        }))
    })?
    .filter_map(|m| m.transpose())
    .collect()
}
