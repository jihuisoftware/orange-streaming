//! Exercise the real Windows room playlist panel and the packaged worker.
//! All assets, room state, receivers and captures are local to this test.
use super::*;
use crate::{
    production::{
        chat::cards::card_pixels,
        playlist::preset::Preset,
        tests::{finish, listen, movies, path},
    },
    relay::{
        Action, Canvas, Mix, Platform, Recording, Scene, StartSource, Target,
        live_tests::{Session, click, port},
    },
};
use orange_program::scene::{Deck, card::deck::Deck as Cards};
use std::{path::Path, process::Command, thread, time::Instant};

struct Operator<'a> {
    desk: Desk,
    editor: Editor,
    store: &'a RoomStore,
    ctx: egui::Context,
    cards: Cards,
}
impl<'a> Operator<'a> {
    fn open(store: &'a RoomStore, m: &Manager) -> Self {
        let mut desk = Desk::new(m);
        desk.list = Panel::windows_room(store);
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        Self {
            desk,
            editor: Editor::new(store.scenes().unwrap()),
            ctx,
            store,
            cards: store.card_deck().unwrap().1.unwrap_or_default(),
        }
    }
    fn press(&mut self, session: Option<&Session>, label: &str) {
        click::<()>(label, |events| {
            let state = session.map(|s| s.snapshot());
            let out = self.ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1350., 2600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        self.desk.show(
                            ui,
                            &self.editor,
                            self.store,
                            &self.cards.cards,
                            state.as_ref(),
                            true,
                        );
                    });
                },
            );
            assert!(self.desk.error.is_none(), "{:?}", self.desk.error);
            (out, None)
        });
    }
    fn wait(&mut self, session: &Session, condition: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            self.desk.poll(Some(&session.1));
            assert!(self.desk.error.is_none(), "{:?}", self.desk.error);
            let s = session.snapshot();
            if self.desk.waiting.is_none() && condition(&s) {
                return s;
            }
            assert!(
                Instant::now() < until && s.source != "failed",
                "{} {:?}",
                s.scene["playlist"],
                s.source_error
            );
            thread::sleep(Duration::from_millis(35));
        }
    }
}
fn phase(s: &Snapshot) -> &Value {
    &s.scene["playlist"]["event"]["phase"]
}
fn time(s: &Snapshot) -> u64 {
    s.mix["input_mute"]["through_48k"].as_u64().unwrap()
}
fn inspect(file: &Path, portrait: bool, origin: u64, marks: [u64; 3], voice: bool) -> Value {
    let [a, b, stop] = marks;
    let (frames, pixels) = card_pixels(file, portrait, origin);
    assert!(
        (frames as i64 - ((stop - origin) / 1920) as i64).abs() <= 4,
        "frames {frames}, stop {stop}"
    );
    let samples = [(a, false), (b, true)].map(|(applied, upper)| {
        let found = pixels(applied + 86400, upper);
        assert!(found[0] > 10 && found[1] > 4, "{found:?} at {applied}");
        assert_eq!(pixels(applied + 86400, !upper), [0, 0]);
        for quiet in [applied + 19200, applied + 249600] {
            assert_eq!(pixels(quiet, true), [0, 0]);
            assert_eq!(pixels(quiet, false), [0, 0]);
        }
        found
    });
    let decode = |args: &[&str]| {
        let out = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(out.status.success());
        out.stdout
    };
    let raw = decode(&[
        "-an",
        "-vf",
        "scale=16:16:flags=area",
        "-pix_fmt",
        "rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
    ]);
    assert_eq!(raw.len(), frames * 768);
    let mut samples_per_scene = vec![];
    for (first, last, red) in [(a + 9600, b - 48000, true), (b + 9600, stop - 9600, false)] {
        let mut checked = 0;
        for at in (first..last).step_by(1920) {
            let index = ((at - origin) / 1920) as usize * 768;
            let r = raw[index];
            let blue = raw[index + 2];
            assert!(
                if red {
                    r > blue.saturating_add(28)
                } else {
                    blue > r.saturating_add(28)
                },
                "background {r} {blue} at {at}"
            );
            checked += 1;
        }
        assert!(checked >= 100);
        samples_per_scene.push(checked);
    }
    let audio = decode(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let pcm = audio.as_chunks::<2>().0;
    let peak = |start: u64, end: u64| {
        pcm[(start - origin) as usize..(end - origin) as usize]
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .max()
            .unwrap()
    };
    let silent = peak(a + 9600, a + 33600);
    let peaks = [a, b].map(|start| peak(start + 48000, start + 192000));
    assert!(
        silent <= 8 && peaks.iter().all(|p| if voice { *p > 500 } else { *p <= 8 }),
        "{silent} {peaks:?}"
    );
    json!({"frames":frames,"origin_48k":origin,"portrait":portrait,"card_pixels":samples,"background_frames":samples_per_scene,"clear":4,"pcm_samples":pcm.len(),"pre_cue_peak":silent,"cue_peaks":peaks})
}

fn exercise(voice: bool) {
    let live = !voice;
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let dir = home.join(if voice {
        "playlist-voice"
    } else {
        "playlist-room"
    });
    std::fs::create_dir(&dir).unwrap();
    let mut db = RoomStore::open().unwrap();
    let created = db.create("Local room").unwrap();
    let mut room = db.select(created.id).unwrap();
    let mut deck = Deck::default();
    for (i, s) in deck.scenes.iter_mut().enumerate() {
        s.name = format!("private-playlist-{i}");
        s.layers.clear();
        s.tone = false;
        s.background = if i == 0 { [68, 8, 8] } else { [8, 8, 68] };
    }
    let mut scene_bytes = 0;
    if live {
        // The expanded 32-item programme must cross the one-scene 64 KiB
        // envelope. Keep the filler layers invisible on both canvases.
        let large = &mut deck.scenes[0];
        for _ in 0..12 {
            large
                .add(orange_program::scene::Input::Solid { rgb: [22, 22, 22] })
                .unwrap();
            let layer = large.layers.last_mut().unwrap();
            layer.landscape.visible = false;
            layer.portrait.visible = false;
        }
        scene_bytes = serde_json::to_vec(large).unwrap().len() * 32;
        assert!(scene_bytes > 65536);
    }
    db.save_scenes(&mut room, &deck).unwrap();
    let manager = Manager {
        executable: path("ORANGE_TEST_MEDIA_WORKER"),
        input: "127.0.0.1:0".parse().unwrap(),
        address: port(),
        token: crate::secrets::token().unwrap(),
        ingest_key: "local".into(),
    };
    let id = crate::secrets::token().unwrap();
    let mut intro = Scene::new(3, "Intro".to_owned());
    intro.background = [6, 9, 12];
    intro.tone = false;
    let source = StartSource::Scene(intro, None);
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: room.id,
        revision: room.revision,
        title: "Playlist".into(),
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
        sinks.push(listen(&dir, &address, name));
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
    let mut run = Session(&manager, id.clone());
    let initial = run.wait(|s| {
        s.card["room_lease"] == true
            && s.destinations.len() == if live { 2 } else { 0 }
            && s.destinations.iter().all(|d| d.current(0).is_some())
            && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1050
    });

    assert_eq!(initial.scene["playlist_version"], 1);
    let root = orange_sessions::user_data().unwrap();
    let opts = Some(&run);
    let mut op = Operator::open(&db, &manager);
    let mut pause_samples = 0;
    if live {
        // Use the offline panel and reopen the saved list before authorizing it.
        for label in ["场景轮播", "按场景顺序填入", "保存本房间轮播"] {
            op.press(None, label);
        }
        assert_eq!(db.playlist().unwrap().1.unwrap().len(), 2);
        op = Operator::open(&db, &manager);
        op.press(opts, "场景轮播");
        op.press(opts, "核对轮播…");
        assert!(run.snapshot().scene["playlist"].is_null());
        op.press(opts, "确认开始轮播");
        let ready = op.wait(&run, |s| phase(s) == "ready" && s.scene["version"] == 1);
        let e = &ready.scene["playlist"]["event"];
        assert_eq!(e["index"], 2);
        let stale = json!({"command":"edit_playlist","session_id":id,"run":e["run"],"revision":e["revision"],"operation":"resume"});
        let mut wrong = stale.clone();
        wrong["session_id"] = "other".into();
        wrong["operation"] = "stop".into();
        assert!(request(manager.address, &manager.token, wrong).is_err());
        op.press(opts, "暂停轮播");
        let paused = op.wait(&run, |s| s.scene["playlist"]["paused"] == true);
        assert!(request(manager.address, &manager.token, stale).is_err());
        drop(op);
        let later = run.wait(|s| time(s) > time(&paused) + 62400);
        assert_eq!(
            paused.scene["playlist"]["remaining_ms"],
            later.scene["playlist"]["remaining_ms"]
        );
        pause_samples = time(&later) - time(&paused);
        op = Operator::open(&db, &manager);
        op.press(opts, "继续轮播");
        op.wait(&run, |s| s.scene["playlist"]["paused"] == false);
        op.press(opts, "提前切入下一项");
        op.wait(&run, |s| phase(s) == "complete" && s.scene["version"] == 2);
        op.press(opts, "场景轮播");
        op.press(opts, "核对轮播…");
        op.press(opts, "本次轮播末项播完后自动下播");
        op.press(opts, "确认轮播并自动下播");
        op.wait(&run, |s| phase(s) == "ready" && s.scene["version"] == 3);
        // Stop deliberately ignores the item revision but cannot cancel a later run.
        let old_stop = json!({"command":"edit_playlist","session_id":id,"run":e["run"],"revision":e["revision"],"operation":"stop"});
        assert!(request(manager.address, &manager.token, old_stop).is_err());
        op.press(opts, "取消自动下播");
        op.wait(&run, |s| {
            s.scene["playlist"]["event"]["finish_after"].is_null()
        });
        op.press(opts, "停止轮播");
        op.wait(&run, |s| phase(s) == "cancelled");
        run.send(Action::TakeScene(
            3,
            deck.scenes[1].clone(),
            Default::default(),
        ))
        .unwrap();
        op.wait(&run, |s| {
            s.scene["version"] == 4 && s.scene["pending"] == false
        });
        let step = json!({"id":1,"hold":{"kind":"seconds","seconds":8},"transition":{"effect":"cut","duration_ms":0},
            "media_fade":{"fade_ms":400,"targets":{"monitor":50}}});
        let full = Preset::playback(&deck.scenes, &vec![step; 32]);
        db.save_playlist(room.id, db.playlist().unwrap().0, Some(&full))
            .unwrap();
        op = Operator::open(&db, &manager);
        for label in ["场景轮播", "核对轮播…", "确认开始轮播"] {
            op.press(opts, label);
        }
        let faded = op.wait(&run, |s| {
            phase(s) == "ready"
                && s.scene["version"] == 5
                && s.media_fade["lanes"][2]["current"] == 500000
        });
        assert_eq!(faded.scene["playlist"]["event"]["total"], 32);
        for i in 0..2 {
            assert_eq!(faded.media_fade["lanes"][i]["current"], 1000000);
        }
        op.press(opts, "停止轮播");
        op.wait(&run, |s| phase(s) == "cancelled");
    }
    let mut cards = Cards::from_json(include_bytes!(
        "../../../../../assets/templates/PetStreet.orange-cards"
    ))
    .unwrap();
    cards.cards.truncate(2);
    for (c, text) in cards
        .cards
        .iter_mut()
        .zip(["欢迎来到宠物街。", "下一站去看小猫。"])
    {
        c.text = text.into();
        c.seconds = 3;
    }
    db.save_card_deck(room.id, 0, Some(&cards)).unwrap();
    let list = Preset::linked_example(&deck.scenes, &cards);
    db.save_playlist(room.id, db.playlist().unwrap().0, Some(&list))
        .unwrap();
    let previous = run.snapshot().scene["version"].as_u64().unwrap();
    op = Operator::open(&db, &manager);
    for label in ["场景轮播", "核对轮播…", "本次轮播末项播完后自动下播"] {
        op.press(opts, label);
    }
    if voice {
        op.press(opts, "朗读全部可用卡片正文");
    }
    op.press(opts, "确认轮播并自动下播");
    assert_ne!(run.snapshot().scene["playlist"]["active"], true);
    op.press(opts, "已核对全部随场卡片");
    if voice {
        op.press(opts, "确认轮播并自动下播");
        assert_ne!(run.snapshot().scene["playlist"]["active"], true);
        op.press(opts, "确认本次轮播可公开朗读所选正文");
    }
    op.press(opts, "确认轮播并自动下播");
    let playing = op.wait(&run, |s| {
        s.scene["version"] == previous + 1 && phase(s) == "ready"
    });
    let last = playing.scene["playlist"]["event"]["run"].clone();
    drop(op);
    let raw = request(
        manager.address,
        &manager.token,
        json!({"command":"snapshot"}),
    )
    .unwrap()
    .unwrap();
    // Stop polling entirely. The worker must prepare the successor, show both
    // linked cards and seal the last segment on its own.
    let until = Instant::now() + Duration::from_secs(28);
    loop {
        if let Some(reason) = orange_sessions::end_reason(&root, &id).unwrap() {
            assert_eq!(reason, "playlist_stop");
            break;
        }
        assert!(Instant::now() < until, "unsealed playlist");
        thread::sleep(Duration::from_millis(100));
    }
    run.1.clear();
    for sink in &mut sinks {
        finish(sink);
    }
    let record = orange_sessions::record(&root, room.id, &id).unwrap();
    assert!(record.lost == 0 && record.recordings.len() == 1 && record.recordings[0].complete);
    assert_eq!(record.outputs.len(), if live { 2 } else { 0 });
    assert!(
        record
            .outputs
            .iter()
            .all(|d| d.connections.total == 1 && d.retries == 0)
    );
    let events = record
        .events
        .iter()
        .rev() // The room history is newest first.
        .filter(|e| e.2 == "playlist")
        .map(|e| serde_json::from_str::<Value>(&e.3).unwrap())
        .collect::<Vec<_>>();
    let trace = events
        .iter()
        .filter(|e| e["run"] == last)
        .collect::<Vec<_>>();
    let phases = trace
        .iter()
        .map(|e| e["phase"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        phases,
        [
            "loading",
            "ready",
            "triggered",
            "applied",
            "loading",
            "ready",
            "triggered",
            "applied",
            "final_hold",
            "stopping"
        ]
    );
    let at = |i: usize| trace[i]["sample_48k"].as_u64().unwrap();
    let marks = [at(3), at(7), at(9)];
    assert_eq!(at(6) - at(3), 6 * 48000);
    assert_eq!(at(9) - at(7), 6 * 48000);
    let mut export = vec![];
    orange_sessions::export(&root, room.id, &id, &mut export).unwrap();
    let exported = String::from_utf8(export).unwrap();
    for private in [
        "private-playlist",
        "欢迎来到宠物街",
        "下一站去看小猫",
        "studio-check",
        "127.0.0.1",
    ] {
        assert!(!exported.contains(private));
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let mut outputs = vec![inspect(&files[0], false, 0, marks, voice)];
    for (index, name) in ["one.flv", "two.flv"]
        .iter()
        .enumerate()
        .take(initial.destinations.len())
    {
        let target = format!("output-{}", index + 1);
        let dest = raw["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == target)
            .unwrap();
        outputs.push(inspect(
            &dir.join(name),
            index == 1,
            dest["source_origin_ms"].as_u64().unwrap() * 48,
            marks,
            voice,
        ));
    }
    eprintln!(
        "Room playlist evidence {}",
        json!({"voice":voice,"expanded_scene_bytes":scene_bytes,"monitor_fade":live,"marks_48k":marks,"second_trigger_48k":at(6),"phases":phases,"pause_48k":pause_samples,"outputs":outputs,"end":"playlist_stop","redacted":true,"events":events.len(),"stale_commands_refused":live,"manual_take_after_stop":live})
    );
}

#[test]
#[ignore = "packaged worker, isolated Windows profile and two local FFmpeg receivers"]
fn windows_room_playlist_handoff_and_autonomous_finish() {
    exercise(false);
}
#[test]
#[ignore = "packaged worker, isolated Windows profile, FFmpeg and local Mandarin speech"]
fn windows_room_playlist_reads_only_the_approved_cards() {
    exercise(true);
}
