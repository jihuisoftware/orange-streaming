//! Session-relative payload intervals. A complete audio run and a complete
//! video run can overlap only inside a single connection of the same lane.
use super::{Coverage, Result, SEND_PROGRESS_MS};
use orange_program::viewing::{MediaRuns, PacketRun};
use rusqlite::{Transaction, params};
use serde::Serialize;
use std::io::Write;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS output_track_runs(
 session TEXT NOT NULL,id TEXT NOT NULL,connection INTEGER NOT NULL,
 video INTEGER NOT NULL,first_ms INTEGER NOT NULL,last_ms INTEGER NOT NULL,
 packets INTEGER NOT NULL,max_gap_ms INTEGER NOT NULL,
 PRIMARY KEY(session,id,video,first_ms,connection),
 FOREIGN KEY(session,id,connection) REFERENCES output_connections(session,id,connection));";

pub(crate) struct Update {
    current: MediaRuns,
    retired: Option<MediaRuns>,
}

impl Update {
    pub(crate) fn read(v: &serde_json::Value, closed: bool) -> Option<Box<Self>> {
        let current = serde_json::from_value(
            v.get(if closed { "final_runs" } else { "media_runs" })?
                .clone(),
        )
        .ok()?;
        let retired = v
            .get("retired_runs")
            .and_then(|r| serde_json::from_value(r.clone()).ok());
        Some(Box::new(Self { current, retired }))
    }

    pub(crate) fn save(
        &self,
        tx: &Transaction<'_>,
        session: &str,
        id: &str,
        connection: i64,
        elapsed: u64,
    ) -> Result<()> {
        let mut write=tx.prepare_cached("INSERT INTO output_track_runs VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
          ON CONFLICT(session,id,video,first_ms,connection) DO UPDATE SET
            last_ms=excluded.last_ms,packets=excluded.packets,max_gap_ms=excluded.max_gap_ms
          WHERE packets<excluded.packets AND last_ms<=excluded.last_ms AND max_gap_ms<=excluded.max_gap_ms")?;
        for runs in self.retired.into_iter().chain([self.current]) {
            for (video, run) in [(true, runs.video), (false, runs.audio)] {
                if let Some(r) = run.filter(|r| r.valid() && r.last_ms <= elapsed) {
                    write.execute(params![
                        session,
                        id,
                        connection,
                        video,
                        r.first_ms,
                        r.last_ms,
                        r.packets,
                        r.max_gap_ms
                    ])?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Default, Debug, Serialize)]
pub struct Track {
    pub packets: u64,
    pub coverage: Coverage,
}

#[derive(Debug, Serialize)]
pub struct Break {
    pub connection: i64,
    pub video: bool,
    pub last_ms: u64,
    pub resumed_ms: u64,
}

#[derive(Default, Debug, Serialize)]
pub struct TrackReview {
    pub audio: Track,
    pub video: Track,
    pub simultaneous: Coverage,
    pub breaks: u64,
    pub recent_breaks: Vec<Break>,
}

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub(super) connection: i64,
    pub(super) start: u64,
    pub(super) end: u64,
}

// Two sorted lists with no overlap inside either list. Don't join touching
// boundaries across a reconnect, including one that took less than a ms.
pub(super) fn intersect(
    a: &[Window],
    b: &[Window],
    same_lane: bool,
    mut output: impl FnMut(Window),
) -> Coverage {
    let (mut i, mut j) = (0, 0);
    let mut result = Coverage::default();
    while i < a.len() && j < b.len() {
        let (l, r) = (a[i], b[j]);
        let start = l.start.max(r.start);
        let end = l.end.min(r.end);
        if end > start && (!same_lane || l.connection == r.connection) {
            result.add(end - start);
            output(Window {
                connection: l.connection,
                start,
                end,
            });
        }
        if l.end <= r.end {
            i += 1;
        }
        if r.end <= l.end {
            j += 1;
        }
    }
    result
}

pub(super) fn read(
    tx: &Transaction<'_>,
    session: &str,
    target: &str,
    alias: &str,
    mut export: Option<&mut dyn Write>,
) -> Result<(Option<TrackReview>, Vec<Window>)> {
    let mut q = tx.prepare_cached(
        "SELECT video,connection,first_ms,last_ms,packets,max_gap_ms
        FROM output_track_runs WHERE session=?1 AND id=?2 ORDER BY video,first_ms,connection",
    )?;
    let mut rows = q.query(params![session, target])?;
    let mut report = TrackReview::default();
    let mut lists: [Vec<Window>; 2] = Default::default();
    while let Some(row) = rows.next()? {
        let video: bool = row.get(0)?;
        let connection: i64 = row.get(1)?;
        let run = PacketRun {
            first_ms: row.get(2)?,
            last_ms: row.get(3)?,
            packets: row.get(4)?,
            max_gap_ms: row.get(5)?,
        };
        if connection <= 0 || !run.valid() {
            return Err("invalid track interval".into());
        }
        let list = &mut lists[usize::from(video)];
        if let Some(prev) = list.last() {
            if run.first_ms < prev.end || connection < prev.connection {
                return Err("overlapping track intervals".into());
            }
            if connection == prev.connection {
                if run.first_ms - prev.end <= SEND_PROGRESS_MS {
                    return Err("invalid break between track intervals".into());
                }
                report.breaks += 1;
                report.recent_breaks.push(Break {
                    connection,
                    video,
                    last_ms: prev.end,
                    resumed_ms: run.first_ms,
                });
            }
        }
        list.push(Window {
            connection,
            start: run.first_ms,
            end: run.last_ms,
        });
        let track = if video {
            &mut report.video
        } else {
            &mut report.audio
        };
        track.packets = track
            .packets
            .checked_add(run.packets)
            .ok_or("track count overflow")?;
        track.coverage.add(run.last_ms - run.first_ms);
        if let Some(out) = export.as_mut() {
            writeln!(
                out,
                "{}",
                serde_json::json!({"type":"track_send_interval","destination":alias,
                "connection":connection,"track":if video {"video"}else{"audio"},"stats":run})
            )?;
        }
    }
    let mut simultaneous = Vec::new();
    if lists.iter().all(Vec::is_empty) {
        return Ok((None, simultaneous));
    }
    report
        .recent_breaks
        .sort_by_key(|b| std::cmp::Reverse(b.resumed_ms));
    report.recent_breaks.truncate(20);
    report.simultaneous = intersect(&lists[0], &lists[1], true, |w| simultaneous.push(w));
    Ok((Some(report), simultaneous))
}
