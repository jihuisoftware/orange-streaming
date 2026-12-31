//! End-to-end playlist controls and independent dual-canvas fixtures.
//! Every sender and receiver uses the disposable test profile and loopback.
mod finish;
mod timing;
use super::*;
use orange_program::scene::{Input, Scene, media::Clip};
use orange_program::video::Rate;
use std::path::Path;

fn current(p: &Panel) -> &worker::Run {
    p.active.as_ref().unwrap()
}
fn state(s: &Value) -> &Value {
    &s["scene"]["playlist"]
}
fn phase(s: &Value) -> &Value {
    &state(s)["event"]["phase"]
}
fn command(s: &Value, operation: &str) -> Value {
    json!({"command":"edit_playlist","run":state(s)["event"]["run"],
        "revision":state(s)["event"]["revision"],"operation":operation})
}
fn start(s: &Value, items: Vec<Value>, rounds: u32) -> Value {
    json!({"command":"start_playlist","playlist":{"expected":s["scene"]["version"],
        "gate":s["standby"]["revision"],"prior":state(s)["event"]["revision"].as_u64().unwrap_or(0),
        "automatic":s["scene"]["automatic"]["event"]["revision"].as_u64().unwrap_or(0),
        "rounds":rounds,"items":items}})
}
fn cut(scene: &Scene, seconds: u32) -> Value {
    json!({"scene":scene,"captures":scene.bindings(),"hold":{"kind":"seconds","seconds":seconds},
        "transition":{"effect":"cut","duration_ms":0}})
}
fn events(session: &str) -> Vec<Value> {
    room_events(1, session)
}
fn room_events(room: i64, session: &str) -> Vec<Value> {
    let record = orange_sessions::record(&background::root(), room, session).unwrap();
    // A split or incomplete file can fail the audit before either decoder
    // runs. Report bounded counters only. Never publish paths or log text.
    if record.recordings.len() != 1 || !record.recordings[0].complete {
        let parts = record.recordings.len();
        let sealed = record.recordings.iter().filter(|r| r.complete).count();
        let count = |kind: &str| {
            record
                .events
                .iter()
                .filter(|(_, _, k, _)| k == kind)
                .count()
        };
        let (skips, lag) =
            record
                .outputs
                .iter()
                .flat_map(|s| &s.minutes)
                .fold((0u64, 0u64), |(a, b), m| {
                    (
                        a.saturating_add(m.skipped_frames),
                        b.saturating_add(m.lagged_packets),
                    )
                });
        eprintln!(
            "Receiver recording audit {parts} {sealed} {} {} {skips} {lag} {}",
            count("encoder"),
            count("recording_failed"),
            record.lost
        );
    }
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut export = vec![];
    orange_sessions::export(&background::root(), room, session, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    for marker in [
        "private-playlist",
        "private-tone",
        "studio-check",
        "127.0.0.1",
        "control_token",
        "stream_key",
    ] {
        assert!(!text.contains(marker), "unexpected data in journal");
    }
    let rows = text
        .lines()
        .filter_map(|line| {
            let r: Value = serde_json::from_str(line).unwrap();
            (r["kind"] == "playlist").then(|| r["playlist"].clone())
        })
        .collect::<Vec<_>>();
    for (i, e) in rows.iter().enumerate() {
        assert_eq!(e["revision"], i + 1);
        if i > 0 {
            assert!(
                e["sample_48k"].as_u64().unwrap() >= rows[i - 1]["sample_48k"].as_u64().unwrap()
            );
        }
    }
    rows
}

#[test]
#[ignore = "packaged worker and an isolated profile, no camera or broadcaster account"]
fn color_tour_requires_confirmation_and_applies_the_saved_palette_on_the_programme_clock() {
    exercise_tour("color-tour", "填入配色示例", 5, "0.2.168", "Color")
}

#[test]
#[ignore = "packaged worker, isolated recording, no camera or platform"]
fn slide_tour_executes_all_eight_slides_only_after_confirmation() {
    exercise_tour("slide-tour", "填入滑动示例", 9, "0.2.175", "Slide")
}

#[test]
#[ignore = "packaged worker, disposable local recording and no platform"]
fn zoom_tour_executes_all_four_corner_moves_after_confirmation() {
    exercise_tour("zoom-tour", "填入缩放示例", 5, "0.2.183", "Zoom")
}

fn exercise_tour(case: &str, button: &str, count: usize, minimum: &str, name: &str) {
    let (dir, mut editor, mut p) = prepare(case);
    let storage = dir.join("saved-tour");
    fs::create_dir(&storage).unwrap();
    p.bind_room(1, &storage);
    p.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in ["场景轮播", button, "保存本房间轮播"] {
        click(&mut p, &mut editor, label);
    }
    assert!(!p.busy() && !p.unsaved_playlist());
    let saved = crate::production::playlist::preset::Preset::read_room(&storage)
        .unwrap()
        .unwrap();
    saved.check(&editor.saved_scenes()).unwrap();
    assert_eq!(
        (saved.len(), saved.rounds(), saved.minimum_room_reader()),
        (count, 1, minimum)
    );
    let saved = serde_json::to_value(saved).unwrap();
    begin(&mut p, &editor);
    let started = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
    });
    let session = started["session_id"].as_str().unwrap();
    click(&mut p, &mut editor, "核对轮播…");
    assert!(state(&current(&p).state().snapshot).is_null());
    click(&mut p, &mut editor, "确认开始轮播");
    let done = wait(current(&p), |s| phase(s) == "complete");
    assert_eq!(done["scene"]["version"], count);
    assert_eq!(done["scene"]["id"], 2);
    assert_eq!(done["recording"]["run"], started["recording"]["run"]);
    assert_eq!(done["recording"]["state"], "recording");
    assert_eq!(done["session_id"], session);
    stop(&mut p);
    let log = events(session);
    let steps = |phase: &str| {
        log.iter()
            .filter(|v| v["phase"] == phase)
            .collect::<Vec<_>>()
    };
    let triggered = steps("triggered");
    let applied = steps("applied");
    assert_eq!((triggered.len(), applied.len()), (count, count));
    let mut takes = vec![];
    for (i, (a, b)) in triggered.iter().zip(&applied).enumerate() {
        let template = &saved["items"][i]["entry"];
        assert_eq!(a["transition"], template["transition"]);
        assert_eq!(b["transition"], template["transition"]);
        assert_eq!(b["target"], template["id"]);
        let at = a["sample_48k"].as_u64().unwrap();
        let end = b["sample_48k"].as_u64().unwrap();
        assert_eq!(end - at, if i == 0 { 0 } else { 38400 });
        if i > 0 {
            // A fixed hold starts when the incoming transition finishes.
            assert_eq!(at - applied[i - 1]["sample_48k"].as_u64().unwrap(), 96000);
        }
        takes.push(
            json!({"at":at,"end":end,"target":b["target"],"effect":a["transition"]["effect"]}),
        );
    }
    println!(
        "{name} tour evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"takes":takes,"requires_confirmation":true,"sealed":true,"no_destinations":true})
    );
}

#[test]
#[ignore = "packaged workers and disposable profile; no camera or platform"]
fn operator_can_hold_advance_and_abort_without_leaking_a_late_load() {
    let (dir, mut editor, mut p) = prepare("playlist-controls");
    let storage = dir.join("operator-draft");
    fs::create_dir(&storage).unwrap();
    p.bind_room(1, &storage);
    p.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|v| v.animation_time = 0.);
    let click = |panel: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, panel, editor, label, &["studio-check"])
    };
    click(&mut p, &mut editor, "场景轮播");
    click(&mut p, &mut editor, "按场景顺序填入");
    click(&mut p, &mut editor, "持续循环");
    begin(&mut p, &editor);
    let initial = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 900
    });
    let session = initial["session_id"].as_str().unwrap();
    assert!(state(&initial).is_null());
    click(&mut p, &mut editor, "核对轮播…");
    assert!(state(&current(&p).state().snapshot).is_null());
    click(&mut p, &mut editor, "确认开始轮播");
    let second = wait(current(&p), |s| {
        s["scene"]["version"] == 1 && phase(s) == "ready"
    });
    assert_eq!(state(&second)["event"]["index"], 2);
    assert_eq!(state(&second)["event"]["rounds"], 0);
    assert!(p.unsaved_playlist());
    click(&mut p, &mut editor, "保存编辑区轮播到本房间");
    assert!(!p.unsaved_playlist());
    let saved = crate::production::playlist::preset::Preset::read_room(&storage)
        .unwrap()
        .unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved.rounds(), 0);
    saved.check(&editor.saved_scenes()).unwrap();
    assert_eq!(
        state(&current(&p).state().snapshot)["event"]["run"],
        state(&second)["event"]["run"]
    );
    let stale = command(&second, "next");
    let manual =
        json!({"command":"take_scene","expected":1,"scene":editor.ready().unwrap(),"captures":{}});
    assert!(current(&p).fixture_command(manual).is_err());
    click(&mut p, &mut editor, "暂停轮播");
    let held = wait(current(&p), |s| state(s)["paused"] == true);
    let after = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > held["recording"]["duration_ms"].as_u64().unwrap() + 880
    });
    assert_eq!(state(&held)["remaining_ms"], state(&after)["remaining_ms"]);
    assert!(current(&p).fixture_command(stale.clone()).is_err());
    let planned = state(&after)["hold_window"]["planned_seconds"]
        .as_u64()
        .unwrap();
    let remaining = state(&after)["remaining_ms"].as_u64().unwrap();
    click(&mut p, &mut editor, "+30 秒");
    let extended = wait(current(&p), |s| phase(s) == "retimed");
    assert_eq!(state(&extended)["paused"], true);
    assert_eq!(state(&extended)["remaining_ms"], remaining + 30000);
    assert_eq!(state(&extended)["event"]["retimed_from"], planned);
    assert_eq!(state(&extended)["event"]["wait"]["seconds"], planned + 30);
    assert!(!p.unsaved_playlist());
    click(&mut p, &mut editor, &format!("恢复计划 {planned} 秒"));
    let restored = wait(current(&p), |s| {
        state(s)["event"]["retimed_from"] == planned + 30
    });
    assert_eq!(state(&restored)["remaining_ms"], remaining);
    assert_eq!(state(&restored)["paused"], true);
    click(&mut p, &mut editor, "继续轮播");
    wait(current(&p), |s| phase(s) == "resumed");
    click(&mut p, &mut editor, "提前切入下一项");
    let repeat = wait(current(&p), |s| {
        s["scene"]["version"] == 2 && phase(s) == "ready"
    });
    assert_eq!(repeat["scene"]["id"], 2);
    assert_eq!(state(&repeat)["event"]["round"], 2);
    assert!(current(&p).fixture_command(stale).is_err());
    current(&p)
        .fixture_command(cover_command(&repeat).unwrap())
        .unwrap();
    let covered = wait(current(&p), |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false && phase(s) == "covered"
    });
    current(&p)
        .fixture_command(
            json!({"command":"set_standby","expected":covered["standby"]["revision"],
        "active":false,"scene_version":2}),
        )
        .unwrap();
    wait(current(&p), |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    click(&mut p, &mut editor, "核对轮播…");
    click(&mut p, &mut editor, "确认开始轮播");
    let restarted = wait(current(&p), |s| {
        s["scene"]["version"] == 3 && phase(s) == "ready"
    });
    assert_ne!(
        state(&restarted)["event"]["run"],
        state(&repeat)["event"]["run"]
    );
    assert!(
        current(&p)
            .fixture_command(command(&repeat, "stop"))
            .is_err()
    );
    click(&mut p, &mut editor, "停止轮播");
    let stopped = wait(current(&p), |s| phase(s) == "cancelled");
    let mut invalid = Scene::new(23, "private-playlist-missing".into());
    invalid
        .add(Input::Image {
            digest: "a".repeat(64),
            stretch: true,
        })
        .unwrap();
    let mut bad = cut(&invalid, 1);
    bad["hold"] = json!({"kind":"media_end","layer":1});
    assert!(
        current(&p)
            .fixture_command(start(&stopped, vec![bad], 1))
            .is_err()
    );
    let valid = Scene::new(22, "private-playlist-safe".into());
    let request = start(&stopped, vec![cut(&valid, 2), cut(&invalid, 2)], 1);
    current(&p).fixture_command(request.clone()).unwrap();
    assert!(current(&p).fixture_command(request).is_err());
    let failed = wait(current(&p), |s| phase(s) == "failed");
    assert_eq!(failed["scene"]["id"], 22);
    assert_eq!(failed["scene"]["version"], 4);
    assert_eq!(failed["scene"]["take_failed"], true);
    assert_eq!(failed["session_id"], session);
    assert_eq!(failed["recording"]["run"], initial["recording"]["run"]);
    let stable = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > failed["recording"]["duration_ms"].as_u64().unwrap() + 2200
    });
    assert_eq!(stable["scene"]["id"], 22);
    assert_eq!(state(&stable)["active"], false);
    stop(&mut p);
    let history = events(session);
    assert_eq!(
        history.iter().filter(|e| e["phase"] == "retimed").count(),
        2
    );
    for phase in [
        "paused",
        "resumed",
        "early",
        "covered",
        "cancelled",
        "failed",
    ] {
        assert_eq!(
            history.iter().filter(|e| e["phase"] == phase).count(),
            1,
            "{phase}"
        );
    }
    let proof = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "events":history,"held_ms":state(&held)["remaining_ms"],"same_recording":true,"saved_while_running":true,"stale_rejected":true,
        "failed_target_not_published":true,"kept_scene":22,"total_frames_min":stable["recording"]["duration_ms"].as_u64().unwrap()/40});
    fs::write(dir.join("verified.json"), proof.to_string()).unwrap();
    println!("Playlist controls {proof}");
}

fn slide(id: u32, rgb: [u8; 3]) -> Scene {
    let mut s = Scene::new(id, format!("private-playlist-{id}"));
    s.background = rgb;
    s
}

fn items(dir: &Path, library: &Path) -> Vec<Value> {
    let file = dir.join("private-tone.wav");
    let result =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=733:sample_rate=48000:duration=2.43",
                "-c:a",
                "pcm_s16le",
                "-n",
            ])
            .arg(&file)
            .output()
            .unwrap();
    assert!(result.status.success());
    let clip = Clip::new(ImageStore::new(library).import_clip(&file).unwrap());
    let tone = |id, rgb| {
        let mut s = slide(id, rgb);
        s.add(Input::Media { clip: clip.clone() }).unwrap();
        let mut item = cut(&s, 1);
        item["hold"] = json!({"kind":"media_end","layer":1});
        item
    };
    let mut yellow = tone(13, [210, 215, 15]);
    yellow["transition"] = json!({"effect":"dissolve","duration_ms":400});
    vec![
        cut(&slide(11, [15, 35, 215]), 1),
        tone(12, [15, 215, 30]),
        yellow,
        cut(&slide(14, [210, 30, 215]), 1),
    ]
}

#[test]
#[ignore = "packaged workers, FFmpeg and isolated loopback receivers"]
fn two_passes_run_in_background_with_exact_media_boundaries() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, None);
    }
}

/// Create two independent imported rooms with the same media, then restore
/// their complete profile into the isolated output worker's empty directory.
#[cfg(any(windows, target_os = "macos"))]
pub(super) fn restored_rotation() {
    use crate::production::playlist::preset::Preset;
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    let root = background::root();
    let target = root.parent().unwrap();
    assert!(
        !target.exists(),
        "supply an empty, disposable output profile"
    );
    let author = tempfile::tempdir().unwrap();
    let received = tempfile::tempdir().unwrap();
    let from = author.path().join("SceneStudio");
    let to = received.path().join("User");
    fs::create_dir_all(&from).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = slide(1, [215, 30, 15]);
    let mut steps = vec![];
    for (idx, item) in items(author.path(), &from).into_iter().enumerate() {
        let mut scene: Scene = serde_json::from_value(item["scene"].clone()).unwrap();
        if idx == 0 {
            scene.id = 2;
            deck.scenes[1] = scene;
        } else {
            deck.append(scene).unwrap();
        }
        steps.push(json!({"id":idx+2,"hold":item["hold"],"transition":item["transition"]}));
    }
    deck.selected = 1;
    deck.validate().unwrap();
    let order = Preset::playback(&deck.scenes, &steps);
    let mut rooms = Vec::new();
    for rate in [Rate::Fps25, Rate::Fps30] {
        let packet = home.join(format!("studio-{}.orange-room", rate.fps()));
        let id = crate::scene_studio::transfer::tests::move_playlist(
            &from,
            &to.join("SceneStudio"),
            &deck,
            order.clone(),
            rate,
            &packet,
        );
        rooms.push((rate, id));
    }
    drop(author);
    let backup = home.join("backup");
    crate::profile::run("--backup-profile", &to, &backup).unwrap();
    crate::profile::run("--verify-backup", &to, &backup).unwrap();
    let report = home.join("backup.json");
    crate::profile::inspect(&backup, &report).unwrap();
    let info: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(info["contents"]["playlists"], 2);
    assert_eq!(info["contents"]["playlist_entries"], 8);
    assert_eq!(info["contents"]["stale_playlists"], 0);
    assert_eq!(info["contents"]["media_files"], 1);
    drop(received);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    crate::profile::run("--restore-profile", target, &backup).unwrap();
    for (rate, id) in rooms {
        let folder = root.join("rooms").join(id.to_string());
        let restored: Deck =
            serde_json::from_slice(&fs::read(folder.join("draft.json")).unwrap()).unwrap();
        assert_eq!(restored, deck);
        assert_eq!(Preset::read_room(&folder).unwrap().as_ref(), Some(&order));
        exercise(rate, Some((id, restored)));
    }
    println!(
        "Restored playlists {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"source_removed":true,"info":info["contents"],"rooms":[2,3]})
    );
}

fn exercise(rate: Rate, imported: Option<(i64, Deck)>) {
    let fps = rate.fps();
    let (dir, _, mut p) = prepare(&format!("playlist-{fps}"));
    let (room, first, mut editor) = if let Some((id, deck)) = imported {
        p.bind_room(id, &background::root().join("rooms").join(id.to_string()));
        assert_eq!(p.profile.rate, rate);
        assert!(!p.busy() && !p.unsaved_playlist());
        p.open = true;
        (
            id,
            2,
            Editor::with_assets(deck, Ok(ImageStore::new(&background::root()))).independent(),
        )
    } else {
        let mut deck = Deck::default();
        deck.scenes[0] = slide(1, [215, 30, 15]);
        p.profile.rate = rate;
        (
            1,
            11,
            Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent(),
        )
    };
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let addresses = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    let mut wide = listen(&dir, &addresses[0], "wide");
    let mut tall = listen(&dir, &addresses[1], "tall");
    p.destinations = vec![
        destination(&addresses[0], Canvas::Landscape),
        destination(&addresses[1], Canvas::Portrait),
    ];
    let playlist = (room == 1).then(|| items(&dir, &background::root()));
    begin(&mut p, &editor);
    let before = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1350
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    assert!(state(&before).is_null());
    let run = if let Some(playlist) = playlist {
        let request = start(&before, playlist, 2);
        let receipt = current(&p).fixture_command(request).unwrap();
        receipt["playlist_run"].as_u64().unwrap()
    } else {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        for label in ["场景轮播", "核对轮播…", "确认开始轮播"] {
            assert!(state(&current(&p).state().snapshot).is_null());
            preload::click_in(&ctx, &mut p, &mut editor, label, &["studio-check"]);
        }
        1
    };
    let active = wait(current(&p), |s| {
        s["scene"]["id"] == first && phase(s) == "ready"
    });
    assert_eq!(state(&active)["event"]["run"], run);
    let _cleanup = background::RoomCleanup(room);
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(7300));
    let mut p = background::reopen_room(&mut editor, room);
    let resumed = current(&p).state().snapshot;
    assert_eq!(resumed["session_id"], session);
    assert!(resumed["scene"]["version"].as_u64().unwrap() >= 4);
    assert_eq!(state(&resumed)["event"]["run"], run);
    let done = wait(current(&p), |s| phase(s) == "complete");
    assert_eq!(done["scene"]["version"], 8);
    assert_eq!(done["scene"]["id"], first + 3);
    assert_eq!(state(&done)["active"], false);
    let live = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > done["recording"]["duration_ms"].as_u64().unwrap() + 1300
    });
    assert_eq!(live["recording"]["run"], before["recording"]["run"]);
    assert_eq!(live["scene"]["version"], 8);
    for i in 0..2 {
        assert_eq!(
            live["destinations"][i]["connection"],
            before["destinations"][i]["connection"]
        );
        assert_eq!(live["destinations"][i]["quality"]["skipped_frames"], 0);
    }
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let audit = room_events(room, session);
    let applied = audit
        .iter()
        .filter(|v| v["phase"] == "applied")
        .collect::<Vec<_>>();
    let trigger = audit
        .iter()
        .filter(|v| v["phase"] == "triggered")
        .collect::<Vec<_>>();
    assert_eq!(applied.len(), 8);
    assert_eq!(trigger.len(), 8);
    let step = rate.samples() as u64;
    let clip = 116640_u64.div_ceil(step) * step;
    for (i, e) in trigger.iter().enumerate() {
        assert_eq!(e["target"], first + i % 4);
        assert_eq!(e["round"], i / 4 + 1);
        let start = e["sample_48k"].as_u64().unwrap();
        let extra = if i % 4 == 2 { 19200 } else { 0 };
        assert_eq!(applied[i]["sample_48k"], start + extra);
        if i > 0 {
            let prior = trigger[i - 1]["sample_48k"].as_u64().unwrap();
            let length = if matches!(i % 4, 2 | 3) { clip } else { 48000 };
            assert_eq!(start - prior, length, "step {i} at {fps} fps");
        }
    }
    let proof = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"fps":fps,"rounds":2,
        "room":room,"restored":room!=1,"events":audit,"before_detach":active["scene"]["version"],"after_rejoin":resumed["scene"]["version"],
        "same_recording":true,"same_connections":true,"skipped_frames":[0,0],"clip_samples":116640});
    fs::write(dir.join("verified.json"), proof.to_string()).unwrap();
    println!("Playlist dual {fps} fps, {} events, 8 takes", audit.len());
}

#[test]
#[ignore = "packaged workers and a reserved local destination; no external connection"]
fn a_full_list_invalidates_route_review_and_obeys_the_session_timer() {
    let (dir, editor, mut p) = prepare("playlist-full");
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    gate.set_nonblocking(true).unwrap();
    p.destinations.push(destination(
        &gate.local_addr().unwrap().to_string(),
        Canvas::Landscape,
    ));
    p.defer_publish = true;
    let duck = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut cfg = p.config(&editor, &nonce().unwrap()).unwrap();
    cfg["scene_host"] = json!({"asset":duck,"name":"主持"});
    p.active = Some(worker::Run::start(p.exe.clone(), cfg, Default::default()).unwrap());
    let initial = wait(current(&p), |s| {
        s["publication"]["permit"].is_object()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 750
    });
    let session = initial["session_id"].as_str().unwrap();
    let mut speaker = slide(4, [50, 40, 20]);
    speaker
        .add(Input::Avatar {
            digest: duck.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut large = slide(3, [20, 30, 50]);
    for _ in 0..12 {
        large.add(Input::Solid { rgb: [20, 30, 50] }).unwrap();
        let layer = large.layers.last_mut().unwrap();
        layer.landscape.visible = false;
        layer.portrait.visible = false;
    }
    let mut items = vec![cut(&large, 3); 32];
    items[1] = cut(&speaker, 30);
    let request = start(&initial, items, 0);
    let size = serde_json::to_vec(&request).unwrap().len();
    assert!(size > 65536);
    let run = current(&p);
    let receipt = run.fixture_command(request).unwrap();
    assert_eq!(receipt["playlist_run"], 1);
    let before = wait(run, |s| s["scene"]["version"] == 1 && phase(s) == "ready");
    assert_eq!(before["scene"]["host_present"], false);
    assert!(before["publication"]["permit"].is_object());
    let stale = json!({"command":"publish_selection","expected":before["publication"]["revision"],
        "targets":["target-1"],"permit":before["publication"]["permit"]});
    run.fixture_command(command(&before, "pause")).unwrap();
    assert!(run.fixture_command(stale).is_err());
    let paused = wait(run, |s| state(s)["paused"] == true);
    thread::sleep(Duration::from_millis(620));
    run.fixture_command(command(&paused, "resume")).unwrap();
    let host = wait(run, |s| {
        s["scene"]["id"] == 4 && s["scene"]["renderer_pid"].is_number()
    });
    assert_eq!(host["scene"]["version"], 2);
    run.fixture_command(json!({"command":"set_end_timer","edit":{"expected":0,"change":{"operation":"arm","seconds":3}}})).unwrap();
    let timeout = Instant::now() + Duration::from_secs(24);
    loop {
        let final_state = run.state();
        if let Some(result) = final_state.result {
            result.unwrap();
            assert!(final_state.timer_ended);
            break;
        }
        assert!(Instant::now() < timeout);
        thread::sleep(Duration::from_millis(40));
    }
    drop(p.active.take());
    assert_eq!(
        orange_sessions::background::clean_reason(&background::root(), 1, session)
            .unwrap()
            .as_deref(),
        Some("timer_stop")
    );
    assert_eq!(
        gate.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let audit = events(session);
    assert_eq!(audit.last().unwrap()["phase"], "ended");
    assert_eq!(audit.iter().filter(|e| e["phase"] == "applied").count(), 2);
    let proof = json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION"),"entries":32,
        "bytes":size,"events":audit,"end_reason":"timer_stop","stale_permit_rejected":true,"deferred_connections":0,
        "presenter_hidden_while_loading":true,"presenter_live":true});
    fs::write(dir.join("verified.json"), proof.to_string()).unwrap();
    println!("Full playlist {proof}");
}
