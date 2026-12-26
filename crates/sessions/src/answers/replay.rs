//! Operator review of a particular answer on a recording after the show.
//! This data never updates the live connection or its viewer checks.
use crate::{Result, db, now};
use orange_program::viewing::Receiver;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Write, path::Path};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS answer_programme(
    session TEXT NOT NULL,generation INTEGER NOT NULL,
    start_sample INTEGER NOT NULL, samples INTEGER NOT NULL,
    PRIMARY KEY(session,generation),
    FOREIGN KEY(session,generation) REFERENCES studio_answers(session,generation));
CREATE TABLE IF NOT EXISTS answer_replays(
    seq INTEGER PRIMARY KEY,session TEXT NOT NULL,generation INTEGER NOT NULL,
    request_id TEXT NOT NULL,at INTEGER NOT NULL,platform INTEGER NOT NULL,
    previous INTEGER REFERENCES answer_replays(seq),contents TEXT NOT NULL,
    UNIQUE(session,request_id),
    FOREIGN KEY(session,generation) REFERENCES studio_answers(session,generation));
CREATE INDEX IF NOT EXISTS answer_replay_lookup ON answer_replays(session,generation,platform,seq);";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Programme {
    pub start_sample_48k: i64,
    pub samples: i64,
}
impl Programme {
    pub(super) fn new(start: i64, samples: i64) -> Option<Self> {
        (start >= 0 && samples > 0 && start.checked_add(samples).is_some()).then_some(Self {
            start_sample_48k: start,
            samples,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Complete,
    Partial,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub receiver: Receiver,
    pub picture: bool,
    pub reply: Reply,
    /// Operator-supplied time on this particular playback, not the programme clock.
    pub position_ms: Option<u64>,
    pub evidence_sha256: Option<String>,
}

impl Finding {
    fn valid(&self) -> bool {
        self.position_ms.is_none_or(|t| t <= i64::MAX as u64)
            && self
                .evidence_sha256
                .as_deref()
                .is_none_or(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub room: i64,
    pub session: String,
    pub number: i64,
    pub generation: i64,
    pub destination: String,
    pub connection: i64,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub key: Key,
    pub request_id: String,
    pub previous: Option<i64>,
    pub finding: Finding,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Receipt {
    pub sequence: i64,
    pub at_utc: String,
    pub previous: Option<i64>,
    pub finding: Finding,
}

const SELECT:&str="SELECT r.seq,strftime('%Y-%m-%d %H:%M:%f',r.at/1000.0,'unixepoch'),r.previous,r.contents,r.platform,r.generation
    FROM answer_replays r WHERE r.session=?1";
fn receipt(row: &rusqlite::Row<'_>) -> Result<Receipt> {
    let finding: Finding = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
    let seq: i64 = row.get(0)?;
    let previous: Option<i64> = row.get(2)?;
    if !finding.valid()
        || (finding.receiver == Receiver::PlatformPlayer) != row.get::<_, bool>(4)?
        || seq <= 0
        || previous.is_some_and(|p| p <= 0 || p >= seq)
    {
        return Err("Invalid answer replay record".into());
    }
    Ok(Receipt {
        sequence: seq,
        at_utc: row.get(1)?,
        previous,
        finding,
    })
}

pub(super) fn latest(
    tx: &Transaction<'_>,
    session: &str,
    generation: i64,
    platform: bool,
) -> Result<Option<Receipt>> {
    let mut stmt = tx.prepare_cached(&format!(
        "{SELECT} AND r.generation=?2 AND r.platform=?3 ORDER BY r.seq DESC LIMIT 1"
    ))?;
    let mut rows = stmt.query(params![session, generation, platform])?;
    rows.next()?.map(receipt).transpose()
}

/// Compare against the receipt visible when the operator opened the form.
/// Concurrent corrections cannot silently overwrite one another. A retry
/// of the exact same request is still safe after another correction.
pub fn save(dir: &Path, request: &Request) -> Result<Receipt> {
    let k = &request.key;
    let f = &request.finding;
    if request.request_id.len() != 32
        || !request.request_id.bytes().all(|b| b.is_ascii_hexdigit())
        || !f.valid()
        || k.number <= 0
        || k.connection <= 0
        || k.generation <= 0
    {
        return Err("Invalid replay observation".into());
    }
    let mut conn = db(dir)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = tx
        .query_row(
            "SELECT 1 FROM studio_answers a JOIN broadcasts b ON b.id=a.session
         JOIN broadcast_platforms p ON p.session=a.session AND p.id=a.destination
         WHERE b.room_id=?1 AND a.session=?2 AND a.generation=?3 AND a.number=?4
         AND a.destination=?5 AND a.connection=?6 AND b.ended IS NOT NULL
         AND a.state='finished' AND a.approved IS NOT NULL
         AND p.platform IN ('youtube','twitch')",
            params![
                k.room,
                k.session,
                k.generation,
                k.number,
                k.destination,
                k.connection
            ],
            |_| Ok(()),
        )
        .optional()?;
    if found.is_none() {
        return Err("No matching completed and approved answer in a closed session".into());
    }
    let by_request = |tx: &Transaction<'_>| -> Result<Option<Receipt>> {
        let mut stmt = tx.prepare_cached(&format!("{SELECT} AND r.request_id=?2"))?;
        let mut rows = stmt.query(params![k.session, request.request_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let old = receipt(row)?;
        if k.generation != row.get::<_, i64>(5)?
            || old.finding != *f
            || old.previous != request.previous
        {
            return Err("Replay request ID conflict".into());
        }
        Ok(Some(old))
    };
    if let Some(saved) = by_request(&tx)? {
        return Ok(saved);
    }
    let platform = f.receiver == Receiver::PlatformPlayer;
    let last = latest(&tx, &k.session, k.generation, platform)?;
    if last.as_ref().map(|v| v.sequence) != request.previous {
        return Err("A newer replay observation is already on file".into());
    }
    tx.execute(
        "INSERT INTO answer_replays(session,generation,request_id,at,platform,previous,contents)
        VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            k.session,
            k.generation,
            request.request_id,
            now(),
            platform,
            request.previous,
            serde_json::to_string(f)?
        ],
    )?;
    let saved = by_request(&tx)?.ok_or("Missing replay receipt")?;
    tx.commit()?;
    Ok(saved)
}

/// One compact view for the whole show, independent of the current page.
/// Only the latest observation per receiver counts. A loopback label, a
/// controlled listener and a programme completion are never platform proof.
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Summary {
    pub selections: u64,
    pub completed_approved: u64,
    pub controlled_reviewed: u64,
    pub platform_reviewed: u64,
    pub platform_picture_and_full_reply: u64,
}

pub(crate) fn summary(tx: &Transaction<'_>, session: &str) -> Result<Summary> {
    let mut stmt=tx.prepare(
        "SELECT a.state='finished' AND a.approved IS NOT NULL,p.loopback,
          (SELECT r.contents FROM answer_replays r WHERE r.session=a.session AND r.generation=a.generation AND r.platform=1 ORDER BY r.seq DESC LIMIT 1),
          EXISTS(SELECT 1 FROM answer_replays r WHERE r.session=a.session AND r.generation=a.generation AND r.platform=0)
         FROM studio_answers a LEFT JOIN progress_sources p ON p.session=a.session AND p.id=a.destination
         WHERE a.session=?1")?;
    let mut s = Summary::default();
    let mut rows = stmt.query([session])?;
    while let Some(row) = rows.next()? {
        s.selections += 1;
        if !row.get::<_, bool>(0)? {
            continue;
        }
        s.completed_approved += 1;
        s.controlled_reviewed += u64::from(row.get::<_, bool>(3)?);
        if row.get::<_, Option<bool>>(1)? == Some(false)
            && let Some(text) = row.get::<_, Option<String>>(2)?
        {
            let f: Finding = serde_json::from_str(&text)?;
            if !f.valid() || f.receiver != Receiver::PlatformPlayer {
                return Err("Invalid platform replay record".into());
            }
            s.platform_reviewed += 1;
            s.platform_picture_and_full_reply += u64::from(f.picture && f.reply == Reply::Complete);
        }
    }
    Ok(s)
}

pub(crate) fn export(
    tx: &Transaction<'_>,
    session: &str,
    aliases: &HashMap<String, String>,
    out: &mut impl Write,
) -> Result<()> {
    let totals = summary(tx, session)?;
    if totals.selections == 0 {
        return Ok(());
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({"type":"answer_replay_summary","stats":totals})
    )?;
    let mut stmt=tx.prepare("SELECT r.seq,strftime('%Y-%m-%d %H:%M:%f',r.at/1000.0,'unixepoch'),r.previous,r.contents,r.platform,r.generation,
        a.number,a.destination,a.connection,p.loopback
        FROM answer_replays r JOIN studio_answers a ON a.session=r.session AND a.generation=r.generation
        LEFT JOIN progress_sources p ON p.session=a.session AND p.id=a.destination
        WHERE r.session=?1 ORDER BY r.seq")?;
    let mut rows = stmt.query([session])?;
    while let Some(row) = rows.next()? {
        let item = receipt(row)?;
        let destination = aliases
            .get(row.get_ref(7)?.as_str()?)
            .ok_or("Unknown answer target")?;
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"answer_replay","sequence":item.sequence,"previous":item.previous,
            "at_utc":item.at_utc,"generation":row.get::<_,i64>(5)?,"number":row.get::<_,i64>(6)?,"destination":destination,
            "connection":row.get::<_,i64>(8)?,"loopback":row.get::<_,Option<bool>>(9)?,
            "receiver":item.finding.receiver,"picture":item.finding.picture,"reply":item.finding.reply,
            "position_ms":item.finding.position_ms,"has_evidence":item.finding.evidence_sha256.is_some()})
        )?;
    }
    Ok(())
}
