//! Bounded in-memory aggregates, with one durable row per output per active
//! minute. No host, publish URL, paths or untrusted error messages are stored.
use super::{Entry, Result};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use std::io::Write;

pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS output_minutes(
 session TEXT NOT NULL,id TEXT NOT NULL,minute INTEGER NOT NULL,stats TEXT NOT NULL,
 PRIMARY KEY(session,id,minute),FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
CREATE TABLE IF NOT EXISTS output_interruptions(
 session TEXT NOT NULL,id TEXT NOT NULL,episode INTEGER NOT NULL,stats TEXT NOT NULL,
 PRIMARY KEY(session,id,episode),FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));";

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Minute {
    #[serde(default)]
    pub max_ping_rtt_ms: Option<u64>,
    #[serde(default)]
    pub max_peer_age_ms: Option<u64>,
    pub minute: u64,
    pub first_ms: u64,
    pub last_ms: u64,
    pub samples: u64,
    pub mean_kbps: Option<f64>,
    pub mean_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub queue_peak: Option<u64>,
    pub skipped_frames: u64,
    pub lagged_packets: u64,
    pub retries: u64,
    pub media_bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Unconfirmed,
    Resumed,
    Disabled,
    SourceStopped,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Interruption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_connection: Option<i64>,
    #[serde(default)]
    pub cause: Option<orange_program::viewing::LinkFault>,
    #[serde(default)]
    pub connect_ms: Option<u64>,
    #[serde(default)]
    pub keyframe_wait_ms: Option<u64>,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub retries: u64,
    pub was_sending: bool,
    pub outcome: Outcome,
}
#[derive(Default, Clone)]
pub(super) struct Timeline {
    minute: Option<Minute>,
    last_skipped: u64,
    last_lagged: u64,
    playing: bool,
    episode: u64,
    outage: Option<Interruption>,
}
fn delta(last: &mut u64, now: u64) -> u64 {
    let previous = std::mem::replace(last, now);
    now.checked_sub(previous).unwrap_or(now)
}
impl Timeline {
    fn add(&mut self, e: &Entry, bytes: u64) -> &Minute {
        let index = e.elapsed / 60000;
        if self.minute.as_ref().is_none_or(|m| m.minute != index) {
            self.minute = Some(Minute {
                minute: index,
                first_ms: e.elapsed,
                ..Default::default()
            });
        }
        let m = self.minute.as_mut().unwrap();
        m.last_ms = e.elapsed;
        m.media_bytes += bytes;
        if e.state.as_deref() == Some("retrying") {
            m.retries += 1;
        }
        if let Some(q) = &e.quality {
            if let Some(link) = q.link {
                m.max_ping_rtt_ms = m.max_ping_rtt_ms.max(link.ping_rtt_ms);
                if link.peer_mode == orange_program::viewing::PeerMode::Ping {
                    m.max_peer_age_ms = m.max_peer_age_ms.max(link.peer_age_ms);
                }
            }
            m.skipped_frames += delta(&mut self.last_skipped, q.skipped);
            m.lagged_packets += delta(&mut self.last_lagged, q.lagged);
            m.queue_peak = m.queue_peak.max(q.interval_peak);
            if let (Some(kbps), Some(fps)) = (q.kbps, q.fps) {
                m.samples += 1;
                let avg = |current: Option<f64>, value: f64| {
                    let old = current.unwrap_or(0.);
                    Some(old + (value - old) / m.samples as f64)
                };
                m.mean_kbps = avg(m.mean_kbps, kbps as f64);
                m.mean_fps = avg(m.mean_fps, fps);
                m.min_fps = Some(m.min_fps.map_or(fps, |old| old.min(fps)));
            }
        }
        m
    }
    fn persist(&self, tx: &Transaction<'_>, session: &str, id: &str) -> Result<()> {
        if let Some(episode) = &self.outage {
            tx.execute(
                "INSERT INTO output_interruptions(session,id,episode,stats) VALUES(?1,?2,?3,?4)
                ON CONFLICT(session,id,episode) DO UPDATE SET stats=excluded.stats",
                params![session, id, self.episode, serde_json::to_string(episode)?],
            )?;
        }
        Ok(())
    }
    pub(super) fn stop(
        &mut self,
        tx: &Transaction<'_>,
        session: &str,
        id: &str,
        at: u64,
        reason: Outcome,
    ) -> Result<()> {
        if let Some(gap) = &mut self.outage {
            gap.end_ms = Some(at.max(gap.start_ms));
            gap.outcome = reason;
            self.persist(tx, session, id)?;
            self.outage = None;
        }
        self.playing = reason == Outcome::Resumed;
        Ok(())
    }
    pub(super) fn observe(
        &mut self,
        tx: &Transaction<'_>,
        session: &str,
        id: &str,
        e: &Entry,
        bytes: u64,
    ) -> Result<()> {
        if e.quality.is_some() || bytes > 0 || e.state.as_deref() == Some("retrying") {
            let m = self.add(e, bytes);
            tx.execute(
                "INSERT INTO output_minutes(session,id,minute,stats) VALUES(?1,?2,?3,?4)
                ON CONFLICT(session,id,minute) DO UPDATE SET stats=excluded.stats",
                params![session, id, m.minute, serde_json::to_string(m)?],
            )?;
        }
        let manual = e
            .note
            .as_ref()
            .filter(|(kind, _)| kind == "manual_reconnect")
            .and_then(|(_, n)| n.parse::<i64>().ok())
            .filter(|n| *n > 0);
        match e.state.as_deref() {
            Some(state) if state == "retrying" || manual.is_some() => {
                if self.outage.is_none() {
                    self.episode += 1;
                    self.outage = Some(Interruption {
                        operator_connection: manual,
                        cause: None,
                        connect_ms: None,
                        keyframe_wait_ms: None,
                        start_ms: e.elapsed,
                        end_ms: None,
                        retries: 0,
                        was_sending: self.playing,
                        outcome: Outcome::Unconfirmed,
                    });
                }
                if state == "retrying" {
                    let gap = self.outage.as_mut().unwrap();
                    gap.retries += 1;
                    if gap.cause.is_none()
                        && let Some((kind, code)) = &e.note
                        && kind == "output_error"
                    {
                        gap.cause = Some(orange_program::viewing::LinkFault::from_code(code));
                    }
                }
                self.persist(tx, session, id)?;
            }
            Some("sending") if e.bytes.is_some_and(|b| b > 0) => {
                if let Some(gap) = &mut self.outage
                    && let Some(link) = e.quality.as_ref().and_then(|q| q.link)
                {
                    gap.connect_ms = Some(link.connect_ms);
                    gap.keyframe_wait_ms = Some(link.keyframe_wait_ms);
                }
                self.stop(tx, session, id, e.elapsed, Outcome::Resumed)?
            }
            Some("stopped") => self.stop(tx, session, id, e.elapsed, Outcome::Disabled)?,
            _ => {}
        }
        Ok(())
    }
}

fn each<T: serde::de::DeserializeOwned>(
    tx: &Transaction<'_>,
    sql: &str,
    session: &str,
    id: &str,
    mut f: impl FnMut(T) -> Result<()>,
) -> Result<()> {
    let mut stmt = tx.prepare(sql)?;
    let mut rows = stmt.query([session, id])?;
    while let Some(row) = rows.next()? {
        f(serde_json::from_str(row.get_ref(0)?.as_str()?)?)?;
    }
    Ok(())
}
const MINUTES: &str = "SELECT stats FROM output_minutes WHERE session=?1 AND id=?2 ORDER BY minute";
const GAPS: &str =
    "SELECT stats FROM output_interruptions WHERE session=?1 AND id=?2 ORDER BY episode";
pub(super) fn load(tx: &Transaction<'_>, session: &str, stats: &mut super::Stats) -> Result<()> {
    each::<Minute>(
        tx,
        "SELECT stats FROM output_minutes WHERE session=?1 AND id=?2 ORDER BY minute DESC LIMIT 1440",
        session,
        &stats.id,
        |m| {
            stats.minutes.push(m);
            Ok(())
        },
    )?;
    stats.minutes.reverse();
    each::<Interruption>(
        tx,
        "SELECT stats FROM output_interruptions WHERE session=?1 AND id=?2 ORDER BY episode DESC LIMIT 200",
        session,
        &stats.id,
        |e| {
            stats.interruptions.push(e);
            Ok(())
        },
    )
}
pub(super) fn export(
    tx: &Transaction<'_>,
    session: &str,
    id: &str,
    alias: &str,
    out: &mut impl Write,
) -> Result<()> {
    each::<Minute>(tx, MINUTES, session, id, |m| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"output_minute","destination":alias,"stats":m})
        )?;
        Ok(())
    })?;
    each::<Interruption>(tx, GAPS, session, id, |e| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"output_interruption","destination":alias,"stats":e})
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn signal(at: u64, state: &str, bytes: u64) -> Entry {
        Entry::from_signal(
            &json!({"destination":"private","state":state,"media_bytes":bytes}),
            at,
        )
        .unwrap()
    }
    #[test]
    fn retry_sequences_only_resume_on_media_and_survive_reopening() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE broadcast_targets(session TEXT,id TEXT,PRIMARY KEY(session,id));
        INSERT INTO broadcast_targets VALUES('room','private');",
        )
        .unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let tx = db.transaction().unwrap();
        let mut log = Timeline::default();
        for (time, state, bytes) in [
            (100, "retrying", 0),
            (200, "connecting", 0),
            (500, "stopped", 0),
            (5000, "sending", 10),
            (59001, "retrying", 0),
            (59900, "connecting", 0),
            (60300, "retrying", 0),
            (63000, "waiting_keyframe", 0),
            (64000, "sending", 0),
            (65900, "sending", 50),
            (71000, "retrying", 0),
        ] {
            log.observe(&tx, "room", "private", &signal(time, state, bytes), bytes)
                .unwrap();
        }
        tx.commit().unwrap();
        let tx = db.transaction().unwrap();
        let mut episodes = vec![];
        each::<Interruption>(&tx, GAPS, "room", "private", |i| {
            episodes.push(i);
            Ok(())
        })
        .unwrap();
        assert_eq!(episodes.len(), 3);
        assert_eq!(episodes[0].outcome, Outcome::Disabled);
        assert!(!episodes[0].was_sending);
        assert_eq!(episodes[1].outcome, Outcome::Resumed);
        assert!(episodes[1].was_sending);
        assert_eq!(episodes[1].retries, 2);
        assert_eq!(episodes[1].start_ms, 59001);
        assert_eq!(episodes[1].end_ms, Some(65900));
        assert_eq!(episodes[2].outcome, Outcome::Unconfirmed);
        assert!(episodes[2].end_ms.is_none());
        let mut minutes = vec![];
        each::<Minute>(&tx, MINUTES, "room", "private", |m| {
            minutes.push(m);
            Ok(())
        })
        .unwrap();
        assert_eq!(minutes.len(), 2);
        assert_eq!((minutes[0].retries, minutes[1].retries), (2, 2));
        assert!(minutes[1].mean_fps.is_none());
        assert_eq!(minutes[0].media_bytes, 10);
        assert_eq!(minutes[1].media_bytes, 50);
    }
    #[test]
    fn planned_reconnect_records_a_gap_and_counts_only_real_failures_as_retries() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE broadcast_targets(session TEXT,id TEXT,PRIMARY KEY(session,id));
            INSERT INTO broadcast_targets VALUES('room','private');",
        )
        .unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let tx = db.transaction().unwrap();
        let mut log = Timeline::default();
        let mut send = |at, state, bytes, number| {
            let entry=Entry::from_signal(&json!({"state":state,"destination":"private","media_bytes":bytes,"manual_reconnect":number}),at).unwrap();
            log.observe(&tx, "room", "private", &entry, bytes).unwrap();
        };
        send(1, "sending", 20, None::<i64>);
        send(120, "connecting", 0, Some(4));
        send(140, "connecting", 0, None);
        send(145, "waiting_keyframe", 0, None);
        send(200, "sending", 16, None);
        send(300, "connecting", 0, Some(8));
        send(500, "retrying", 0, None);
        send(1000, "sending", 22, None);
        let mut gaps = vec![];
        each::<Interruption>(&tx, GAPS, "room", "private", |g| {
            gaps.push(g);
            Ok(())
        })
        .unwrap();
        assert_eq!(gaps.len(), 2);
        for (gap, (number, start, end, retries)) in
            gaps.iter().zip([(4, 120, 200, 0), (8, 300, 1000, 1)])
        {
            assert_eq!(
                (
                    gap.operator_connection,
                    gap.start_ms,
                    gap.end_ms,
                    gap.retries
                ),
                (Some(number), start, Some(end), retries)
            );
            assert!(gap.was_sending && gap.outcome == Outcome::Resumed);
        }
    }

    #[test]
    fn historical_reports_without_peer_metrics_remain_loadable() {
        let previous:Interruption=serde_json::from_value(json!({"start_ms":400,"end_ms":null,"retries":2,"was_sending":true,"outcome":"unconfirmed"})).unwrap();
        assert!(
            previous.operator_connection.is_none()
                && previous.cause.is_none()
                && previous.connect_ms.is_none()
                && previous.keyframe_wait_ms.is_none()
        );
        let minute: Minute = serde_json::from_value(
            json!({"minute":2,"first_ms":120000,"last_ms":170000,"samples":17,
            "skipped_frames":0,"lagged_packets":0,"retries":0,"media_bytes":34000}),
        )
        .unwrap();
        assert!(minute.max_ping_rtt_ms.is_none() && minute.max_peer_age_ms.is_none());
    }
    #[test]
    fn cumulative_gaps_and_interval_peaks_are_not_repeated_in_later_minutes() {
        let mut timeline = Timeline::default();
        for n in 0..86400 {
            let mut event = signal(n * 1000, "sending", n * 250);
            event.quality = Some(Box::new(super::super::Quality {
                link: None,
                skipped: if n < 120 { 0 } else { 4 },
                lagged: if n < 120 { 0 } else { 3 },
                peak: 50,
                interval_peak: Some(if n == 123 { 50 } else { 2 }),
                kbps: Some(if n % 2 == 0 { 100 } else { 300 }),
                fps: Some(if n % 2 == 0 { 20. } else { 30. }),
            }));
            let m = timeline.add(&event, 250);
            if n % 60 == 59 {
                assert_eq!(m.minute, n / 60);
                assert_eq!(m.samples, 60);
                assert_eq!(m.media_bytes, 15000);
                assert_eq!(m.queue_peak, Some(if n / 60 == 2 { 50 } else { 2 }));
                assert_eq!(
                    (m.skipped_frames, m.lagged_packets),
                    if n / 60 == 2 { (4, 3) } else { (0, 0) }
                );
                assert_eq!(m.min_fps, Some(20.));
                assert!((m.mean_kbps.unwrap() - 200.).abs() < 0.0001);
                assert!((m.mean_fps.unwrap() - 25.).abs() < 0.0001);
            }
        }
    }
}
