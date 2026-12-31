//! Local replay files have a separate lifetime from recording segments.
//! They belong to a session but never participate in rolling retention.
use super::{Reporter, Transaction, Work, mpsc, params};
use serde::{Deserialize, Serialize};

pub const WINDOWS: [u32; 4] = [10, 15, 30, 60];
/// Future seconds included in the selected replay window.
pub const POST_ROLL: [u32; 5] = [2, 5, 10, 15, 30];
pub const LIMIT: u32 = 4096;
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS instant_replays(
 session TEXT NOT NULL REFERENCES broadcasts(id), number INTEGER NOT NULL,
 run INTEGER NOT NULL, path TEXT NOT NULL, duration_ms INTEGER NOT NULL,
 bytes INTEGER NOT NULL, frames INTEGER NOT NULL, requested_seconds INTEGER NOT NULL,
 PRIMARY KEY(session, number), UNIQUE(session,path));";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub run: u64,
    pub revision: u64,
    pub seen_ms: u64,
    pub operation: Operation,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Enable { seconds: u32 },
    Disable,
    Save,
    SaveAfter { seconds: u32 },
    CancelAfter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub number: u32,
    pub run: u64,
    pub path: String,
    pub duration_ms: u64,
    pub bytes: u64,
    pub frames: u64,
    pub requested_seconds: u32,
}

impl Reporter {
    /// The dedicated clip writer submits only a fully published file.
    pub fn saved_clip(&self, clip: Clip) -> Option<mpsc::Receiver<bool>> {
        if !(1..=LIMIT).contains(&clip.number)
            || clip.run == 0
            || clip.run > i64::MAX as u64
            || clip.path.is_empty()
            || !WINDOWS.contains(&clip.requested_seconds)
            || [clip.bytes, clip.frames, clip.duration_ms]
                .iter()
                .any(|&n| n == 0 || n > i64::MAX as u64)
            || !self.status().0
        {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx.try_send(Work::Replay(clip, tx)).ok()?;
        Some(rx)
    }
}
pub(super) fn save(tx: &Transaction<'_>, session: &str, c: Clip) -> rusqlite::Result<bool> {
    let rows = tx.execute(
        "INSERT OR IGNORE INTO instant_replays
        (session,number,run,path,duration_ms,bytes,frames,requested_seconds)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            session,
            c.number,
            c.run,
            c.path,
            c.duration_ms,
            c.bytes,
            c.frames,
            c.requested_seconds
        ],
    )?;
    Ok(rows == 1)
}
pub(super) fn load(tx: &Transaction<'_>, session: &str) -> rusqlite::Result<Vec<Clip>> {
    let mut q = tx.prepare(
        "SELECT number,run,path,duration_ms,bytes,frames,requested_seconds
        FROM instant_replays WHERE session=?1 ORDER BY number DESC LIMIT ?2",
    )?;
    q.query_map(params![session, LIMIT], |r| {
        Ok(Clip {
            number: r.get(0)?,
            run: r.get(1)?,
            path: r.get(2)?,
            duration_ms: r.get(3)?,
            bytes: r.get(4)?,
            frames: r.get(5)?,
            requested_seconds: r.get(6)?,
        })
    })?
    .collect()
}
