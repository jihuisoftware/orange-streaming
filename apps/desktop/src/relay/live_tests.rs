//! Shared resources for isolated Windows room integration tests.
use super::{Action, Canvas, Manager, Snapshot};
mod mix_memory;
mod placement;
mod prompter;
mod reconnect;
use crate::production::tests::path;
use eframe::egui::{self, Event, PointerButton};
use serde_json::{Value, json};
use std::{
    net::{SocketAddr, TcpListener},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Session<'a>(pub(super) &'a Manager, pub(super) String);
impl Session<'_> {
    pub(super) fn wait(&self, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let until = Instant::now() + Duration::from_secs(80);
        loop {
            let s = self.snapshot();
            if test(&s) {
                return s;
            }
            assert!(
                Instant::now() < until && s.source != "failed" && s.cue["state"] != "failed",
                "source={} mode={} cue={} version={} renderer={}",
                s.source,
                s.mode,
                s.cue["state"],
                s.voice_input["version"],
                s.programme["rendering"]
            );
            thread::sleep(Duration::from_millis(35));
        }
    }
    pub(super) fn snapshot(&self) -> Snapshot {
        let s = self
            .0
            .preview(Canvas::Landscape, false, None)
            .unwrap()
            .expect("worker not running");
        assert_eq!(s.session_id.as_deref(), Some(self.1.as_str()));
        s
    }
    pub(super) fn send(&self, cmd: Action) -> std::io::Result<Option<Snapshot>> {
        self.0.execute(cmd, Some((self.1.clone(), 0)))
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        if !self.1.is_empty() {
            let _ = self.send(Action::Stop);
        }
    }
}

pub(super) fn click<T>(
    label: &str,
    mut draw: impl FnMut(Vec<Event>) -> (egui::FullOutput, Option<T>),
) -> Option<T> {
    let until = Instant::now() + Duration::from_secs(7);
    let mut last = String::new();
    let pos = loop {
        let (out, action) = draw(vec![]);
        assert!(action.is_none());
        let mut labels = vec![];
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                let r = t.visual_bounding_rect().intersect(shape.clip_rect);
                if r.is_positive() {
                    labels.push((t.galley.job.text.as_str(), r.center()));
                }
            }
        }
        let names = labels.iter().map(|v| v.0).collect::<Vec<_>>().join("|");
        if names == last
            && let Some((_, pos)) = labels.iter().find(|(name, _)| name.starts_with(label))
        {
            break *pos;
        }
        last = names;
        assert!(Instant::now() < until, "missing {label} in {last}");
        thread::sleep(Duration::from_millis(20));
    };
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(vec![Event::PointerMoved(pos), button(true)]);
    draw(vec![button(false)]).1
}

pub(super) fn port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
pub(super) fn manager() -> Manager {
    Manager {
        executable: path("ORANGE_TEST_MEDIA_WORKER"),
        input: "127.0.0.1:0".parse().unwrap(),
        address: port(),
        token: crate::secrets::token().unwrap(),
        ingest_key: "local".into(),
    }
}

/// One isolated, host-free room with a real worker, MP4 and optional
/// landscape and portrait receivers. The caller owns shutdown and decode.
pub(super) fn local_scene<'m>(
    manager: &'m Manager,
    dir: &Path,
    room_id: i64,
    revision: i64,
    intro: super::Scene,
    live: bool,
) -> (
    Session<'m>,
    Vec<crate::production::tests::Receiver>,
    Snapshot,
) {
    use super::{Mix, Platform, Recording, StartSource, Target};
    use crate::production::tests::listen;
    let id = crate::secrets::token().unwrap();
    let source = StartSource::Scene(intro, None);
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id,
        revision,
        title: "Local scene".into(),
        actor_key: "scene".into(),
    };
    let recording: Recording = serde_json::from_value(
        json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":120}),
    )
    .unwrap();
    let mut sinks = vec![];
    let mut targets = vec![];
    for (i, (name, platform, canvas)) in [
        ("one", Platform::Youtube, Canvas::Landscape),
        ("two", Platform::Twitch, Canvas::Portrait),
    ]
    .into_iter()
    .enumerate()
    {
        if !live {
            continue;
        }
        let address = port().to_string();
        sinks.push(listen(dir, &address, name));
        targets.push((
            format!("output-{}", i + 1),
            Target {
                trust_anchor: None,
                combined: String::new(),
                canvas,
                platform,
                server: format!("rtmp://{address}/live"),
                key: "studio-check".into(),
            },
        ));
    }
    manager
        .start(
            targets,
            source,
            Some(session),
            Some(recording),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
    let run = Session(manager, id);
    let initial = run.wait(|s| {
        s.card["room_lease"] == true
            && s.destinations.len() == if live { 2 } else { 0 }
            && s.destinations.iter().all(|d| d.current(0).is_some())
            && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1050
    });

    (run, sinks, initial)
}

pub(super) fn peaks(file: &Path, origin: u64, start: u64, end: u64, answer: u64) -> Value {
    let bytes = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(bytes.status.success());
    let samples = bytes.stdout.as_chunks::<2>().0;
    let peak = |a: u64, b: u64| {
        samples[(a - origin) as usize..(b - origin) as usize]
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    assert!(end > start + 38400 && answer > end);
    let question = peak(start + 9600, end - 9600);
    let spoken = peak(answer, answer + 19200);
    assert!(
        question <= 8 && spoken > 500,
        "hold {question}, reply {spoken}"
    );
    json!({"origin_48k":origin,"samples":samples.len(),"hold_peak":question,"answer_peak":spoken})
}
