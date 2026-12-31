//! Force the desk to populate its clean-only thumbnail before asking the
//! room overview for the same session. Only the public layout may leave it.
use super::*;
use crate::relay::{
    Mix, Platform, Recording as FileRecording, StartSource, Target, live_tests::port,
};
use orange_program::scene::{
    Rect,
    capture::curtain::{Edit, regions::Change as Region},
};

fn read(manager: &Manager, room: i64, session: &str, modern: bool) -> Report {
    let mut cmd = json!({"command":"room_monitor","room_id":room,"session_id":session});
    if modern {
        cmd["picture_policy"] = true.into();
    }
    let raw = request(manager.address, &manager.token, cmd)
        .unwrap()
        .unwrap();
    for name in [
        "private-scene",
        "private-target",
        "private-key",
        "mask_rect",
        "capture_cover",
        "placement",
        "studio-check",
        "127.0.0.1",
    ] {
        assert!(!raw.to_string().contains(name));
    }
    let r: Report = serde_json::from_value(raw).unwrap();
    assert_eq!(r.picture_policy.is_some(), modern);
    if let Some(policy) = r.picture_policy {
        assert_eq!(policy.clean_only, Some(Canvas::Portrait));
        assert!(!policy.mask_pending || r.frames.is_empty());
    }
    assert!(r.matches(room, session));
    assert!(r.frames.iter().all(|p| p.canvas == Canvas::Landscape));
    r
}

fn check_movie(file: &Path, private: bool, origin: u64, mask: u64) -> [usize; 2] {
    let output = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args([
            "-an",
            "-vf",
            "scale=8:8:flags=area",
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let (frames, tail) = output.stdout.as_chunks::<192>();
    assert!(tail.is_empty());
    let mut counts = [0; 2];
    for (i, frame) in frames.iter().enumerate() {
        let late = origin + i as u64 * 1920 >= mask;
        counts[usize::from(late)] += 1;
        assert!(
            frame.as_chunks::<3>().0.iter().all(|&[r, g, b]| {
                if private {
                    g > 150 && r < 70 && b < 70
                } else if late {
                    r < 40 && g < 40 && b < 40
                } else {
                    r > 150 && g < 70 && b < 70
                }
            }),
            "unexpected colour at {i}"
        );
    }
    assert!(counts.iter().all(|&n| n >= 12));
    counts
}

#[test]
#[ignore = "Windows room identity, packaged media worker, FFmpeg and loopback"]
fn windows_wall_filters_clean_only_canvas_and_invalidates_old_mask_pictures() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let root = orange_sessions::user_data().unwrap();
    let mut db = RoomStore::open().unwrap();
    let (room, m) = endpoint(&mut db, "Privacy");
    let dir = home.join("room-privacy");
    std::fs::create_dir(&dir).unwrap();
    let address = port().to_string();
    let mut receiver = crate::production::tests::listen(&dir, &address, "public");
    let session = crate::secrets::token().unwrap();
    let launch = orange_sessions::Launch {
        id: session.clone(),
        room_id: room,
        revision: 1,
        title: "Privacy".into(),
        actor_key: "scene".into(),
    };
    let mut scene = Scene::new(1, "private-scene".into());
    scene.background = [20, 215, 35];
    scene.add(Input::Solid { rgb: [222, 25, 10] }).unwrap();
    scene.layers[0].overlay = true;
    let recording:FileRecording=serde_json::from_value(json!({"directory":dir,"canvas":"portrait","clean":true,"container":"mp4","segment_seconds":120})).unwrap();
    let target = Target {
        trust_anchor: None,
        combined: String::new(),
        canvas: Canvas::Landscape,
        platform: Platform::Custom,
        server: format!("rtmp://{address}/live"),
        key: "studio-check".into(),
    };
    m.start(
        vec![("output-1".into(), target)],
        StartSource::Scene(scene, None),
        Some(launch),
        Some(recording),
        Some(Mix::default()),
        None,
    )
    .unwrap()
    .unwrap();
    let mut run = Session(&m, session.clone());
    let first = run.wait(|s| {
        s.recording["duration_ms"].as_u64().unwrap_or_default() > 1150
            && s.destinations
                .first()
                .is_some_and(|d| d.current(0).is_some())
    });
    let deadline = Instant::now() + Duration::from_secs(6);
    let private_sample = loop {
        let desk = m.preview(Canvas::Portrait, true, None).unwrap().unwrap();
        if let Some(p) = desk.preview {
            assert_eq!(p.canvas, Canvas::Portrait);
            let pixels = crate::viewing::thumbnail(&p.jpeg, Canvas::Portrait).unwrap();
            assert!(pixels.pixels.iter().all(|v| v.g() > 150 && v.r() < 70));
            break p.sample_48k;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(30));
    };
    let mut screen = Screen {
        ctx: egui::Context::default(),
        wall: Default::default(),
        rows: orange_sessions::running(&root).unwrap(),
        names: db.rooms().unwrap(),
        pixels: Default::default(),
    };
    screen.press("开启多房间监看");
    let ready = |screen: &Screen, mask: Option<u64>| {
        screen.wall.tiles[&room].view.as_ref().is_some_and(|v| {
            assert!(v.pictures.iter().all(|p| p.canvas == Canvas::Landscape));
            let Some(p) = v.pictures.first() else {
                return false;
            };
            let color = screen.pixels[&p.texture.id()];
            v.report
                .picture_policy
                .is_some_and(|policy| policy.clean_only == Some(Canvas::Portrait))
                && match mask {
                    None => color[0] > 150 && color[1] < 70,
                    Some(at) => p.sample >= at && color.iter().all(|&channel| channel < 40),
                }
        })
    };
    screen.wait(|s| ready(s, None));
    let before = read(&m, room, &session, true);
    assert_eq!(before.frames.len(), 1);
    assert_eq!(read(&m, room, &session, false).frames.len(), 1);
    let original = before.frames[0].sample_48k;
    let live = run.snapshot();
    let cover = &live.scene["capture_cover"];
    run.send(Action::CaptureCover(Edit::OutputMask {
        change: Region::Add {
            canvas: Canvas::Landscape,
            both: false,
            rect: Rect::FULL,
        },
        version: live.scene["version"].as_u64().unwrap(),
        gate: live.standby.unwrap().clock_gate(),
        revision: cover["revision"].as_u64().unwrap(),
        seen_ms: cover["now_ms"].as_u64().unwrap(),
    }))
    .unwrap();
    let confirmed = run.wait(|s| {
        let status = &s.scene["capture_cover"];
        status["pending"] == false && status["revision"] != cover["revision"]
    });
    let at = confirmed.scene["capture_cover"]["sample_48k"]
        .as_u64()
        .unwrap();
    assert!(at > original);
    let mut empty = 0;
    for _ in 0..8 {
        for modern in [true, false] {
            let r = read(&m, room, &session, modern);
            assert!(r.minimum_sample >= at);
            empty += usize::from(r.frames.is_empty());
            for p in r.frames {
                assert!(p.sample_48k >= at);
                let thumb = crate::viewing::thumbnail(&p.jpeg, p.canvas).unwrap();
                assert!(
                    thumb
                        .pixels
                        .iter()
                        .all(|v| v.r() < 40 && v.g() < 40 && v.b() < 40)
                );
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
    screen.wait(|s| ready(s, Some(at)));
    let end = run.wait(|s| through_sample(s) >= at + 48000);
    assert_eq!(end.recording["run"], first.recording["run"]);
    assert_eq!(
        end.destinations[0].connection,
        first.destinations[0].connection
    );
    let raw = request(m.address, &m.token, json!({"command":"snapshot"}))
        .unwrap()
        .unwrap();
    let origin = raw["destinations"][0]["source_origin_ms"].as_u64().unwrap() * 48;
    run.send(Action::Stop).unwrap();
    run.1.clear();
    finish(&mut receiver);
    let record = orange_sessions::record(&root, room, &session).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete && record.recording_runs[0].clean);
    assert!(
        record
            .outputs
            .iter()
            .all(|d| d.connections.total == 1 && d.retries == 0)
    );
    let public = check_movie(&dir.join("public.flv"), false, origin, at);
    let private = check_movie(Path::new(&record.recordings[0].path), true, 0, at);
    println!(
        "Multiview privacy {}",
        json!({"desk_clean_48k":private_sample,"public_48k":original,"mask_48k":at,
        "post_mask_probes":16,"empty_while_waiting":empty,"private_excluded":true,"old_frames_rejected":true,
        "public_frames":public,"private_frames":private,"retries":0,"sealed":true})
    );
}

fn through_sample(s: &crate::relay::Snapshot) -> u64 {
    s.mix["input_mute"]["through_48k"]
        .as_u64()
        .unwrap_or_default()
}
