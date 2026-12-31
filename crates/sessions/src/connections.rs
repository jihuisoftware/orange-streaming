//! Track actual media sends separately from operator observations. The
//! reporter may lag the UI: a viewer check can be committed before the
//! first send report. Neither side may overwrite the other's fields.
use super::{Observation, Result};
use orange_program::viewing::{Check, NetworkPath, Receiver};
#[cfg(test)]
mod tests;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;
use serde_json::Value;
use std::io::Write;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS output_connections(
 session TEXT NOT NULL,id TEXT NOT NULL,connection INTEGER NOT NULL,
 first_report_ms INTEGER,last_progress_ms INTEGER,closed_ms INTEGER,
 media_bytes INTEGER NOT NULL DEFAULT 0,
 platform_seq INTEGER REFERENCES viewer_checks(seq),
 controlled_seq INTEGER REFERENCES viewer_checks(seq),
 PRIMARY KEY(session,id,connection),
 FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id)
);
CREATE TABLE IF NOT EXISTS output_network_paths(
 session TEXT NOT NULL,id TEXT NOT NULL,connection INTEGER NOT NULL,stats TEXT NOT NULL,
 PRIMARY KEY(session,id,connection),
 FOREIGN KEY(session,id,connection) REFERENCES output_connections(session,id,connection) ON DELETE CASCADE
);";

pub(super) struct Sample {
    pub(super) number: i64,
    pub(super) closed: bool,
    network: Option<NetworkPath>,
    runs: Option<Box<super::trial::tracks::Update>>,
}
impl Sample {
    pub fn read(v: &Value) -> Option<Self> {
        let closed = v["completed_bytes"].is_u64();
        let number = if closed {
            v["completed_connection"].as_i64()?
        } else if v["state"] == "sending" {
            v["connection"].as_i64()?
        } else {
            return None;
        };
        (number > 0).then(|| Self {
            number,
            closed,
            network: serde_json::from_value::<NetworkPath>(
                if closed {
                    &v["completed_network"]
                } else {
                    &v["quality"]["network"]
                }
                .clone(),
            )
            .ok()
            .filter(|n| n.valid()),
            runs: super::trial::tracks::Update::read(v, closed),
        })
    }
    pub fn save(
        &self,
        tx: &Transaction<'_>,
        session: &str,
        id: &str,
        elapsed: u64,
        bytes: u64,
    ) -> Result<u64> {
        if bytes == 0 {
            return Ok(0);
        }
        // Use the high-water mark for this socket, even when an intervening
        // "connecting" event was lost or a final count was delivered twice.
        let previous: u64 = tx.prepare_cached(
            "SELECT media_bytes FROM output_connections WHERE session=?1 AND id=?2 AND connection=?3",
        )?.query_row(params![session,id,self.number], |r| r.get(0)).optional()?.unwrap_or(0);
        // A final byte count can arrive long after the socket stopped making
        // progress. Never treat that timestamp as evidence of a fresh send.
        tx.prepare_cached(
            "INSERT INTO output_connections(session,id,connection,first_report_ms,last_progress_ms,closed_ms,media_bytes)
             VALUES(?1,?2,?3,?4,?4,?5,?6)
             ON CONFLICT(session,id,connection) DO UPDATE SET
             first_report_ms=COALESCE(first_report_ms,excluded.first_report_ms),
             last_progress_ms=CASE WHEN excluded.media_bytes>media_bytes
                THEN COALESCE(excluded.last_progress_ms,last_progress_ms) ELSE last_progress_ms END,
             closed_ms=COALESCE(closed_ms,excluded.closed_ms),
             media_bytes=MAX(media_bytes,excluded.media_bytes)"
        )?.execute(
            params![session,id,self.number,(!self.closed).then_some(elapsed),self.closed.then_some(elapsed),bytes],
        )?;
        if let Some(network) = self.network {
            // A delayed final count can be the only surviving report.
            tx.prepare_cached(
                "INSERT INTO output_network_paths VALUES(?1,?2,?3,?4)
                 ON CONFLICT(session,id,connection) DO NOTHING",
            )?
            .execute(params![
                session,
                id,
                self.number,
                serde_json::to_string(&network)?
            ])?;
        }
        if let Some(update) = &self.runs {
            update.save(tx, session, id, self.number, elapsed)?;
        }
        Ok(bytes.saturating_sub(previous))
    }
}

pub(super) fn observe(tx: &Transaction<'_>, session: &str, o: &Observation) -> Result<()> {
    let c = &o.check;
    tx.execute(
        "INSERT INTO output_connections(session,id,connection,platform_seq,controlled_seq)
         VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(session,id,connection) DO UPDATE SET
         platform_seq=COALESCE(excluded.platform_seq,platform_seq),
         controlled_seq=COALESCE(excluded.controlled_seq,controlled_seq)",
        params![
            session,
            c.destination,
            c.connection,
            (c.receiver == Receiver::PlatformPlayer).then_some(o.sequence),
            (c.receiver == Receiver::ControlledReceiver).then_some(o.sequence)
        ],
    )?;
    Ok(())
}

#[derive(Serialize)]
pub struct Finding {
    pub sequence: i64,
    pub at_utc: String,
    pub picture: bool,
    pub sound: bool,
}

#[derive(Serialize)]
pub struct Transmission {
    pub connection: i64,
    pub first_report_ms: Option<u64>,
    pub last_progress_ms: Option<u64>,
    pub closed_ms: Option<u64>,
    pub media_bytes: u64,
    pub platform: Option<Finding>,
    pub controlled: Option<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkPath>,
}

#[derive(Default)]
pub struct Summary {
    pub total: u64,
    pub both: u64,
    pub partial_or_missing: u64,
    pub unchecked: u64,
    pub recent: Vec<Transmission>,
}

pub(super) fn each(
    tx: &Transaction<'_>,
    session: &str,
    id: &str,
    mut accept: impl FnMut(Transmission) -> Result<()>,
) -> Result<()> {
    let mut statement=tx.prepare(
        "SELECT c.connection,c.first_report_ms,c.last_progress_ms,c.closed_ms,c.media_bytes,
            p.seq,strftime('%Y-%m-%d %H:%M:%f',p.at/1000.0,'unixepoch'),p.contents,
            r.seq,strftime('%Y-%m-%d %H:%M:%f',r.at/1000.0,'unixepoch'),r.contents,n.stats
         FROM output_connections c
         LEFT JOIN output_network_paths n ON n.session=c.session AND n.id=c.id AND n.connection=c.connection
         LEFT JOIN viewer_checks p ON p.seq=c.platform_seq AND p.session=c.session AND p.target=c.id
         LEFT JOIN viewer_checks r ON r.seq=c.controlled_seq AND r.session=c.session AND r.target=c.id
         WHERE c.session=?1 AND c.id=?2 AND c.media_bytes>0 ORDER BY c.connection DESC"
    )?;
    let mut rows = statement.query(params![session, id])?;
    while let Some(row) = rows.next()? {
        let number = row.get(0)?;
        let finding = |col: usize, receiver| -> Result<Option<Finding>> {
            let Some(sequence) = row.get::<_, Option<i64>>(col)? else {
                return Ok(None);
            };
            let check: Check = serde_json::from_str(row.get_ref(col + 2)?.as_str()?)?;
            if !check.valid()
                || check.destination != id
                || check.connection != number
                || check.receiver != receiver
            {
                return Err("观看记录与发送连接不匹配".into());
            }
            Ok(Some(Finding {
                sequence,
                at_utc: row.get(col + 1)?,
                picture: check.picture,
                sound: check.sound,
            }))
        };
        accept(Transmission {
            connection: number,
            first_report_ms: row.get(1)?,
            last_progress_ms: row.get(2)?,
            closed_ms: row.get(3)?,
            media_bytes: row.get(4)?,
            platform: finding(5, Receiver::PlatformPlayer)?,
            controlled: finding(8, Receiver::ControlledReceiver)?,
            network: row
                .get::<_, Option<String>>(11)?
                .and_then(|v| serde_json::from_str::<NetworkPath>(&v).ok())
                .filter(|n| n.valid()),
        })?;
    }
    Ok(())
}

pub(super) fn load(tx: &Transaction<'_>, session: &str, id: &str) -> Result<Summary> {
    let mut summary = Summary::default();
    each(tx, session, id, |link| {
        summary.total += 1;
        match &link.platform {
            Some(check) if check.picture && check.sound => summary.both += 1,
            Some(_) => summary.partial_or_missing += 1,
            None => summary.unchecked += 1,
        }
        if summary.recent.len() < 200 {
            summary.recent.push(link);
        }
        Ok(())
    })?;
    Ok(summary)
}

pub(super) fn export(
    tx: &Transaction<'_>,
    session: &str,
    id: &str,
    alias: &str,
    out: &mut impl Write,
) -> Result<()> {
    each(tx, session, id, |link| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"output_connection","destination":alias,"stats":link})
        )?;
        Ok(())
    })
}
