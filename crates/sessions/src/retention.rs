//! Path associations stay in local history. Retention is enforced by the
//! running recorder even if the history database becomes unavailable.
use super::{Reporter, Transaction, Work, mpsc, params};
use orange_program::recording::retention::Keep;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS kept_recordings(
 session TEXT NOT NULL, path TEXT NOT NULL, run INTEGER NOT NULL, part INTEGER NOT NULL,
 PRIMARY KEY(session,path),UNIQUE(session,run,part),
 FOREIGN KEY(session,path) REFERENCES local_recordings(session,path));";

impl Reporter {
    pub fn kept(&self, edit: Keep, path: String) -> Option<mpsc::Receiver<bool>> {
        if !edit.valid() || path.is_empty() || !self.status().0 {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx.try_send(Work::Kept(edit, path, tx)).ok()?;
        Some(rx)
    }
}

pub(super) fn save(
    tx: &Transaction<'_>,
    id: &str,
    edit: Keep,
    path: &str,
) -> rusqlite::Result<bool> {
    let changed = tx.execute(
        "INSERT OR IGNORE INTO kept_recordings(session,path,run,part)
         SELECT r.session,r.path,?3,?4 FROM local_recordings r
         WHERE r.session=?1 AND r.path=?2 AND NOT EXISTS (
           SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path)",
        params![id, path, edit.run, edit.part],
    )?;
    Ok(changed == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Journal, Launch, RecordingFile, export, record};
    #[test]
    fn retention_is_scoped_to_a_known_live_file_and_survives_later_updates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let spec = Launch {
            id: "a".repeat(32),
            room_id: 9,
            revision: 2,
            title: "test".into(),
            actor_key: String::new(),
        };
        let mut journal = Journal::begin(root, &spec, "scene", "", &[]).unwrap();
        let history = journal.reporter();
        let write = |name: &str, expired, complete| {
            history.recording(RecordingFile {
                clock: None,
                path: name.into(),
                canvas: "portrait".into(),
                bytes: 1200,
                duration_ms: 1000,
                kept: false,
                expired,
                complete,
            })
        };
        let save = |path: &str, part| {
            history
                .kept(
                    Keep {
                        run: 1,
                        part,
                        limit: 2,
                    },
                    path.into(),
                )
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(4))
                .unwrap()
        };
        assert!(!save("private-one.mp4", 1));
        write("private-one.mp4", false, false);
        assert!(save("private-one.mp4", 1));
        assert!(!save("private-one.mp4", 1));
        write("private-one.mp4", false, true);
        write("private-two.mp4", true, true);
        assert!(!save("private-two.mp4", 2));
        journal.close("operator_stop").unwrap();
        let r = record(root, 9, &spec.id).unwrap();
        assert!(r.recordings[0].kept && r.recordings[0].complete && !r.recordings[0].expired);
        assert!(!r.recordings[1].kept && r.recordings[1].expired);
        let mut output = vec![];
        export(root, 9, &spec.id, &mut output).unwrap();
        let log = String::from_utf8(output).unwrap();
        assert!(log.contains("\"kept\":true") && !log.contains("private-"));
    }
}
