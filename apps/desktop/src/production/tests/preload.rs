//! Stage a real clip and transparent presenter without starting either clock.
//! This is the same authenticated loopback socket as the operator desk.
use super::*;
use orange_program::scene::{Input, Scene};

pub(super) fn click(panel: &mut Panel, editor: &mut Editor, label: &str) {
    let ctx = egui::Context::default();
    click_in(&ctx, panel, editor, label, &[]);
}

pub(super) fn click_in(
    ctx: &egui::Context,
    panel: &mut Panel,
    editor: &mut Editor,
    label: &str,
    private: &[&str],
) {
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(
                        1280.,
                        1850. + 180. * panel.destinations.len().saturating_sub(2) as f32,
                    ),
                )),
                ..Default::default()
            },
            |ctx| {
                assert!(panel.dock(ctx, editor, true));
                egui::CentralPanel::default().show(ctx, |_| {});
            },
        )
    };
    draw(vec![]);
    draw(vec![]);
    let output = draw(vec![]);
    for item in &output.shapes {
        if let egui::Shape::Text(t) = &item.shape {
            assert!(
                !private.iter().any(|text| t.galley.job.text.contains(text)),
                "private publish data was painted"
            );
        }
    }
    let pos = output
        .shapes
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(t) = &item.shape
                && t.galley.job.text == label
            {
                let r = t.visual_bounding_rect().intersect(item.clip_rect);
                return r.is_positive().then(|| r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    for pressed in [true, false] {
        draw(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]);
    }
}

pub(super) fn ready(run: &worker::Run) -> Value {
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        let state = run.state();
        if state.snapshot["scene"]["preload"]["ready"] == true && state.loading_slot.is_none() {
            return state.snapshot;
        }
        assert!(
            state.result.is_none() && Instant::now() < until,
            "preload failed {:?} {:?}",
            state.note,
            state.result
        );
        thread::sleep(Duration::from_millis(30));
    }
}

fn verify_movie(file: &std::path::Path, cover: u64, restore: u64, cut: u64) {
    let tool = |name: &str| {
        Command::new(path("FFMPEG_BIN").join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
    };
    let probe = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=codec_type,pts_time",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let packets: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let mut counts = [0, 0];
    for (i, kind, step) in [(0, "video", 0.040), (1, "audio", 1024. / 48000.)] {
        let times: Vec<f64> = packets["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["codec_type"] == kind)
            .map(|p| p["pts_time"].as_str().unwrap().parse().unwrap())
            .collect();
        assert!(times.len() > 80);
        assert!(
            times
                .iter()
                .enumerate()
                .all(|(index, t)| (t - times[0] - index as f64 * step).abs() < 0.002)
        );
        counts[i] = times.len();
    }
    let decode = |args: &[&str]| {
        let result = tool("ffmpeg")
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(result.status.success());
        result.stdout
    };
    let video = decode(&[
        "-vf",
        "scale=64:64:flags=neighbor",
        "-an",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
    ]);
    let audio = decode(&["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert_eq!(video.len(), counts[0] * 12288);
    assert!(audio.len() / 2 > cut as usize + 48000);
    assert!(cover < restore && restore < cut && cut.is_multiple_of(1920));
    for (i, frame) in video.as_chunks::<12288>().0.iter().enumerate() {
        let t = i as u64 * 1920;
        let offset = 3 * (23 * 64 + 12);
        let rgb = &frame[offset..offset + 3];
        let pattern = rgb[0] > 165 && rgb[1] > 165 && rgb[2] < 85;
        assert_eq!(
            pattern,
            t < cover || (restore..cut).contains(&t),
            "unexpected frame {i} at {t}"
        );
    }
    println!(
        "Decoded {} video frames, {} audio packets, test bars changed at frames {}, {}, {}",
        counts[0],
        counts[1],
        cover / 1920,
        restore / 1920,
        cut / 1920
    );
}

#[test]
#[ignore = "isolated packaged worker, bundled MP4, 2D presenter and FFmpeg, no real devices"]
fn frozen_assets_start_on_take_and_never_leak_beforehand() {
    let (dir, mut editor, mut panel) = prepare("frozen");
    let mut cfg = panel.config(&editor, &nonce().unwrap()).unwrap();
    let mut scene = ImageStore::new(&background::root())
        .import_scene_from(
            &include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/templates/OrangeLive.orange-scene"
            ))[..],
        )
        .unwrap();
    scene.name = "待切素材".into();
    let duck = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    scene
        .add(Input::Avatar {
            digest: duck.content_digest().unwrap().into(),
        })
        .unwrap();
    cfg["scene_host"] = json!({"asset":duck,"name":"预载主持"});
    panel.open = true;
    panel.active = Some(worker::Run::start(panel.exe.clone(), cfg, Default::default()).unwrap());
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1200
    });
    let version = &initial["scene"]["version"];
    let preload = |id: &str, gate: &Value, target: &Scene| {
        json!({"command":"preload_scene","slot":id,"expected":version,
        "gate":gate,"scene":target,"captures":target.bindings()})
    };
    let gate = &initial["standby"]["revision"];
    let mut missing = Scene::new(3, "缺少图片".into());
    missing
        .add(Input::Image {
            digest: "a".repeat(64),
            stretch: false,
        })
        .unwrap();
    assert!(
        run.fixture_command(preload(&nonce().unwrap(), gate, &missing))
            .is_err()
    );
    let bad = run
        .fixture_command(json!({"command":"snapshot","preview":false}))
        .unwrap();
    assert!(bad["scene"]["preload"].is_null() && bad["scene"]["version"] == *version);
    click(&mut panel, &mut editor, "预载预览素材");
    ready(panel.active.as_ref().unwrap());
    click(&mut panel, &mut editor, "取消预载");
    let run = panel.active.as_ref().unwrap();
    wait(run, |s| s["scene"]["preload"].is_null());
    let old = nonce().unwrap();
    run.fixture_command(preload(&old, gate, &scene)).unwrap();
    let take = |id: &str, target: &Scene| json!({"command":"take_scene","expected":version,"scene":target,"preload":id,"captures":target.bindings()});
    run.fixture_command(cover_command(&initial).unwrap())
        .unwrap();
    let covered = wait(run, |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false
    });
    assert!(run.fixture_command(take(&old, &scene)).is_err());
    assert!(run.fixture_command(preload(&old, gate, &scene)).is_err());
    run.fixture_command(json!({"command":"set_standby","expected":covered["standby"]["revision"],"active":false,"scene_version":version})).unwrap();
    let on = wait(run, |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    let slot = nonce().unwrap();
    let start = Instant::now();
    let reply = run
        .fixture_command(preload(&slot, &on["standby"]["revision"], &scene))
        .unwrap();
    let preload_ms = start.elapsed().as_millis();
    assert_eq!(reply["preloaded"], slot);
    let staged = ready(run);
    thread::sleep(Duration::from_millis(1500));
    let held = run.state().snapshot;
    assert_eq!(held["scene"]["version"], *version);
    assert_eq!(held["scene"]["pending"], false);
    assert!(held["scene"]["media"].as_array().unwrap().is_empty());
    assert_eq!(held["scene"]["host_present"], false);
    assert!(held["scene"]["renderer_pid"].is_null());
    assert!(
        held["recording"]["duration_ms"].as_u64().unwrap()
            > staged["recording"]["duration_ms"].as_u64().unwrap() + 800
    );
    monitor_frame(&dir, run, Canvas::Landscape, "still-live", true);
    let mut modified = scene.clone();
    modified.name.push('2');
    assert!(run.fixture_command(take(&slot, &modified)).is_err());
    let begin = Instant::now();
    assert_eq!(
        run.fixture_command(take(&slot, &scene)).unwrap()["accepted"],
        1
    );
    let accepted_ms = begin.elapsed().as_millis();
    assert_eq!(
        run.fixture_command(take(&slot, &scene)).unwrap()["accepted"],
        1
    );
    let active = wait(run, |s| {
        s["scene"]["version"] == 1
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["media"][0]["position"].as_u64().unwrap_or(0) > 0
    });
    assert_eq!(active["scene"]["name"], scene.name);
    assert_eq!(active["scene"]["media"][0]["loops"], 0);
    assert!(active["scene"]["preload"].is_null());
    let pos = active["scene"]["media"][0]["position"].as_u64().unwrap();
    assert!(pos < 48000, "playback advanced during preload {pos}");
    assert_eq!(active["recording"]["run"], initial["recording"]["run"]);
    let end = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > active["recording"]["duration_ms"].as_u64().unwrap() + 2300
    });
    assert_eq!(end["scene"]["version"], 1);
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
    verify_movie(
        &movies(&dir)[0],
        covered["standby"]["sample_48k"].as_u64().unwrap(),
        on["standby"]["sample_48k"].as_u64().unwrap(),
        active["scene"]["sample_48k"].as_u64().unwrap(),
    );
    let record = orange_sessions::record(
        &background::root(),
        1,
        initial["session_id"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut data = vec![];
    orange_sessions::export(
        &background::root(),
        1,
        initial["session_id"].as_str().unwrap(),
        &mut data,
    )
    .unwrap();
    let text = String::from_utf8(data).unwrap();
    assert!(!text.contains(&slot) && !text.contains(&old));
    println!(
        "Preload {preload_ms} ms, take accepted {accepted_ms} ms, first observed clip position {pos}, cut at {}",
        active["scene"]["sample_48k"]
    );
}

#[test]
#[ignore = "65 second real-time idle expiry check, temporary recording only"]
fn idle_slot_expires_without_publishing_or_restarting() {
    let (dir, editor, mut panel) = prepare("idle-slot");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1000
    });
    let version = &initial["scene"]["version"];
    let scene = Scene::new(9, "待切".into());
    let id = nonce().unwrap();
    run.fixture_command(
        json!({"command":"preload_scene","slot":id,"expected":version,
        "gate":initial["standby"]["revision"],"scene":scene,"captures":{}}),
    )
    .unwrap();
    let first = ready(run);
    let remain = first["scene"]["preload"]["remaining_ms"].as_u64().unwrap();
    assert!((55_000..=60_000).contains(&remain));
    let start = Instant::now();
    loop {
        let status = run.state();
        assert!(status.result.is_none() && start.elapsed() < Duration::from_secs(67));
        let s = status.snapshot;
        assert_eq!(s["scene"]["version"], *version);
        assert_eq!(s["session_id"], initial["session_id"]);
        assert_eq!(s["recording"]["run"], initial["recording"]["run"]);
        if s["scene"]["preload"].is_null() {
            let ms = start.elapsed().as_millis();
            assert!(ms + 700 >= u128::from(remain));
            assert!(s["recording"]["duration_ms"].as_u64().unwrap() > 58_000);
            println!("Idle slot first seen with {remain} ms remaining and cleared {ms} ms later");
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    assert!(run.fixture_command(json!({"command":"take_scene","preload":id,"scene":scene,"expected":version,"captures":{}})).is_err());
    assert_eq!(
        run.fixture_command(json!({"command":"snapshot","preview":false}))
            .unwrap()["scene"]["version"],
        *version
    );
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
}
