//! Keep mix readings independent of desk polling and transport availability.
use orange_program::mix::{Outputs, loudness::Report};
use orange_sessions::Reporter;

pub(super) struct Log {
    reporter: Option<Reporter>,
    latest: Option<Report>,
}

impl Log {
    pub fn new(reporter: Option<Reporter>) -> Self {
        Self {
            reporter,
            latest: None,
        }
    }
    pub fn observe<const N: usize>(&mut self, out: &Outputs<N>) {
        if self.reporter.is_none() {
            return;
        }
        let (Some(stream), Some(recording), Some(monitor)) = (
            out.stream.meter.loudness,
            out.recording.meter.loudness,
            out.monitor.meter.loudness,
        ) else {
            return;
        };
        if stream.tenths < 4
            || self
                .latest
                .is_some_and(|r| r.stream.tenths == stream.tenths)
        {
            return;
        }
        let minute = self.latest.map_or(0, |r| r.stream.tenths / 600);
        self.latest = Some(Report {
            finished: false,
            stream,
            recording,
            monitor,
        });
        if stream.tenths / 600 > minute {
            self.send(false);
        }
    }
    fn send(&self, finished: bool) {
        if let (Some(log), Some(mut report)) = (&self.reporter, self.latest) {
            report.finished = finished;
            log.observe(&serde_json::json!({"mix_loudness":report}));
        }
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        self.send(true);
    }
}

#[test]
fn loudness_checkpoints_are_bounded_and_only_typed_reports_enter_history() {
    use orange_program::mix::{InputBlock, Router};
    let dir = tempfile::tempdir().unwrap();
    let spec = orange_sessions::Launch {
        id: "ab".repeat(16),
        room_id: 1,
        revision: 1,
        title: "private".into(),
        actor_key: "scene".into(),
    };
    let mut journal =
        orange_sessions::Journal::begin(dir.path(), &spec, "scene", "test", &[]).unwrap();
    let mut log = Log::new(Some(journal.reporter()));
    let mut out = Router::default().mix(
        Default::default(),
        &[[0; 1920]; 3],
        None,
        &InputBlock::default(),
        &InputBlock::default(),
    );
    for n in [1, 3, 4, 599, 600, 600, 601, 1199, 1200, 1201] {
        for bus in [&mut out.stream, &mut out.recording, &mut out.monitor] {
            bus.meter.loudness.as_mut().unwrap().tenths = n;
        }
        log.observe(&out);
    }
    let mut bad = serde_json::json!(log.latest.unwrap());
    bad["monitor"]["raw"] = "private-identifier".into();
    journal
        .reporter()
        .observe(&serde_json::json!({"mix_loudness":bad}));
    drop(log);
    journal.close("operator_stop").unwrap();
    let mut buf = Vec::new();
    orange_sessions::export(dir.path(), 1, &spec.id, &mut buf).unwrap();
    let text = String::from_utf8(buf).unwrap();
    assert!(!text.contains("private-identifier"));
    let reports = text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter_map(|row| row.get("mix_loudness").cloned())
        .map(|v| serde_json::from_value::<Report>(v).unwrap())
        .map(|r| (r.stream.tenths, r.finished))
        .collect::<Vec<_>>();
    assert_eq!(reports, [(600, false), (1200, false), (1201, true)]);
}
