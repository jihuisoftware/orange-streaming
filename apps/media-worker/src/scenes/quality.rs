//! Input observations start at the first programme poll, not during preflight.
//! A take starts a fresh series, even for the same scene and layer identifiers.
use orange_capture::{Snapshot, quality::Tracker};
use orange_program::scene::{
    Scene,
    capture::health::{Change, Event, Peaks, Reading},
};
use orange_sessions::Reporter;
use std::collections::BTreeMap;

const MINUTE: u64 = 48_000 * 60;
const MAX_CHANGES: u32 = 8;

#[derive(Default)]
pub(super) struct Log {
    pub tracker: Tracker,
    reporter: Option<Reporter>,
    progress: BTreeMap<u32, Series>,
}

struct Series {
    start: u64,
    at: u64,
    reading: Reading,
    peaks: Peaks,
    changes: u32,
    suppressed: u64,
}
impl Series {
    fn new(at: u64, reading: Reading, peaks: Peaks) -> Self {
        Self {
            start: at,
            at,
            reading,
            peaks,
            changes: 0,
            suppressed: 0,
        }
    }

    fn event(&self, change: Change) -> Event {
        Event {
            start_48k: self.start,
            sample_48k: self.at,
            change,
            reading: self.reading,
            peaks: Some(self.peaks),
            suppressed: self.suppressed,
        }
    }

    fn update(&mut self, at: u64, reading: Reading, peaks: Peaks, mut send: impl FnMut(Event)) {
        if self.at / MINUTE != at / MINUTE {
            send(self.event(Change::Minute));
            self.changes = 0;
        }
        let old = std::mem::replace(&mut self.reading, reading);
        self.at = at;
        self.peaks = peaks;
        if old.available == reading.available {
            return;
        }
        if self.changes >= MAX_CHANGES {
            self.suppressed += 1;
            return;
        }
        self.changes += 1;
        let change = if !reading.available {
            Change::Interrupted
        } else if old.first_frame_ms.is_none() {
            Change::Ready
        } else {
            Change::Recovered
        };
        send(self.event(change));
    }
}

impl Log {
    pub fn new(reporter: Option<Reporter>) -> Self {
        Self {
            reporter,
            tracker: Tracker::default(),
            progress: BTreeMap::new(),
        }
    }
    pub fn observe(&mut self, scene: &Scene, snapshot: &Snapshot, at: u64) {
        let readings = self.tracker.sample_programme(scene, snapshot, at);
        let Some(reporter) = &self.reporter else {
            return;
        };
        let send = |event: Event| reporter.observe(&serde_json::json!({"video_input":event}));
        for (reading, peaks) in readings {
            match self.progress.entry(reading.layer) {
                std::collections::btree_map::Entry::Vacant(v) => {
                    let series = v.insert(Series::new(at, reading, peaks));
                    send(series.event(Change::Start));
                }
                std::collections::btree_map::Entry::Occupied(mut v) => {
                    v.get_mut().update(at, reading, peaks, send)
                }
            }
        }
    }
    pub fn finish(&mut self) {
        if let Some(reporter) = self.reporter.take() {
            for (_, series) in std::mem::take(&mut self.progress) {
                reporter.observe(&serde_json::json!({"video_input":series.event(Change::End)}));
            }
        }
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::{
        Input,
        capture::{Kind, Target},
    };

    #[test]
    fn bounded_history_preserves_totals_and_drops_source_identity() {
        let dir = tempfile::tempdir().unwrap();
        let spec = orange_sessions::Launch {
            id: "a5".repeat(16),
            room_id: 1,
            revision: 1,
            title: "private-room".to_owned(),
            actor_key: "scene".into(),
        };
        let mut journal =
            orange_sessions::Journal::begin(dir.path(), &spec, "scene", "private", &[]).unwrap();
        let mut scene = Scene::new(2, "private-scene".into());
        let id = scene
            .add(Input::Capture {
                source: Kind::Camera,
                standby_on_loss: false,
                stretch: false,
                target: Some(Target::Camera {
                    group: "secret-device".into(),
                    stream: "secret-stream".into(),
                    max_width: 640,
                    fps: 25,
                }),
            })
            .unwrap();
        let mut log = Log::new(Some(journal.reporter()));
        let mut snap = Snapshot::default();
        snap.instances.insert(id, 987654321);
        snap.issues.insert(id, "private-driver-label");
        log.observe(&scene, &snap, 0);
        for n in 1..=21 {
            if n % 2 == 1 {
                snap.issues.clear();
                snap.frames
                    .insert(id, std::sync::Arc::new(image::RgbaImage::new(16, 8)));
            } else {
                snap.frames.clear();
                snap.issues.insert(id, "private-driver-label");
            }
            log.observe(&scene, &snap, n * 1920);
        }
        let mut image = image::RgbaImage::new(16, 8);
        image.put_pixel(8, 4, image::Rgba([0, 0, 255, 255]));
        snap.frames.insert(id, std::sync::Arc::new(image));
        log.observe(&scene, &snap, MINUTE - 1920);
        log.observe(&scene, &snap, MINUTE);
        snap.frames.clear();
        snap.issues.insert(id, "private-driver-label");
        log.observe(&scene, &snap, MINUTE + 1920);
        drop(log);
        journal.close("operator_stop").unwrap();
        let mut bytes = vec![];
        orange_sessions::export(dir.path(), 1, &spec.id, &mut bytes).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        for key in [
            "secret-device",
            "secret-stream",
            "private-driver-label",
            "private-scene",
            "987654321",
        ] {
            assert!(!text.contains(key));
        }
        let events = text
            .lines()
            .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
            .filter_map(|v| v.get("video_input").cloned())
            .map(|v| serde_json::from_value::<Event>(v).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(events.len(), 12);
        assert_eq!(events[0].change, Change::Start);
        assert_eq!(events[1].change, Change::Ready);
        assert_eq!(events[9].change, Change::Minute);
        assert_eq!(events[10].change, Change::Interrupted);
        assert_eq!(events[11].change, Change::End);
        assert_eq!(events[11].suppressed, 13);
        assert_eq!(events[11].reading.interruptions, 11);
        assert_eq!(events[11].reading.recoveries, 10);
        assert!(events[0].reading.content.is_none());
        assert!(events[1].reading.content.unwrap().near_black);
        assert_eq!(events[9].reading.content.unwrap().changes, 1);
        assert!(!events[9].reading.content.unwrap().near_black);
        assert_eq!(events[11].reading.content.unwrap().changes, 1);
        assert!(events[11].description().contains("取样变化 1 次"));
        let mut invalid = serde_json::json!(events[9]);
        invalid["reading"]["content"]["grid"] = serde_json::json!("private");
        assert!(serde_json::from_value::<Event>(invalid).is_err());
    }
}
