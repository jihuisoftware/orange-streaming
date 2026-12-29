//! The second receiver exits on disconnect. Reopen the same address and time
//! the first independently decoded image while the other output stays live.
use super::*;
use crate::production::{
    dashboard::reconnect::Panel,
    tests::{finish, listen},
};
use crate::relay::{Action, Mix, Platform, Recording, StartSource, Target};
use std::{
    io::Read,
    process::{Child, Stdio},
    sync::mpsc,
};

struct Decoder(Child);
impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn decode(addr: &str) -> (Decoder, mpsc::Receiver<Instant>) {
    let mut ffmpeg = Decoder(
        Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-listen",
                "1",
                "-analyzeduration",
                "200000",
                "-probesize",
                "262144",
                "-i",
                &format!("rtmp://{addr}/live/studio-check"),
                "-an",
                "-vf",
                "scale=8:8:flags=area",
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut pipe = ffmpeg.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut image = [0u8; 192];
        if pipe.read_exact(&mut image).is_ok()
            && image
                .as_chunks::<3>()
                .0
                .iter()
                .all(|&[r, g, b]| g > 150 && r < 70 && b < 70)
        {
            let _ = tx.send(Instant::now());
        }
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    });
    (ffmpeg, rx)
}

#[test]
#[ignore = "disposable Windows room, packaged media worker and loopback FFmpeg"]
fn room_reconnect_recovers_decodable_video_after_the_listener_returns() {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join("relink-room");
    std::fs::create_dir(&dir).unwrap();
    let manager = manager();
    let id = crate::secrets::token().unwrap();
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: 1,
        revision: 1,
        title: "Reconnect".into(),
        actor_key: "scene".into(),
    };
    let mut scene = crate::relay::Scene::new(1, "Receiver".into());
    scene.add(orange_program::scene::Input::Pattern).unwrap();
    scene
        .add(orange_program::scene::Input::Solid { rgb: [20, 210, 20] })
        .unwrap();
    scene.tone = true;
    scene.validate().unwrap();
    let recording: Recording = serde_json::from_value(
        json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":120}),
    )
    .unwrap();
    let a = port().to_string();
    let mut healthy = listen(&dir, &a, "healthy");
    let b = port().to_string();
    let mut original = listen(&dir, &b, "first");
    let lane = |addr: &str, canvas| Target {
        trust_anchor: None,
        combined: String::new(),
        canvas,
        platform: Platform::Custom,
        server: format!("rtmp://{addr}/live"),
        key: "studio-check".into(),
    };
    manager
        .start(
            vec![
                ("first".into(), lane(&a, Canvas::Landscape)),
                ("second".into(), lane(&b, Canvas::Portrait)),
            ],
            StartSource::Scene(scene, None),
            Some(session),
            Some(recording),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
    let mut run = Session(&manager, id);
    let before = run.wait(|s| {
        s.recording["duration_ms"].as_u64().unwrap_or(0) > 2400
            && s.destinations.len() == 2
            && s.destinations
                .iter()
                .all(|d| d.reconnect_for.is_some() && d.current(0).is_some())
    });
    let channel = before
        .destinations
        .iter()
        .find(|d| d.destination == "second")
        .unwrap();
    let old = channel.connection;
    let ctx = egui::Context::default();
    let mut prompt = Panel::default();
    let mut press = |label: &str| {
        click(label, |events| {
            let mut op = None;
            let frame = ctx.run(
                egui::RawInput {
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        op = prompt.show(
                            ui,
                            before.session_id.as_deref(),
                            &channel.destination,
                            2,
                            channel.reconnect_for,
                            true,
                        );
                    });
                },
            );
            (frame, op)
        })
    };
    assert!(press("重连目标 2…").is_none());
    assert_eq!(press("确认重连目标 2"), Some(old));
    run.send(Action::ReconnectOutput("second".into(), old))
        .unwrap();
    finish(&mut original);
    let down = run.wait(|s| {
        s.destinations
            .iter()
            .any(|d| d.destination == "second" && d.state == "retrying")
    });
    assert!(
        down.destinations
            .iter()
            .find(|d| d.destination == "second")
            .unwrap()
            .reconnect_for
            .is_none()
    );
    assert!(
        run.send(Action::ReconnectOutput("second".into(), old))
            .is_err()
    );
    let start = Instant::now();
    let (mut replacement, frame) = decode(&b);
    let at = frame
        .recv_timeout(Duration::from_secs(30))
        .expect("replacement picture");
    let restored = run.wait(|s| {
        s.destinations
            .iter()
            .any(|d| d.destination == "second" && d.connection > old && d.current(0).is_some())
    });
    let current = restored
        .destinations
        .iter()
        .find(|d| d.destination == "second")
        .unwrap();
    assert!(
        run.send(Action::ReconnectOutput("second".into(), old))
            .is_err()
    );
    let untouched = before
        .destinations
        .iter()
        .find(|d| d.destination == "first")
        .unwrap();
    let check = restored
        .destinations
        .iter()
        .find(|d| d.destination == "first")
        .unwrap();
    assert_eq!(check.current(0), Some(untouched.connection));
    assert!(check.media_bytes > untouched.media_bytes);
    assert_eq!(restored.recording["run"], before.recording["run"]);
    assert_eq!(restored.recording["parts"], 1);
    assert_eq!(restored.recording["state"], "recording");
    run.send(Action::Stop).unwrap();
    finish(&mut healthy);
    let _ = replacement.0.kill();
    let record =
        orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
    run.1.clear();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let lane = record.outputs.iter().find(|o| o.id == "second").unwrap();
    assert_eq!(lane.interruptions.len(), 1);
    let gap = &lane.interruptions[0];
    assert_eq!(gap.operator_connection, Some(old));
    assert!(gap.end_ms.is_some() && gap.retries > 0 && gap.cause.is_some());
    eprintln!(
        "Room reconnect evidence {}",
        json!({"old":old,"new":current.connection,"first_decoded_ms":at.duration_since(start).as_millis(),
        "failed_attempts":gap.retries,"recovered":true,"recording_sealed":true,"healthy_continuous":true})
    );
}
