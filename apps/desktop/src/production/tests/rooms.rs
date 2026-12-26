//! Two independent local rooms, two outputs per room. The workers share
//! a profile and an image store, not a control token or an archive filter.
use super::*;
use crate::scene_studio::rooms::Catalog;
use std::path::Path;
#[test]
fn each_studio_room_keeps_only_its_own_video_profile() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (catalog, id) = Catalog::edit(root, None, "private name").unwrap();
    let second = catalog.path(root, id).unwrap();
    fs::create_dir_all(&second).unwrap();
    let mut scene = editor(root);
    let mut panel = Panel::new(&mut scene).unwrap();
    panel.bind_room(id, &second);
    panel.profile.rate = Rate::Fps30;
    panel.profile.bitrate_kbps = 4200;
    panel
        .destinations
        .push(destination("127.0.0.1:19578", Canvas::Portrait));
    let file = panel.video_path.as_ref().unwrap();
    save_video(file, &panel.profile).unwrap();
    let contents = fs::read_to_string(file).unwrap();
    for secret in ["private name", "127.0.0.1", "studio-check", &panel.token] {
        assert!(!contents.contains(secret));
    }
    assert!(!root.join("video.json").exists());
    let mut next = Panel::new(&mut scene).unwrap();
    next.bind_room(id, &second);
    assert_eq!(next.profile, panel.profile);
    assert!(next.destinations.is_empty() && next.recording.is_none() && !next.busy());
    next.external = true;
    next.recording = Some(default_recording(root.into()));
    assert_eq!(
        next.config(&scene, &nonce().unwrap()).unwrap()["session"]["room_id"],
        id
    );
    next.profile.bitrate_kbps = 0;
    assert!(save_video(file, &next.profile).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), contents);
    fs::write(file, b"broken").unwrap();
    let mut broken = Panel::new(&mut scene).unwrap();
    broken.bind_room(id, &second);
    assert!(broken.video_path.is_none() && !broken.note.is_empty());
    assert_eq!(fs::read(file).unwrap(), b"broken");
}
fn tool(name: &str) -> Command {
    Command::new(path("FFMPEG_BIN").join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}
fn verify(file: &Path, second: bool, portrait: bool) -> Value {
    let output = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_packets",
            "-show_entries",
            "stream=codec_name,width,height:packet=codec_type,pts_time",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let info: Value = serde_json::from_slice(&output.stdout).unwrap();
    let (w, h) = if portrait { (720, 1280) } else { (1280, 720) };
    assert!(
        info["streams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["codec_name"] == "h264" && s["width"] == w && s["height"] == h)
    );
    let time = |p: &Value| p["pts_time"].as_str().unwrap().parse::<f64>().unwrap();
    let mut counts = vec![];
    for (kind, step) in [("video", 0.040), ("audio", 1024. / 48000.)] {
        let packets = info["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["codec_type"] == kind)
            .collect::<Vec<_>>();
        assert!(packets.len() > 75);
        let first = time(packets[0]);
        for (index, packet) in packets.iter().enumerate() {
            assert!(
                (time(packet) - first - index as f64 * step).abs() < 0.002,
                "{} {kind} {index}",
                file.display()
            );
        }
        counts.push(packets.len());
    }
    let decode = |args: &[&str]| {
        let out = tool("ffmpeg")
            .args(["-v", "error", "-xerror", "-nostdin", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", file.display());
        out.stdout
    };
    let images = decode(&[
        "-an",
        "-vf",
        "scale=32:32:flags=area",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
    ]);
    let frames = images.as_chunks::<3072>().0;
    assert_eq!(frames.len(), counts[0]);
    let mut covered = 0;
    for (index, pic) in frames.iter().enumerate() {
        let green = pic
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] < 65 && p[1] > 135 && p[2] < 80);
        assert_eq!(green, second, "cross-room frame in {}", file.display());
        if !second && pic[0] < 70 && pic[1] < 70 && pic[2] < 85 {
            covered += 1;
        } else {
            assert_eq!(
                covered, 0,
                "main image returned after emergency cover at frame {index}"
            );
        }
    }
    if !second {
        assert!(covered >= 15 && covered < frames.len() - 25);
    }
    let audio = decode(&["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let peak = audio
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v).unsigned_abs())
        .max()
        .unwrap();
    assert!(if second { peak <= 2 } else { peak > 1000 });
    // Exclude both edges to allow for AAC priming and the shorter of the
    // last audio packet and the last frame. The entire interior must be mute.
    let silent_peak = if second {
        peak
    } else {
        let a = (frames.len() - covered + 4) * 1920;
        let b = (frames.len() - 4) * 1920;
        audio.as_chunks::<2>().0[a..b]
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    assert!(
        silent_peak <= 2,
        "audio escaped cover in {}",
        file.display()
    );
    json!({"frames":counts[0],"audio":counts[1],"covered":covered,"peak":peak,"silent_peak":silent_peak})
}
fn ready(s: &Value) -> bool {
    s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1800
        && s["destinations"]
            .as_array()
            .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
}

#[test]
#[ignore = "two packaged local studio workers, four FFmpeg receivers and two recordings"]
fn studio_rooms_keep_outputs_and_history_separate() {
    two_rooms(false);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "isolated studio profile, two workers, four FFmpeg receivers and a broken draft"]
fn emergency_cover_and_stop_without_opening_the_damaged_draft() {
    two_rooms(true);
}
fn two_rooms(rescue: bool) {
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(target_os = "macos") {
        "Library/Application Support/Orange Streaming/SceneStudio"
    } else {
        "Orange Streaming/SceneStudio"
    });
    fs::create_dir_all(&root).unwrap();
    let (catalog, id) = Catalog::edit(&root, None, "第二间 · 测试").unwrap();
    let second = catalog.path(&root, id).unwrap();
    fs::create_dir_all(&second).unwrap();
    let (a, mut scene_a, mut first) = prepare("room-a");
    let (b, _, mut other) = prepare("room-b");
    first.bind_room(1, &root);
    other.bind_room(id, &second);
    assert_ne!(first.token, other.token);
    let mut deck = Deck::default();
    deck.scenes[0].layers.clear();
    deck.scenes[0].name = "绿色测试".into();
    let file = b.join("green.png");
    image::RgbImage::from_pixel(320, 180, image::Rgb([20, 177, 35]))
        .save(&file)
        .unwrap();
    let store = ImageStore::new(&root);
    let digest = store.import_file(&file).unwrap();
    deck.scenes[0]
        .add(orange_program::scene::Input::Image {
            digest,
            stretch: true,
        })
        .unwrap();
    fs::write(
        second.join("draft.json"),
        serde_json::to_vec(&deck).unwrap(),
    )
    .unwrap();
    let mut scene_b = Editor::with_assets(deck, Ok(store)).independent();
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(5);
    while scene_b.ready().is_none() {
        assert!(Instant::now() < until);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| scene_b.edit(ui, |_| Ok(())));
        });
        thread::sleep(Duration::from_millis(20));
    }
    let ports = [0, 1, 2, 3].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let addresses = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    let mut receivers = [0, 1, 2, 3].map(|i| {
        listen(
            if i < 2 { &a } else { &b },
            &addresses[i],
            if i % 2 == 0 { "wide" } else { "tall" },
        )
    });
    first.destinations = vec![
        destination(&addresses[0], Canvas::Landscape),
        destination(&addresses[1], Canvas::Portrait),
    ];
    other.destinations = vec![
        destination(&addresses[2], Canvas::Landscape),
        destination(&addresses[3], Canvas::Portrait),
    ];
    begin(&mut first, &scene_a);
    let one = wait(first.active.as_ref().unwrap(), ready);
    begin(&mut other, &scene_b);
    let two = wait(other.active.as_ref().unwrap(), ready);
    assert_ne!(one["session_id"], two["session_id"]);
    let live = orange_sessions::running(&root).unwrap();
    assert_eq!(live.len(), 2);
    assert!(
        live.iter()
            .all(|row| row.targets == 2 && row.sending == 2 && !row.stale)
    );
    if rescue {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let _cleanup = background::Cleanup;
            let draft = root.join("draft.json");
            assert!(!draft.exists());
            fs::write(&draft, b"broken").unwrap();
            background::detach(&mut first);
            crate::profile::manager::tests::emergency_controls(
                root.parent().unwrap(),
                one["session_id"].as_str().unwrap(),
                &first.token,
                false,
            );
            assert_eq!(fs::read(&draft).unwrap(), b"broken");
            let history =
                orange_sessions::record(&root, 1, one["session_id"].as_str().unwrap()).unwrap();
            assert_eq!(
                history
                    .events
                    .iter()
                    .filter(|(_, _, k, _)| k == "studio_handoff")
                    .count(),
                1
            );
        }
    } else {
        press(&mut first, &mut scene_a, egui::Key::F6, true);
        wait(first.active.as_ref().unwrap(), |s| {
            s["standby"]["active"] == true && s["standby"]["pending"] == false
        });
        thread::sleep(Duration::from_millis(1050));
        stop(&mut first);
    }
    let check = wait(other.active.as_ref().unwrap(), ready);
    assert_eq!(check["standby"]["active"], false);
    let after = orange_sessions::running(&root).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, id);
    thread::sleep(Duration::from_millis(1700));
    let end = wait(other.active.as_ref().unwrap(), ready);
    assert_eq!(end["session_id"], two["session_id"]);
    assert!(
        end["recording"]["duration_ms"].as_u64().unwrap()
            > check["recording"]["duration_ms"].as_u64().unwrap() + 1000
    );
    stop(&mut other);
    for receiver in &mut receivers {
        finish(receiver);
    }
    assert!(orange_sessions::running(&root).unwrap().is_empty());
    let mut results = vec![];
    for (room, dir, initial) in [(1, &a, &one), (id, &b, &two)] {
        let sessions = orange_sessions::sessions(&root, room).unwrap();
        assert_eq!(sessions.len(), 1);
        let sid = &sessions[0].id;
        assert_eq!(sid, initial["session_id"].as_str().unwrap());
        let wrong = if room == 1 { id } else { 1 };
        assert!(orange_sessions::record(&root, wrong, sid).is_err());
        let record = orange_sessions::record(&root, room, sid).unwrap();
        assert_eq!(record.recordings.len(), 1);
        assert!(record.recordings[0].complete && record.outputs.iter().all(|o| o.retries == 0));
        assert!(Path::new(&record.recordings[0].path).starts_with(dir));
        let files = movies(dir);
        assert_eq!(files.len(), 1);
        let second = room == id;
        results.push(json!({"room":room,"mp4":verify(&files[0],second,false),
            "wide":verify(&dir.join("wide.flv"),second,false),"tall":verify(&dir.join("tall.flv"),second,true)}));
    }
    let report =
        json!({"os":std::env::consts::OS,"version":env!("CARGO_PKG_VERSION"),"rooms":results});
    eprintln!("{report}");
    fs::write(
        path("ORANGE_OUTPUT_TEST_HOME").join("rooms-verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "temporary source and target profiles, real workers and two local FFmpeg listeners"]
fn restored_playlists_require_confirmation_then_follow_the_transferred_media() {
    super::rotation::restored_rotation();
}
