//! Local sending evidence only. Never infer viewing duration, permission to
//! publish, or a platform identity from an address, a tag or a byte counter.
use super::{Entry, Result};
use orange_program::{output::Platform, viewing::SEND_PROGRESS_MS};
use rusqlite::{Transaction, params};
use serde::Serialize;
use std::{collections::HashMap, io::Write};

pub const FOUR_HOURS_MS: u64 = 4 * 60 * 60 * 1000;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS progress_sources(
 session TEXT NOT NULL,id TEXT NOT NULL,loopback INTEGER NOT NULL,
 PRIMARY KEY(session,id),FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
CREATE TABLE IF NOT EXISTS progress_spans(
 session TEXT NOT NULL,id TEXT NOT NULL,start_ms INTEGER NOT NULL,end_ms INTEGER NOT NULL,
 connection INTEGER NOT NULL, reports INTEGER NOT NULL,
 PRIMARY KEY(session,id,start_ms),
 FOREIGN KEY(session,id,connection) REFERENCES output_connections(session,id,connection));";

#[derive(Default, Clone, Copy, Debug, Serialize, PartialEq, Eq)]
struct Span {
    connection: i64,
    start_ms: u64,
    end_ms: u64,
    reports: u64,
}

#[derive(Default, Clone)]
pub(super) struct Tracker {
    open: Option<Span>,
    highest: i64,
    last_ms: u64,
    retired: bool,
}

impl Tracker {
    pub(super) fn stop(&mut self) {
        self.open = None;
        self.retired = true;
    }
    fn advance(&mut self, connection: i64, at: u64) -> Option<Span> {
        if connection < self.highest
            || at < self.last_ms
            || (connection == self.highest && self.retired)
        {
            return None;
        }
        self.last_ms = at;
        self.highest = connection;
        self.retired = false;
        if let Some(span) = self.open.as_mut()
            && span.connection == connection
            && at - span.end_ms <= SEND_PROGRESS_MS
        {
            span.end_ms = at;
            span.reports += 1;
            return (span.end_ms > span.start_ms).then_some(*span);
        }
        // A single report has no measurable duration. Defer persistence
        // until two distinct progress times are known on this connection.
        self.open = Some(Span {
            connection,
            start_ms: at,
            end_ms: at,
            reports: 1,
        });
        None
    }

    pub(super) fn observe(
        &mut self,
        tx: &Transaction<'_>,
        session: &str,
        id: &str,
        e: &Entry,
        added: u64,
    ) -> Result<()> {
        if let Some(link) = &e.connection {
            if link.closed {
                if link.number >= self.highest {
                    self.highest = link.number;
                    self.stop();
                }
            } else if added > 0
                && let Some(span) = self.advance(link.number, e.elapsed)
            {
                tx.prepare_cached("INSERT INTO progress_spans VALUES(?1,?2,?3,?4,?5,?6)
                    ON CONFLICT(session,id,start_ms) DO UPDATE SET end_ms=excluded.end_ms,reports=excluded.reports
                    WHERE connection=excluded.connection AND end_ms<excluded.end_ms")?
                    .execute(params![session,id,span.start_ms,span.end_ms,span.connection,span.reports])?;
            }
        } else if e.state.as_deref().is_some_and(|s| s != "sending")
            || e.note
                .as_ref()
                .is_some_and(|(k, d)| k == "operator" && d == "target_disabled")
        {
            self.stop();
        }
        Ok(())
    }
}

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub struct Coverage {
    pub duration_ms: u64,
    pub longest_ms: u64,
    pub periods: u64,
}

impl Coverage {
    fn add(&mut self, ms: u64) {
        if ms > 0 {
            self.periods += 1;
            self.duration_ms += ms;
            self.longest_ms = self.longest_ms.max(ms);
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Pair {
    pub left: String,
    pub right: String,
    pub loopback: bool,
    pub distinct_labels: bool,
    pub overlap: Coverage,
}

#[derive(Debug, Serialize)]
pub struct Lane {
    pub id: String,
    pub loopback: bool,
    pub platform: Platform,
    pub retries: u64,
    pub coverage: Coverage,
    pub connections: u64,
    pub platform_av: u64,
    pub platform_incomplete: u64,
    pub unchecked: u64,
    pub controlled: u64,
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub max_gap_ms: u64,
    pub lost_observations: u64,
    pub lanes: Vec<Lane>,
    pub pairs: Vec<Pair>,
}

// Ordered disjoint spans on each side. Touching intervals are never merged
// across reconnects, even when the new connection starts in the same ms.
fn overlap(a: &[Span], b: &[Span]) -> Coverage {
    let (mut i, mut j) = (0, 0);
    let mut out = Coverage::default();
    while i < a.len() && j < b.len() {
        let (l, r) = (a[i], b[j]);
        out.add(
            l.end_ms
                .min(r.end_ms)
                .saturating_sub(l.start_ms.max(r.start_ms)),
        );
        if l.end_ms <= r.end_ms {
            i += 1;
        }
        if r.end_ms <= l.end_ms {
            j += 1;
        }
    }
    out
}

fn read(
    tx: &Transaction<'_>,
    session: &str,
    lost: u64,
    aliases: Option<&HashMap<String, String>>,
    mut interval: impl FnMut(&str, &Span) -> Result<()>,
) -> Result<Option<Review>> {
    let mut stmt = tx.prepare(
        "SELECT p.id,p.loopback,b.platform,t.retries
        FROM progress_sources p JOIN broadcast_targets t USING(session,id)
        LEFT JOIN broadcast_platforms b USING(session,id)
        WHERE p.session=?1 ORDER BY p.id",
    )?;
    let mut query = stmt.query([session])?;
    let mut lanes = Vec::new();
    let mut spans = Vec::new();
    let mut select = tx.prepare(
        "SELECT connection,start_ms,end_ms,reports FROM progress_spans
        WHERE session=?1 AND id=?2 ORDER BY start_ms",
    )?;
    while let Some(row) = query.next()? {
        let target: String = row.get(0)?;
        let id = match aliases {
            None => target.clone(),
            Some(map) => map.get(&target).ok_or("unknown trial target")?.clone(),
        };
        let label: Option<String> = row.get(2)?;
        let platform = Platform::ALL
            .into_iter()
            .find(|p| Some(p.key()) == label.as_deref())
            .unwrap_or_default();
        let mut lane = Lane {
            id,
            platform,
            loopback: row.get(1)?,
            retries: row.get(3)?,
            coverage: Coverage::default(),
            connections: 0,
            platform_av: 0,
            platform_incomplete: 0,
            unchecked: 0,
            controlled: 0,
        };
        super::connections::each(tx, session, &target, |link| {
            lane.connections += 1;
            if link.controlled.is_some() {
                lane.controlled += 1;
            }
            match link.platform {
                Some(f) if f.picture && f.sound => lane.platform_av += 1,
                Some(_) => lane.platform_incomplete += 1,
                None => lane.unchecked += 1,
            }
            Ok(())
        })?;
        let mut list = Vec::new();
        let mut prev = 0;
        let mut records = select.query(params![session, target])?;
        while let Some(r) = records.next()? {
            let s = Span {
                connection: r.get(0)?,
                start_ms: r.get(1)?,
                end_ms: r.get(2)?,
                reports: r.get(3)?,
            };
            if s.start_ms < prev
                || s.end_ms <= s.start_ms
                || s.connection <= 0
                || s.reports < 2
                || s.end_ms - s.start_ms > (s.reports - 1).saturating_mul(SEND_PROGRESS_MS)
            {
                return Err("invalid progress interval".into());
            }
            prev = s.end_ms;
            lane.coverage.add(s.end_ms - s.start_ms);
            interval(&lane.id, &s)?;
            list.push(s);
        }
        lanes.push(lane);
        spans.push(list);
    }
    if lanes.is_empty() {
        return Ok(None);
    }
    let mut pairs = Vec::new();
    for (i, l) in lanes.iter().enumerate() {
        for (j, r) in lanes.iter().enumerate().skip(i + 1) {
            pairs.push(Pair {
                left: l.id.clone(),
                right: r.id.clone(),
                loopback: l.loopback || r.loopback,
                distinct_labels: l.platform != Platform::Custom
                    && r.platform != Platform::Custom
                    && l.platform != r.platform,
                overlap: overlap(&spans[i], &spans[j]),
            });
        }
    }
    pairs.sort_by_key(|p| {
        std::cmp::Reverse((
            !p.loopback && p.distinct_labels,
            p.overlap.longest_ms,
            p.overlap.duration_ms,
        ))
    });
    Ok(Some(Review {
        max_gap_ms: SEND_PROGRESS_MS,
        lost_observations: lost,
        lanes,
        pairs,
    }))
}

pub(super) fn load(tx: &Transaction<'_>, session: &str, lost: u64) -> Result<Option<Review>> {
    read(tx, session, lost, None, |_, _| Ok(()))
}

pub(super) fn export(
    tx: &Transaction<'_>,
    session: &str,
    lost: u64,
    aliases: &HashMap<String, String>,
    out: &mut impl Write,
) -> Result<()> {
    if let Some(review) = read(tx, session, lost, Some(aliases), |id, span| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"send_interval","destination":id,"stats":span})
        )?;
        Ok(())
    })? {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"send_review","stats":review})
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Journal, Launch, Target, Work};
    use serde_json::{Value, json};

    #[test]
    fn reports_do_not_bridge_a_pause_late_close_or_stale_connection() {
        let mut track = Tracker::default();
        assert!(track.advance(1, 10).is_none());
        assert!(track.advance(1, 10).is_none());
        let a = track.advance(1, 3010).unwrap();
        assert_eq!((a.start_ms, a.end_ms), (10, 3010));
        assert!(track.advance(1, 6011).is_none());
        assert_eq!(track.advance(1, 7011).unwrap().start_ms, 6011);
        track.stop();
        assert!(track.advance(1, 7100).is_none());
        assert!(track.advance(2, 7300).is_none());
        assert!(track.advance(1, 7900).is_none());
        assert!(track.advance(2, 7200).is_none());
        assert_eq!(track.advance(2, 8000).unwrap().start_ms, 7300);
    }

    #[test]
    fn the_four_hour_boundary_uses_one_unbroken_pair_not_the_union() {
        let span = |start_ms, end_ms| Span {
            start_ms,
            end_ms,
            ..Default::default()
        };
        let full = span(0, FOUR_HOURS_MS + 1000);
        let four = overlap(&[full], &[span(1000, FOUR_HOURS_MS + 1000)]);
        assert_eq!(four.longest_ms, FOUR_HOURS_MS);
        let split = overlap(&[full], &[span(0, 7000), span(7000, FOUR_HOURS_MS)]);
        assert_eq!(split.duration_ms, FOUR_HOURS_MS);
        assert_eq!(split.periods, 2);
        assert!(split.longest_ms < FOUR_HOURS_MS);
        assert_eq!(
            overlap(&[span(0, 5000)], &[span(5000, 10000)]),
            Coverage::default()
        );
        let mut track = Tracker::default();
        let mut last = None;
        for t in (0..=FOUR_HOURS_MS).step_by(1000) {
            last = track.advance(1, t);
        }
        assert_eq!(last.unwrap().reports, 14401);
        assert_eq!(last.unwrap().end_ms, FOUR_HOURS_MS);
    }

    #[test]
    fn durable_pair_review_matches_redacted_export_and_keeps_old_history_unknown() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let old = Launch {
            id: "c".repeat(32),
            room_id: 1,
            revision: 1,
            title: "private-show".into(),
            actor_key: "scene".into(),
        };
        let target = |name: &str, platform, host: &str| {
            let mut t = Target::new(
                name.into(),
                host.into(),
                &format!("rtmp://{host}/live"),
                name,
            );
            t.platform = platform;
            t
        };
        let mut run = Journal::begin(
            dir,
            &old,
            "scene",
            "",
            &[
                target("private-a", Platform::Bilibili, "private-a.invalid"),
                target("private-b", Platform::Douyin, "private-b.invalid"),
                target("private-c", Platform::Bilibili, "127.0.0.1"),
            ],
        )
        .unwrap();
        let writer = run.reporter();
        let send = |at, signal: Value| {
            writer
                .tx
                .send(Work::Entry(Entry::from_signal(&signal, at).unwrap()))
                .unwrap()
        };
        let sample = |id: &str, connection, at, bytes| {
            send(
                at,
                json!({"destination":id,"connection":connection,"state":"sending","media_bytes":bytes}),
            )
        };
        sample("private-a", 1, 100, 10);
        sample("private-b", 2, 500, 10);
        sample("private-c", 3, 600, 10);
        sample("private-a", 1, 1100, 50);
        sample("private-b", 2, 1500, 20);
        sample("private-c", 3, 1600, 100);
        sample("private-a", 1, 2100, 60);
        sample("private-b", 2, 2500, 20);
        send(2600, json!({"destination":"private-b","enabled":false}));
        send(
            2700,
            json!({"destination":"private-b","completed_connection":2,"completed_bytes":90}),
        );
        sample("private-b", 4, 3100, 10);
        sample("private-a", 1, 4100, 70);
        sample("private-b", 4, 4400, 20);
        sample("private-a", 1, 7410, 80);
        sample("private-b", 4, 7600, 30);
        sample("private-a", 1, 8410, 90);
        sample("private-b", 4, 8700, 40);
        send(
            99999,
            json!({"destination":"private-a","completed_connection":1,"completed_bytes":100}),
        );
        run.close("operator_stop").unwrap();
        let record = crate::record(dir, 1, &old.id).unwrap();
        let review = record.trial.unwrap();
        assert_eq!(review.lanes.len(), 3);
        assert_eq!(review.lanes[0].coverage.duration_ms, 5000);
        assert_eq!(review.lanes[1].coverage.duration_ms, 3400);
        assert_eq!(review.lanes[1].unchecked, 2);
        assert_eq!(review.pairs.len(), 3);
        let pair = &review.pairs[0];
        assert!(pair.distinct_labels && !pair.loopback);
        assert_eq!(
            (
                pair.overlap.duration_ms,
                pair.overlap.longest_ms,
                pair.overlap.periods
            ),
            (2810, 1000, 3)
        );
        assert!(review.pairs[1..].iter().all(|p| p.loopback));
        let mut data = vec![];
        crate::export(dir, 1, &old.id, &mut data).unwrap();
        let text = String::from_utf8(data).unwrap();
        assert!(!text.contains("private-") && !text.contains("127.0.0.1"));
        let rows: Vec<Value> = text
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let saved = rows.iter().find(|r| r["type"] == "send_review").unwrap();
        assert_eq!(saved["stats"]["pairs"][0]["left"], "output-1");
        assert_eq!(saved["stats"]["pairs"][0]["overlap"], json!(pair.overlap));
        assert_eq!(
            rows.iter().filter(|r| r["type"] == "send_interval").count(),
            6
        );
        assert!(crate::record(dir, 2, &old.id).is_err());
        let db = rusqlite::Connection::open(dir.join("studio.sqlite3")).unwrap();
        db.execute_batch("DROP TABLE progress_spans;DROP TABLE progress_sources;")
            .unwrap();
        drop(db);
        let legacy = crate::record(dir, 1, &old.id).unwrap();
        assert!(legacy.trial.is_none());
        assert_eq!(legacy.outputs.len(), 3);
    }
}
