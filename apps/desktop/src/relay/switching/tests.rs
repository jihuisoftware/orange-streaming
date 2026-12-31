//! Operator controls against a packaged room worker. Synthetic sources
//! exercise real transitions, recording and independent RTMP receivers.
use super::*;
mod clock;
mod stills;
use crate::{
    production::{
        playlist,
        tests::{finish, movies, path},
    },
    relay::{
        Action,
        live_tests::{Session, click, local_scene, manager},
        scenes::Editor,
    },
};
use orange_program::scene::{
    Deck, ImageStore, Input, Scene,
    media::{Clip, Transport},
    transition::{Effect, Transition},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    thread,
};

fn load_preview(ctx: &egui::Context, editor: &mut Editor, expected: u32) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while editor.ready().is_none() {
        assert!(
            Instant::now() < deadline,
            "timed out loading shot {expected}"
        );
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                editor.edit(ui, |deck| {
                    assert_eq!(deck.selected, expected);
                    Ok(())
                })
            });
        });
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(editor.ready().unwrap().id, expected);
}

#[test]
fn room_switch_cancels_a_load_before_and_after_its_late_reply() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let m = Manager {
        address: listener.local_addr().unwrap(),
        input: "127.0.0.1:0".parse().unwrap(),
        token: crate::secrets::token().unwrap(),
        ingest_key: String::new(),
        executable: PathBuf::new(),
    };
    let mut desk = Desk::new(&m);
    let id = "demo";
    let slot = "abcd";
    desk.session = Some(id.into());
    let receive = |kind: &str| -> TcpStream {
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            if let Ok((stream, _)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut data = String::new();
                BufReader::new(&stream).read_line(&mut data).unwrap();
                let cmd: Value = serde_json::from_str(&data).unwrap();
                assert_eq!(cmd["session_id"], id);
                assert_eq!(cmd["slot"], slot);
                assert_eq!(cmd["command"], kind);
                return stream;
            }
            assert!(Instant::now() < until, "missing {kind}");
            thread::sleep(Duration::from_millis(3));
        }
    };
    desk.submit(json!({"command":"preload_scene","slot":slot}));
    let mut slow = receive("preload_scene");
    desk.submit(json!({"command":"release_preload","slot":slot}));
    let mut cancel = receive("release_preload");
    writeln!(cancel, "{}", json!({"released":true})).unwrap();
    writeln!(slow, "{}", json!({"preloaded":slot})).unwrap();
    let mut retry = receive("release_preload");
    writeln!(retry, "{}", json!({"released":true})).unwrap();
    for job in [desk.loading.take().unwrap(), desk.releasing.take().unwrap()] {
        job.reply
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
    }
    assert!(!accepted(
        "preload_scene",
        &json!({"preloaded":"other"}),
        Some(slot)
    ));
    assert!(!accepted(
        "arm_scene",
        &json!({"released":true}),
        Some(slot)
    ));
}

struct Operator {
    ctx: egui::Context,
    desk: Desk,
    editor: Editor,
    list: playlist::Panel,
}
impl Operator {
    fn open(m: &Manager, target: &Scene) -> Self {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut op = Self {
            ctx,
            desk: Desk::new(m),
            editor: Editor::new(Deck::default()),
            list: Default::default(),
        };
        op.choose(target);
        op
    }
    fn choose(&mut self, target: &Scene) {
        let mut deck = Deck::default();
        for _ in 3..=target.id {
            deck.create(false).unwrap();
        }
        deck.selected = target.id;
        deck.scenes = vec![colour(1, [220, 20, 10]), target.clone()];
        deck.validate().unwrap();
        self.editor = Editor::new(deck);
        load_preview(&self.ctx, &mut self.editor, target.id);
    }
    fn frame(&mut self, run: &Session, events: Vec<egui::Event>) -> egui::FullOutput {
        let s = run.snapshot();
        self.desk.poll(Some(&s));
        let profile = serde_json::from_value(s.programme["profile"].clone()).unwrap();
        self.ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1340., 1680.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let enabled = !self.desk.locks_playlist(&s);
                    let preview = self.desk.rehearsal.show(
                        ui,
                        &self.editor,
                        &profile,
                        &mut self.desk.manual,
                        &mut self.list,
                        enabled,
                    );
                    self.desk
                        .show(ui, &s, Some(&mut self.editor), true, preview);
                });
            },
        )
    }
    fn press(&mut self, run: &Session, label: &str) {
        click::<()>(label, |input| (self.frame(run, input), None));
    }
    fn key(&mut self, run: &Session) {
        for pressed in [true, false] {
            self.frame(
                run,
                vec![egui::Event::Key {
                    physical_key: None,
                    key: egui::Key::F9,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }
    fn wait(&mut self, run: &Session, condition: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let until = Instant::now() + Duration::from_secs(14);
        loop {
            let s = run.snapshot();
            self.desk.poll(Some(&s));
            assert!(self.desk.error.is_none(), "{:?}", self.desk.error);
            if !self.desk.pending() && condition(&s) {
                return s;
            }
            assert!(
                Instant::now() < until,
                "version {} slot {} schedule {}",
                s.scene["version"],
                s.scene["preload"],
                event(&s)
            );
            thread::sleep(Duration::from_millis(35));
        }
    }
    fn load(&mut self, run: &Session) -> Snapshot {
        self.press(run, "预载预览素材");
        let loaded = self.wait(run, |s| s.scene["preload"]["ready"] == true);
        assert!(self.desk.locks_playlist(&loaded));
        loaded
    }
    fn arm(&mut self, run: &Session, when: &str) -> Snapshot {
        self.load(run);
        self.press(run, when);
        self.press(run, "安排切场…");
        assert!(self.desk.automatic.reviewing());
        self.key(run);
        assert!(self.desk.automatic.reviewing() && !self.desk.pending());
        self.press(run, "确认自动切场");
        let armed = self.wait(run, |s| event(s)["phase"] == "armed");
        assert!(armed.scene["preload"].is_null() && self.desk.locks_playlist(&armed));
        self.frame(run, vec![]);
        armed
    }
}
fn colour(id: u32, rgb: [u8; 3]) -> Scene {
    let mut s = Scene::new(id, format!("private-target-{id}"));
    s.tone = false;
    s.background = rgb;
    s
}
fn event(s: &Snapshot) -> &Value {
    &s.scene["automatic"]["event"]
}
fn time(s: &Snapshot) -> u64 {
    s.mix["input_mute"]["through_48k"].as_u64().unwrap()
}
fn folder(case: &str) -> PathBuf {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home);
    let dir = home.join(case);
    std::fs::create_dir(&dir).unwrap();
    dir
}
fn history(run: &mut Session) -> Vec<Value> {
    run.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut run.1);
    let root = orange_sessions::user_data().unwrap();
    let record = orange_sessions::record(&root, 1, &id).unwrap();
    assert!(record.lost == 0 && record.recordings.len() == 1 && record.recordings[0].complete);
    assert!(
        record
            .outputs
            .iter()
            .all(|d| d.connections.total == 1 && d.retries == 0)
    );
    let mut bytes = vec![];
    orange_sessions::export(&root, 1, &id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for private in [
        "private-target",
        "private-countdown",
        "fixture.wav",
        "studio-check",
        "127.0.0.1",
    ] {
        assert!(!text.contains(private));
    }
    text.lines()
        .filter_map(|l| {
            let row: Value = serde_json::from_str(l).unwrap();
            (row["kind"] == "auto_scene").then(|| row["auto_scene"].clone())
        })
        .collect()
}
fn tone(dir: &Path) -> Scene {
    let file = dir.join("fixture.wav");
    let tool = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new(tool)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=733:sample_rate=48000:duration=4.83",
            "-c:a",
            "pcm_s16le",
            "-n",
        ])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let asset = ImageStore::new(&orange_sessions::user_data().unwrap())
        .import_clip(&file)
        .unwrap();
    let mut next = Scene::new(5, "private-target".into());
    next.background = [15, 35, 215];
    next.add(Input::Media {
        clip: Clip::new(asset),
    })
    .unwrap();
    next
}

fn media(run: &Session, s: &Snapshot, transport: Transport) {
    request(
        run.0.address,
        &run.0.token,
        json!({"command":"media_control","session_id":run.1,"version":s.scene["version"],
        "revision":s.scene["media_revision"],"layer":1,"transport":transport}),
    )
    .unwrap()
    .unwrap();
}
fn decode(file: &Path, origin: u64, applied: u64, cut: u64) -> Value {
    let extract = |args: &[&str]| {
        let out = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
            .args(["-nostdin", "-xerror", "-v", "error", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(out.status.success());
        out.stdout
    };
    let rgb = extract(&[
        "-an",
        "-vf",
        "scale=1:1:flags=area",
        "-pix_fmt",
        "rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
    ]);
    let frames = rgb.as_chunks::<3>().0;
    let colour = |at: u64| frames[((at - origin) / 1920) as usize];
    let mut checks = [0; 3];
    for (i, (a, b, channel)) in [
        (origin + 9600, applied - 33600, 0),
        (applied + 3840, cut - 3840, 2),
        (cut + 3840, cut + 32640, 1),
    ]
    .into_iter()
    .enumerate()
    {
        for at in (a..b).step_by(1920) {
            let pixel = colour(at);
            assert!(
                pixel[channel] > 160
                    && pixel[(channel + 1) % 3] < 70
                    && pixel[(channel + 2) % 3] < 70,
                "{at} {pixel:?}"
            );
            checks[i] += 1;
        }
        assert!(checks[i] > 10);
    }
    let blend = colour(applied - 14400);
    assert!(blend[0] > 58 && blend[2] > 58 && blend[1] < 70, "{blend:?}");
    let samples = extract(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let audio = samples.as_chunks::<2>().0;
    let peak = |a: u64, b: u64| {
        audio[(a - origin) as usize..(b - origin) as usize]
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    let levels = [
        peak(origin + 9600, applied - 33600),
        peak(applied + 3840, applied + 14400),
        peak(cut - 24000, cut - 4800),
        peak(cut + 7200, cut + 32640),
    ];
    assert!(
        levels[0] <= 8 && levels[1] > 300 && levels[2] > 300 && levels[3] <= 8,
        "{levels:?}"
    );
    json!({"origin_48k":origin,"frames":frames.len(),"stable_frames":checks,"dissolve_rgb":blend,"audio_samples":audio.len(),"peaks":levels})
}

#[test]
#[ignore = "packaged worker, isolated Windows account directory and two FFmpeg receivers"]
fn windows_room_switch_preload_rehearsal_and_media_end() {
    let dir = folder("switch-media");
    let m = manager();
    let (mut run, mut sinks, initial) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), true);
    assert_eq!(initial.scene["take_version"], 1);
    let blue = tone(&dir);
    let green = colour(2, [12, 216, 27]);
    let mut op = Operator::open(&m, &blue);
    let cached = op.load(&run);
    let ticket = cached.scene["preload"]["id"].as_str().unwrap().to_owned();
    let mut forged = json!({"command":"take_scene","session_id":run.1,"expected":0,"preload":ticket,"scene":green,"captures":green.bindings()});
    assert!(request(m.address, &m.token, forged.clone()).is_err());
    forged["scene"] = json!(blue);
    forged["session_id"] = "other".into();
    assert!(request(m.address, &m.token, forged).is_err());
    op.choose(&green);
    op.key(&run);
    assert!(!op.desk.pending());
    let unchanged = run.snapshot();
    assert_eq!(unchanged.scene["preload"]["id"], ticket);
    assert_eq!(unchanged.scene["version"], 0);
    op.press(&run, "取消预载");
    op.wait(&run, |s| s.scene["preload"].is_null());
    op.choose(&blue);
    op.press(&run, "转场预演…");
    op.press(&run, "下一帧");
    op.press(&run, "应用到手动切场");
    assert_eq!(op.desk.manual.selected().effect, Effect::Dissolve);
    op.key(&run);
    assert!(!op.desk.pending());
    op.desk.rehearsal.close();
    op.load(&run);
    let prepared = run.snapshot();
    let held = run.wait(|s| time(s) > time(&prepared) + 48000);
    assert_eq!(held.scene["version"], 0);
    op.key(&run);
    let switched = op.wait(&run, |s| {
        s.scene["version"] == 1 && s.scene["pending"] == false
    });
    let applied = switched.scene["sample_48k"].as_u64().unwrap();
    assert!(switched.scene["preload"].is_null());
    assert_eq!(switched.scene["id"], 5);
    let playing = run.wait(|s| time(s) > applied + 30000);
    media(&run, &playing, Transport::Pause);
    let paused = run.wait(|s| s.scene["media"][0]["paused"] == true);
    let pos = paused.scene["media"][0]["position"].as_u64().unwrap();
    op.choose(&green);
    op.desk.manual.set(Transition::default());
    let armed = op.arm(&run, "图层 #1 播完");
    assert_eq!(event(&armed)["trigger"]["kind"], "media_end");
    drop(op);
    let frozen = run.wait(|s| time(s) > time(&armed) + 52400);
    assert_eq!(frozen.scene["media"][0]["position"], pos);
    assert_eq!(event(&frozen)["phase"], "armed");
    let status = orange_sessions::running(&orange_sessions::user_data().unwrap()).unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].targets, 2);
    assert!(
        status[0]
            .scene_plan
            .as_ref()
            .is_some_and(|label| label.contains("场景 #2") && !label.contains("private"))
    );
    let mut joined = Operator::open(&m, &colour(4, [50, 10, 70]));
    joined.frame(&run, vec![]);
    joined.key(&run);
    assert!(!joined.desk.pending());
    media(&run, &frozen, Transport::Play);
    let resume = run.wait(|s| {
        s.scene["media"][0]["position"]
            .as_u64()
            .is_some_and(|p| p > pos)
    });
    let layer = &resume.scene["media"][0];
    let base = resume.scene["media_sample"].as_u64().unwrap() - layer["position"].as_u64().unwrap();
    let expected = (base + layer["duration"].as_u64().unwrap()).div_ceil(1920) * 1920;
    let done = joined.wait(&run, |s| s.scene["version"] == 2);
    assert_eq!(done.scene["id"], 2);
    assert_eq!(event(&done)["triggered_48k"], expected);
    assert_eq!(done.scene["sample_48k"], expected);
    let after = run.wait(|s| time(s) > expected + 46080);
    assert_eq!(after.recording["run"], initial.recording["run"]);
    assert!(
        orange_sessions::running(&orange_sessions::user_data().unwrap()).unwrap()[0]
            .scene_plan
            .is_none()
    );
    assert!(after.destinations.iter().all(|d| {
        initial
            .destinations
            .iter()
            .any(|i| d.destination == i.destination && d.connection == i.connection)
    }));
    let raw = request(m.address, &m.token, json!({"command":"snapshot"}))
        .unwrap()
        .unwrap();
    let events = history(&mut run);
    assert_eq!(events.len(), 3);
    for sink in &mut sinks {
        finish(sink);
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let mut outputs = vec![decode(&files[0], 0, applied, expected)];
    for (name, target) in [("one.flv", "output-1"), ("two.flv", "output-2")] {
        let o = raw["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["destination"] == target)
            .unwrap();
        outputs.push(decode(
            &dir.join(name),
            o["source_origin_ms"].as_u64().unwrap() * 48,
            applied,
            expected,
        ));
    }
    eprintln!(
        "Room switch media {}",
        json!({"events":events,"outputs":outputs,"first_applied":applied,"media_end":expected,
        "pause_48k":time(&frozen)-time(&armed),"position_48k":pos,"dissolve_ms":600,"connections_kept":true,"stale_f9_blocked":true,"overview_checked":true,"redacted":true})
    );
}

#[test]
#[ignore = "packaged worker, isolated Windows room, FFmpeg and two local receivers"]
fn windows_recall_after_reopen_uses_only_verified_saved_layouts() {
    use crate::production::tests::board::verify;
    let dir = folder("room-recall");
    let m = manager();
    let (mut run, mut sinks, initial) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), true);
    let blue = colour(2, [24, 41, 213]);
    assert_eq!(initial.scene["recent"], json!([]));
    let mut first = Operator::open(&m, &blue);
    first.key(&run);
    let middle = first.wait(&run, |s| {
        s.scene["version"] == 1 && s.scene["pending"] == false
    });
    let cut = middle.scene["sample_48k"].as_u64().unwrap();
    assert!(cut.is_multiple_of(1920));
    assert_eq!(middle.scene["recent"][0]["id"], 1);
    assert!(
        !middle.scene["recent"]
            .to_string()
            .contains("private-target")
    );
    drop(first);

    // The new desk has no local take history. A modified draft with the
    // same scene number must not silently replace the previous shot.
    let mut op = Operator::open(&m, &blue);
    let mut changed = Deck::default();
    changed.scenes = vec![colour(1, [12, 213, 25]), blue.clone()];
    changed.selected = 2;
    op.editor = Editor::new(changed);
    op.press(&run, "最近播过的场景");
    let labels = op
        .frame(&run, vec![])
        .shapes
        .into_iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = s.shape {
                Some(t.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert!(labels.iter().any(|s| s.contains("布局或来源已变更")));
    assert!(!labels.iter().any(|s| s.contains("找回预览 #1")));
    op.key(&run);
    assert!(!op.desk.pending());
    op.choose(&blue);
    op.press(&run, "最近播过的场景");
    op.press(&run, "找回预览 #1");
    assert!(op.editor.pending());
    load_preview(&op.ctx, &mut op.editor, 1);
    let loaded = op.load(&run);
    assert_eq!(loaded.scene["id"], 2);
    assert_eq!(loaded.scene["version"], 1);
    let held = run.wait(|s| time(s) > cut + 69000);
    assert_eq!(held.scene["id"], 2);
    assert_eq!(held.scene["pending"], false);
    op.key(&run);
    let finished = op.wait(&run, |s| {
        s.scene["version"] == 2 && s.scene["pending"] == false
    });
    assert_eq!(finished.scene["id"], 1);
    assert_eq!(finished.scene["recent"][0]["id"], 2);
    assert_eq!(finished.scene["recent"][0]["sample_48k"], cut);
    assert_eq!(finished.scene["recent"].as_array().unwrap().len(), 1);
    let back = finished.scene["sample_48k"].as_u64().unwrap();
    assert!(back.is_multiple_of(1920));
    let end = run.wait(|s| time(s) > back + 60000);
    assert_eq!(end.recording["run"], initial.recording["run"]);
    assert!(initial.destinations.iter().all(|a| {
        end.destinations
            .iter()
            .any(|b| a.destination == b.destination && a.connection == b.connection)
    }));
    let raw = request(m.address, &m.token, json!({"command":"snapshot"}))
        .unwrap()
        .unwrap();
    assert!(history(&mut run).is_empty());
    for sink in &mut sinks {
        finish(sink);
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |id: &str| {
        raw["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == id)
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap()
    };
    eprintln!(
        "Room recall evidence {}",
        json!({
            "version":env!("CARGO_PKG_VERSION"),"pointer":true,"f9_held":true,
            "reopened":true,"changed_draft_blocked":true,"preloaded":true,
            "connections_kept":true,"same_recording":true,"cut_48k":cut,"back_48k":back,
            "wide":verify(&dir.join("one.flv"),origin("output-1"),cut,Some(back)),
            "tall":verify(&dir.join("two.flv"),origin("output-2"),cut,Some(back)),
            "recording":verify(&files[0],0,cut,Some(back))
        })
    );
}

#[test]
#[ignore = "packaged worker and isolated Windows recording profile"]
fn linked_take_in_windows_room_rechecks_mix_and_applies_on_dissolve_start() {
    use orange_program::mix::{
        Levels,
        memory::{Action as Operation, Edit, Slot},
    };
    let dir = folder("switch-linked-mix");
    let m = manager();
    let (mut run, _, initial) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    let before = run.wait(|s| s.mix["memory"]["ready"] == true);
    let v = before.mix["version"].as_u64().unwrap();
    let gate = standby(&before)["revision"].as_u64().unwrap();
    let store = Edit {
        fade_ms: 0,
        action: Operation::Store,
        slot: Slot::A,
        revision: 0,
        mix: v,
        gate,
        locks: 0,
    };
    run.send(Action::MixMemory(store)).unwrap();
    let mut alt = Levels {
        mute_all: true,
        ..Default::default()
    };
    alt.routes.stream.programme = false;
    run.send(Action::SetLevels(v, alt)).unwrap();
    run.wait(|s| s.mix["applied_version"] == v + 1);
    let target = colour(2, [20, 180, 36]);
    let mut op = Operator::open(&m, &target);
    op.desk.manual.set(Transition {
        effect: Effect::Dissolve,
        duration_ms: 600,
    });
    let loaded = op.load(&run);

    let recall = Edit {
        action: Operation::Recall,
        revision: 1,
        mix: v + 1,
        ..store
    };
    let mut cmd = json!({"command":"take_scene","expected":0,"scene":target,"session_id":run.1,"mix_recall":recall});
    assert!(request(m.address, &m.token, cmd.clone()).is_err());
    cmd["preload"] = loaded.scene["preload"]["id"].clone();
    cmd["mix_recall"] = json!(store);
    assert!(request(m.address, &m.token, cmd).is_err());

    op.press(&run, "切场并调用混音 A…");
    assert!(op.desk.mix_take.reviewing());
    alt.programme.percent = 42;
    run.send(Action::SetLevels(v + 1, alt)).unwrap();
    run.wait(|s| s.mix["applied_version"] == v + 2);
    op.key(&run);
    assert!(!op.desk.pending() && !op.desk.mix_take.reviewing());
    let unchanged = run.snapshot();
    assert_eq!(unchanged.scene["version"], 0);
    assert_eq!(
        unchanged.scene["preload"]["id"],
        loaded.scene["preload"]["id"]
    );
    op.press(&run, "切场并调用混音 A…");
    op.press(&run, "与转场等长");
    op.press(&run, "确认切场并调用 A");
    let moving = op.wait(&run, |s| s.mix["memory_fade"]["start_sample_48k"].is_u64());
    assert_eq!(moving.mix["memory_fade"]["duration_ms"], 600);
    assert_eq!(
        moving.mix["memory_fade"]["start_sample_48k"],
        moving.mix["applied_sample"]
    );
    let done = op.wait(&run, |s| {
        s.scene["version"] == 1 && s.mix["applied_version"] == v + 3
    });
    assert_eq!(done.recording["run"], initial.recording["run"]);
    assert_eq!(done.mix["memory"]["revision"], 2);
    assert_eq!(done.mix["levels"]["mute_all"], true);
    assert_eq!(done.mix["levels"]["routes"], before.mix["levels"]["routes"]);
    let at = done.mix["applied_sample"].as_u64().unwrap();
    let end = done.scene["sample_48k"].as_u64().unwrap();
    assert_eq!(done.scene["mix_take"]["start_sample_48k"], at);
    assert_eq!(done.scene["mix_take"]["slot"], "A");
    assert_eq!(end - at, 600 * 48);
    assert!(done.mix["memory_fade"].is_null());
    assert!(history(&mut run).is_empty());
    println!(
        "Room linked take evidence {}",
        json!({"start_48k":at,"end_48k":end,"mix_applied_48k":at,"fade_ms":600,
        "recording_sealed":true,"master_mute_preserved":true,"stale_review_cancelled":true})
    );
}

#[test]
#[ignore = "packaged worker and isolated Windows recording profile"]
fn automatic_mix_in_windows_room_cancels_a_stale_plan_without_a_cut() {
    use orange_program::mix::{
        Levels,
        memory::{Action as Operation, Edit, Slot},
    };
    let dir = folder("switch-auto-mix");
    let m = manager();
    let (mut run, _, initial) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    let before = run.wait(|s| s.mix["memory"]["ready"] == true);
    let v = before.mix["version"].as_u64().unwrap();
    let gate = standby(&before)["revision"].as_u64().unwrap();
    let store = Edit {
        fade_ms: 0,
        action: Operation::Store,
        slot: Slot::A,
        revision: 0,
        mix: v,
        gate,
        locks: 0,
    };
    run.send(Action::MixMemory(store)).unwrap();
    let mut alt = Levels {
        mute_all: true,
        ..Default::default()
    };
    alt.routes.stream.programme = false;
    run.send(Action::SetLevels(v, alt)).unwrap();
    run.wait(|s| s.mix["applied_version"] == v + 1);
    let target = colour(2, [20, 180, 36]);
    let mut op = Operator::open(&m, &target);
    op.desk.manual.set(Transition::default());
    let loaded = op.load(&run);
    let mut cmd = json!({"command":"arm_scene","session_id":run.1,"slot":loaded.scene["preload"]["id"],"scene":target,
        "plan":{"expected":0,"gate":gate,"prior":0,"trigger":{"kind":"after","seconds":10},"transition":Transition::default()},
        "mix_recall":store});
    assert!(request(m.address, &m.token, cmd.clone()).is_err());
    cmd["mix_recall"] = json!(Edit {
        action: Operation::Recall,
        revision: 1,
        ..store
    });
    assert!(request(m.address, &m.token, cmd).is_err());
    assert_eq!(
        run.snapshot().scene["preload"]["id"],
        loaded.scene["preload"]["id"]
    );
    let confirm = |op: &mut Operator| {
        op.press(&run, "安排并调用混音 A…");
        op.key(&run);
        assert!(op.desk.automatic.reviewing() && !op.desk.pending());
        op.press(&run, "渐变 2000 ms");
        op.press(&run, "确认自动切场并调用 A");
        let current = op.wait(&run, |s| event(s)["phase"] == "armed");
        assert_eq!(event(&current)["mix_slot"], "A");
        op.frame(&run, vec![]);
    };
    confirm(&mut op);
    op.press(&run, "暂停切场倒计时");
    op.wait(&run, |s| event(s)["delay_change"]["paused"] == true);
    alt.programme.percent = 42;
    run.send(Action::SetLevels(v + 1, alt)).unwrap();
    let cancelled = op.wait(&run, |s| {
        event(s)["phase"] == "mix_changed" && s.mix["applied_version"] == v + 2
    });
    assert_eq!(cancelled.scene["version"], 0);
    assert_eq!(cancelled.mix["levels"], json!(alt));
    assert_eq!(cancelled.mix["memory"]["revision"], 1);
    op.load(&run);
    confirm(&mut op);
    op.press(&run, "立即切入已安排场景");
    let done = op.wait(&run, |s| {
        s.scene["version"] == 1 && event(s)["phase"] == "applied"
    });
    assert_eq!(done.mix["levels"]["mute_all"], true);
    assert_eq!(done.mix["levels"]["routes"], before.mix["levels"]["routes"]);
    assert_eq!(done.mix["applied_sample"], event(&done)["triggered_48k"]);
    assert_eq!(done.mix["memory_fade"]["duration_ms"], 2000);
    assert_eq!(
        done.mix["memory_fade"]["start_sample_48k"],
        done.mix["applied_sample"]
    );
    assert_eq!(done.recording["run"], initial.recording["run"]);
    let events = history(&mut run);
    assert_eq!(events.len(), 6);
    assert!(events.iter().all(|e| e["mix_slot"] == "A"));
    assert_eq!(events[2]["phase"], "mix_changed");
    assert_eq!(events[5]["phase"], "applied");
    println!(
        "Room scheduled mix evidence {}",
        json!({"cancelled_48k":events[2]["sample_48k"],"fade_ms":2000,
        "applied_48k":events[5]["sample_48k"],"mix_applied_48k":done.mix["applied_sample"],
        "recording_sealed":true,"master_mute_preserved":true,"cancelled_on_edit":true,"receipts":events.len()})
    );
}

fn standby(s: &Snapshot) -> Value {
    serde_json::to_value(s.standby).unwrap()
}

fn set_standby(run: &Session, s: &Snapshot, active: bool) {
    let mut cmd = json!({"command":"set_standby","session_id":run.1,"active":active,"expected":standby(s)["revision"]});
    if !active {
        cmd["scene_version"] = s.scene["version"].clone();
    }
    request(run.0.address, &run.0.token, cmd)
        .unwrap_or_else(|e| panic!("standby {active} {:?} {e}", standby(s)))
        .unwrap();
}

#[test]
#[ignore = "packaged worker and isolated Windows recording profile"]
fn windows_room_switch_cancel_cover_and_countdown() {
    let dir = folder("switch-timer");
    let m = manager();
    let (mut run, _, initial) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    let next = colour(2, [15, 210, 30]);
    let mut op = Operator::open(&m, &next);

    // Another controller has replaced this desk's preload. A cancelled
    // local intent must not remove the replacement or turn into an F9 take.
    let cached = op.load(&run);
    let stale = cached.scene["preload"]["id"].clone();
    let other = crate::production::nonce().unwrap();
    request(
        m.address,
        &m.token,
        json!({"command":"release_preload","session_id":run.1,"slot":stale}),
    )
    .unwrap()
    .unwrap();
    let replace = json!({"command":"preload_scene","session_id":run.1,"expected":0,"gate":standby(&cached)["revision"],
        "slot":other,"scene":next,"captures":next.bindings()});
    request(m.address, &m.token, replace.clone())
        .unwrap()
        .unwrap();
    op.key(&run);
    assert!(!op.desk.pending());
    op.press(&run, "取消预载");
    let replaced = op.wait(&run, |s| s.scene["preload"]["id"] == other);
    assert_eq!(replaced.scene["version"], 0);
    op.press(&run, "取消预载");
    op.wait(&run, |s| s.scene["preload"].is_null());

    let first = op.arm(&run, "确认后计时");
    op.press(&run, "取消自动切场");
    op.wait(&run, |s| event(s)["phase"] == "cancelled");
    let second = op.arm(&run, "确认后计时");
    let old = json!({"command":"automatic_scene","session_id":run.1,"revision":event(&first)["revision"],"take_now":true});
    assert!(request(m.address, &m.token, old).is_err());
    set_standby(&run, &second, true);
    let covered = op.wait(&run, |s| {
        event(s)["phase"] == "covered"
            && standby(s)["active"] == true
            && standby(s)["pending"] == false
    });
    assert_eq!(covered.scene["version"], 0);
    set_standby(&run, &covered, false);
    op.wait(&run, |s| {
        standby(s)["active"] == false && standby(s)["pending"] == false
    });
    assert!(request(m.address, &m.token, replace).is_err());
    let third = op.arm(&run, "确认后计时");
    drop(op);
    let mut op = Operator::open(&m, &colour(4, [40, 60, 70]));
    op.press(&run, "立即切入已安排场景");
    let early = op.wait(&run, |s| s.scene["version"] == 1);
    assert_eq!(early.scene["id"], 2);
    assert_eq!(event(&early)["early"], true);
    assert!(time(&early) < time(&third) + 10 * 48000);

    let mut opener = colour(3, [85, 20, 60]);
    let timer = orange_program::scene::timer::Timer {
        countdown: Some(6),
        finish: orange_program::scene::timer::Finish::Message {
            text: "private-countdown".into(),
        },
        ..Default::default()
    };
    opener.add(Input::Timer { timer }).unwrap();
    run.send(Action::TakeScene(1, opener, Default::default()))
        .unwrap();
    let live = op.wait(&run, |s| {
        s.scene["version"] == 2
            && s.scene["countdowns"][0]["remaining_ms"]
                .as_u64()
                .is_some_and(|v| v < 4700)
    });
    let start = live.scene["sample_48k"].as_u64().unwrap();
    let armed = op.arm(&run, "计时器 #1 归零");
    let remaining = armed.scene["automatic"]["remaining_ms"].as_u64().unwrap();
    assert!(remaining > 0 && remaining < 4700);
    drop(op);
    let fired = run.wait(|s| s.scene["version"] == 3);
    assert_eq!(fired.scene["id"], 4);
    assert_eq!(event(&fired)["triggered_48k"], start + 6 * 48000);

    // The same timed trigger must run without an attached controller.
    let mut op = Operator::open(&m, &next);
    let timed = op.arm(&run, "确认后计时");
    let after = event(&timed)["armed_48k"].as_u64().unwrap();
    drop(op);
    thread::sleep(Duration::from_millis(10250));
    let done = run.wait(|s| s.scene["version"] == 4);
    assert_eq!(event(&done)["triggered_48k"], after + 10 * 48000);
    assert_eq!(done.recording["run"], initial.recording["run"]);
    let events = history(&mut run);
    assert_eq!(events.len(), 13);
    assert_eq!(events[1]["phase"], "cancelled");
    assert_eq!(events[3]["phase"], "covered");
    assert_eq!(events[6]["phase"], "applied");
    assert_eq!(events[9]["phase"], "applied");
    assert_eq!(events[12]["phase"], "applied");
    eprintln!(
        "Room switch timer {}",
        json!({"events":events,"countdown_start":start,"remaining_ms":remaining,
        "replacement_kept":true,"stale_gate_denied":true,"stale_revision_denied":true,"recording_sealed":true})
    );
}

#[test]
#[ignore = "packaged worker and isolated Windows slideshow recording"]
fn windows_room_switch_paused_gallery_keeps_its_clock() {
    use orange_program::scene::slideshow::{Action as Move, Edit, End, Link, Show, Slide};
    let dir = folder("switch-gallery");
    let m = manager();
    let store = ImageStore::new(&orange_sessions::user_data().unwrap());
    let mut show = Show {
        end: End::Hold,
        start_paused: true,
        ..Default::default()
    };
    for rgba in [[200, 18, 7, 255], [44, 174, 90, 255]] {
        let file = dir.join(format!("page-{}.png", show.slides.len()));
        image::RgbaImage::from_pixel(64, 36, image::Rgba(rgba))
            .save(&file)
            .unwrap();
        show.slides.push(Slide {
            digest: store.import_file(&file).unwrap(),
            duration_ms: 1000,
        });
    }
    let mut initial = colour(1, [50, 30, 20]);
    initial.add(Input::Slideshow { show }).unwrap();
    let (mut run, _, _) = local_scene(&m, &dir, 1, 1, initial, false);
    let mut op = Operator::open(&m, &colour(2, [30, 60, 200]));
    let armed = op.arm(&run, "图片轮播 #1 播完");
    assert_eq!(armed.scene["automatic"]["remaining_ms"], 2000);
    drop(op);
    let held = run.wait(|s| time(s) > time(&armed) + 48000);
    assert_eq!(held.scene["automatic"]["remaining_ms"], 2000);
    let mut resume = Edit {
        version: 0,
        gate: standby(&held)["revision"].as_u64().unwrap(),
        revision: held.scene["slideshows"]["revision"].as_u64().unwrap(),
        layer: 1,
        action: Move::Resume,
        link: Link::Free,
    };
    assert!(run.send(Action::Slideshow(resume)).is_err());
    resume.link = Link::Automatic {
        revision: event(&held)["revision"].as_u64().unwrap(),
    };
    run.send(Action::Slideshow(resume)).unwrap();
    let done = run.wait(|s| s.scene["version"] == 1);
    assert_eq!(done.scene["id"], 2);
    let id = run.1.clone();
    let events = history(&mut run);
    assert_eq!(events.len(), 3);
    let mut bytes = vec![];
    orange_sessions::export(&orange_sessions::user_data().unwrap(), 1, &id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("page-0.png"));
    let actions = text
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .unwrap()
                .get("slideshow")
                .cloned()
        })
        .collect::<Vec<_>>();
    assert_eq!(actions.len(), 1);
    let at = actions[0]["sample_48k"].as_u64().unwrap();
    assert_eq!(events[1]["triggered_48k"], at + 2 * 48000);
    eprintln!(
        "Room switch slideshow {}",
        json!({"events":events,"resume":at,"held_48k":time(&held)-time(&armed),
        "unlinked_resume_refused":true,"recording_sealed":true})
    );
}
