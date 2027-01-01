//! Correlate finished local segments with the native programme clock.
//! Never derive a position by adding the durations of earlier parts.
use super::RecordingFile;
use orange_program::scene::capture::health::Span;
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS recording_clocks(
    session TEXT NOT NULL, path TEXT NOT NULL, clock TEXT NOT NULL,
    PRIMARY KEY(session,path),
    FOREIGN KEY(session,path) REFERENCES local_recordings(session,path) ON DELETE CASCADE
);";

pub(super) const FILES: &str = "SELECT r.path,r.canvas,r.bytes,r.duration_ms,r.complete,
        EXISTS(SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path),
        EXISTS(SELECT 1 FROM kept_recordings k WHERE k.session=r.session AND k.path=r.path),
        c.clock FROM local_recordings r LEFT JOIN recording_clocks c ON c.session=r.session AND c.path=r.path
        WHERE r.session=?1 ORDER BY r.rowid";

pub(super) fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<RecordingFile> {
    let mut file = RecordingFile {
        path: row.get(0)?,
        canvas: row.get(1)?,
        bytes: row.get(2)?,
        duration_ms: row.get(3)?,
        complete: row.get(4)?,
        expired: row.get(5)?,
        kept: row.get(6)?,
        clock: row
            .get_ref(7)?
            .as_str()
            .ok()
            .and_then(|raw| serde_json::from_str(raw).ok()),
    };
    file.clock = file.programme_clock();
    Ok(file)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingClock {
    pub run: u64,
    pub part: u32,
    pub first_48k: u64,
    pub last_48k: u64,
    pub step_48k: u64,
}

impl RecordingClock {
    fn valid(self, duration_ms: u64) -> bool {
        self.run > 0
            && self.part > 0
            && matches!(self.step_48k, 1600 | 1920)
            && self.first_48k <= self.last_48k
            && self.first_48k.is_multiple_of(self.step_48k)
            && self.last_48k.is_multiple_of(self.step_48k)
            && self.last_48k / 48 - self.first_48k / 48 <= duration_ms
    }
    /// Intersect on whole frame positions. Keep the 30 fps fraction until
    /// the MP4 player seeks. FLV stores differences of rounded timestamps.
    pub fn intersection(self, span: Span, duration_ms: u64) -> Option<Span> {
        if !self.valid(duration_ms) {
            return None;
        }
        let first = self
            .first_48k
            .max(span.start_48k)
            .checked_next_multiple_of(self.step_48k)?;
        let end = self.last_48k.min(span.end_48k);
        (first <= end).then(|| Span {
            start_48k: first,
            end_48k: end - end % self.step_48k,
        })
    }
    pub fn position(self, sample: u64, mp4: bool) -> Option<u64> {
        if !self.valid(u64::MAX)
            || !(self.first_48k..=self.last_48k).contains(&sample)
            || !sample.is_multiple_of(self.step_48k)
        {
            return None;
        }
        Some(if mp4 {
            sample - self.first_48k
        } else {
            (sample / 48 - self.first_48k / 48) * 48
        })
    }
}

impl RecordingFile {
    pub fn programme_clock(&self) -> Option<RecordingClock> {
        self.clock.filter(|clock| {
            self.complete
                && !self.expired
                && self.bytes != 0
                && matches!(self.canvas.as_str(), "landscape" | "portrait")
                && clock.valid(self.duration_ms)
        })
    }
}

pub(super) fn save(
    tx: &Transaction<'_>,
    session: &str,
    file: &RecordingFile,
) -> rusqlite::Result<()> {
    if let Some(clock) = file.programme_clock() {
        tx.execute(
            "INSERT INTO recording_clocks(session,path,clock) VALUES(?1,?2,?3)
            ON CONFLICT(session,path) DO UPDATE SET clock=excluded.clock",
            params![
                session,
                file.path,
                serde_json::to_string(&clock).expect("numeric recording clock")
            ],
        )?;
    } else if file.expired || file.complete {
        tx.execute(
            "DELETE FROM recording_clocks WHERE session=?1 AND path=?2",
            params![session, file.path],
        )?;
    }
    Ok(())
}

#[test]
fn fractional_frames_are_rounded_only_for_flv_and_never_into_a_gap() {
    let clock = RecordingClock {
        run: 2,
        part: 3,
        first_48k: 3200,
        last_48k: 8000,
        step_48k: 1600,
    };
    assert_eq!(clock.position(4800, true), Some(1600));
    assert_eq!(clock.position(4800, false), Some(34 * 48));
    assert_eq!(clock.position(3201, false), None);
    let span = |start_48k, end_48k| Span { start_48k, end_48k };
    assert_eq!(clock.intersection(span(0, 3199), 100), None);
    assert_eq!(clock.intersection(span(8001, 9200), 100), None);
    assert_eq!(
        clock.intersection(span(3500, 7599), 100),
        Some(span(4800, 6400))
    );
    assert_eq!(
        clock.intersection(span(8000, 9000), 100),
        Some(span(8000, 8000))
    );
    assert_eq!(clock.intersection(span(0, 9600), 99), None);
    assert_eq!(clock.intersection(span(u64::MAX, u64::MAX), 100), None);
    assert_eq!(
        RecordingClock {
            step_48k: 0,
            ..clock
        }
        .intersection(span(0, 9600), 100),
        None
    );
}
