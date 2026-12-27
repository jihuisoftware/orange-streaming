//! Exercise the real Windows room manager, authenticated worker and egui
//! voice controls with a synthesized in-memory prompt and no device access.
use super::*;
use crate::{
    production::tests::{finish, listen, movies, path},
    relay::{
        Action, Canvas, Mix, NativeStart, Platform, Recording, Scene, StartSource, Target, request,
    },
};
use egui::{Event, Key, PointerButton};
use orange_program::scene::Input;
use std::{net::TcpListener, path::Path, process::Command, thread, time::Instant};

struct Session<'a>(&'a Manager, String);
impl Session<'_> {
    fn wait(&self, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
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
    fn snapshot(&self) -> Snapshot {
        let s = self
            .0
            .preview(Canvas::Landscape, false, None)
            .unwrap()
            .expect("worker not running");
        assert_eq!(s.session_id.as_deref(), Some(self.1.as_str()));
        s
    }
    fn send(&self, cmd: Action) -> std::io::Result<Option<Snapshot>> {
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
struct Desk {
    ui: Panel,
    ctx: egui::Context,
    model: String,
    text: String,
}
impl Desk {
    fn draw(&mut self, s: &Snapshot, events: Vec<Event>) -> (egui::FullOutput, Option<Value>) {
        let mut question = None;
        let result = self.ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(980., 920.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(cmd) = self.ui.show(ui, s, &self.model, &mut self.text) {
                        assert!(question.replace(cmd).is_none());
                    }
                });
            },
        );
        (result, question)
    }
    fn click(&mut self, run: &Session, label: &str) {
        let until = Instant::now() + Duration::from_secs(12);
        let pos = loop {
            let (out, ask) = self.draw(&run.snapshot(), vec![]);
            assert!(ask.is_none());
            if let Some(p) = out.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape
                    && t.galley.job.text == label
                {
                    let rect = t.visual_bounding_rect().intersect(shape.clip_rect);
                    return rect.is_positive().then(|| rect.center());
                }
                None
            }) {
                break p;
            }
            assert!(Instant::now() < until, "missing room control {label}");
            thread::sleep(Duration::from_millis(25));
        };
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        assert!(
            self.draw(&run.snapshot(), vec![Event::PointerMoved(pos), press(true)])
                .1
                .is_none()
        );
        assert!(self.draw(&run.snapshot(), vec![press(false)]).1.is_none());
    }
    fn hold(&mut self, run: &Session, duration: Duration) -> Snapshot {
        assert!(self.draw(&run.snapshot(), vec![key(true)]).1.is_none());
        let until = Instant::now() + Duration::from_secs(5);
        while !self.ui.voice.fixture_ready() {
            assert!(self.draw(&run.snapshot(), vec![]).1.is_none());
            assert!(Instant::now() < until, "room capture never armed");
            thread::sleep(Duration::from_millis(20));
        }
        let armed = run.snapshot();
        let since = Instant::now();
        while since.elapsed() < duration {
            assert!(self.draw(&run.snapshot(), vec![]).1.is_none());
            assert!(self.ui.listening());
            thread::sleep(Duration::from_millis(30));
        }
        armed
    }
}
fn key(pressed: bool) -> Event {
    Event::Key {
        key: Key::F8,
        physical_key: None,
        repeat: false,
        pressed,
        modifiers: Default::default(),
    }
}
fn port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn peaks(file: &Path, origin: u64, start: u64, end: u64, answer: u64) -> Value {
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
fn exercise(actor: &str, scene: bool, review: bool) -> Value {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home, "isolate the room database");
    let dir = home.join(format!("voice-{actor}-{scene}"));
    std::fs::create_dir(&dir).unwrap();
    let id = crate::secrets::token().unwrap();
    let selected = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    let mut local = crate::production::host::RoomModel::for_room(&selected);
    let warmed = local.warm_test(&selected).as_millis();
    assert!(local.can_ask() && local.name() == selected);
    let manager = Manager {
        executable: path("ORANGE_TEST_MEDIA_WORKER"),
        input: "127.0.0.1:0".parse().unwrap(),
        address: port(),
        token: crate::secrets::token().unwrap(),
        ingest_key: "local".into(),
    };
    let asset = orange_avatar::Asset::Builtin { id: actor.into() };
    let host = Box::new(NativeStart {
        asset: asset.clone(),
        name: "小橘".into(),
        opening: String::new(),
        rundown: orange_program::rundown::Rundown {
            review_answers: review,
            insert_wait_secs: 180,
            ..Default::default()
        },
    });
    let source = if scene {
        let mut s = Scene::new(1, "Test".into());
        s.add(Input::Pattern).unwrap();
        s.add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
        StartSource::Scene(s, Some(host))
    } else {
        StartSource::Actor(host)
    };
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: 1,
        revision: 1,
        title: "Room voice".into(),
        actor_key: actor.into(),
    };
    let record: Recording = serde_json::from_value(
        json!({"directory":dir,"container":"mp4","segment_seconds":120,"canvas":"landscape"}),
    )
    .unwrap();
    let destination = port().to_string();
    let mut receiver = listen(&dir, &destination, "public");
    let output = Target {
        trust_anchor: None,
        platform: Platform::Custom,
        combined: String::new(),
        canvas: Canvas::Landscape,
        server: format!("rtmp://{destination}/live"),
        key: "studio-check".into(),
    };
    manager
        .start(
            vec![("room".into(), output)],
            source,
            Some(session),
            Some(record),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
    let mut run = Session(&manager, id);
    let s = run.wait(|s| {
        s.voice_state().is_some()
            && s.destinations[0].state == "sending"
            && s.recording["duration_ms"].as_u64().unwrap_or(0) > 600
    });
    assert_eq!(s.mode, if scene { "scene" } else { "native" });
    assert_eq!(s.voice_input["review"], review);
    let mut desk = Desk {
        ui: Panel::new(&manager),
        ctx: egui::Context::default(),
        model: local.name().to_owned(),
        text: String::new(),
    };
    let d = desk.ui.voice.fixture("你喜欢什么颜色");
    desk.click(&run, "仅下次提问保留节目输入");
    let public = desk.hold(&run, d);
    assert_eq!(public.mix["question_input"]["ticket"], 0);
    assert!(public.mix["input_mute"]["last"].is_null());
    assert!(desk.draw(&run.snapshot(), vec![key(false)]).1.is_none());
    desk.click(&run, "丢弃转写");
    assert_eq!(run.snapshot().cue["generation"], s.cue["generation"]);
    let duration = desk.ui.voice.fixture("请用一句话介绍小猫");
    desk.click(&run, "松开后自动向本机模型提问");
    run.send(Action::Speak(
        crate::secrets::token().unwrap(),
        "这里是宠物街，接下来将介绍小猫、小狗和它们喜欢的游戏。这一段会被提问打断。".into(),
    ))
    .unwrap();
    let talking = run.wait(|s| s.cue["state"] == "speaking");
    let generation = talking.cue["generation"].as_u64().unwrap();
    let view = talking.voice_state().unwrap();
    let pid = view["programme"]["renderer_pid"].as_u64().unwrap();
    let mut bad = json!({"command":"protect_question","session_id":run.1,"generation":generation,"interrupt":true,
        "scene_version":s.scene["version"].as_u64().unwrap_or(0),"renderer_pid":pid+1,"standby_revision":0});
    assert!(request(manager.address, &manager.token, bad.clone()).is_err());
    bad["renderer_pid"] = pid.into();
    bad["session_id"] = "f".repeat(32).into();
    assert!(request(manager.address, &manager.token, bad).is_err());
    assert_eq!(run.snapshot().cue["generation"], generation);
    let armed = desk.hold(&run, duration);
    assert_eq!(armed.cue["state"], "cancelled");
    assert_eq!(armed.cue["silenced"], true);
    let mute = armed.mix["question_input"]["sample_48k"].as_u64().unwrap();
    let start = armed.mix["input_mute"]["through_48k"].as_u64().unwrap();
    let before = run.snapshot();
    let end = before.mix["input_mute"]["through_48k"].as_u64().unwrap();
    assert_eq!(
        before.mix["input_mute"]["last"]["locks"],
        json!({"microphone":true,"system":true})
    );
    assert!(start > mute && end > start);
    for input in [
        orange_program::mix::input_mute::Input::Microphone,
        orange_program::mix::input_mute::Input::System,
    ] {
        let unlock = orange_program::mix::input_mute::Edit::Release {
            input,
            gate: 0,
            revision: before.mix["input_mute"]["last"]["revision"]
                .as_u64()
                .unwrap(),
            mix: before.mix["version"].as_u64().unwrap(),
            through_48k: end,
        };
        assert!(run.send(Action::InputMute(unlock)).is_err());
    }
    let mut command = desk.draw(&before, vec![key(false)]).1;
    let deadline = Instant::now() + Duration::from_secs(14);
    while command.is_none() {
        thread::sleep(Duration::from_millis(20));
        assert!(Instant::now() < deadline, "transcription timed out");
        command = desk.draw(&run.snapshot(), vec![]).1;
    }
    let cmd = command.unwrap();
    assert_eq!(cmd["dictation"]["review"], review);
    for field in [
        "renderer_pid",
        "scene_version",
        "standby_revision",
        "memory_revision",
        "generation",
        "review",
        "transcribed_ms",
        "sent_ms",
    ] {
        let mut stale = cmd.clone();
        stale["dictation"][field] = match field {
            "review" => (!review).into(),
            "transcribed_ms" => 16000.into(),
            "sent_ms" => 0.into(),
            _ => (cmd["dictation"][field].as_u64().unwrap() + 1).into(),
        };
        assert!(
            run.send(Action::Ask(crate::secrets::token().unwrap(), stale))
                .is_err(),
            "accepted stale {field}"
        );
    }
    assert_eq!(run.snapshot().cue["generation"], generation + 1);
    run.send(Action::Ask(crate::secrets::token().unwrap(), cmd))
        .unwrap();
    let next = generation + 2;
    if review {
        let draft = run.wait(|s| s.cue["state"] == "awaiting_review");
        assert_eq!(draft.cue["generation"], next);
        assert!(draft.voice_state().is_none());
        assert_ne!(draft.dictation_timing["generation"], next);
        run.send(Action::Review(
            next,
            Some("小猫喜欢玩毛线球，也喜欢晒太阳。".into()),
        ))
        .unwrap();
    }
    let played = run.wait(|s| {
        s.dictation_timing["generation"] == next && s.mix["question_input"]["ticket"] == 0
    });
    assert_eq!(played.dictation_timing["reviewed"], review);
    let answer = played.dictation_timing["onset_sample_48k"]
        .as_u64()
        .unwrap();
    assert_eq!(
        played.mix["input_mute"]["last"],
        before.mix["input_mute"]["last"]
    );
    assert!(desk.draw(&played, vec![]).1.is_none());
    let after = run.wait(|s| {
        s.mix["input_mute"]["through_48k"]
            .as_u64()
            .is_some_and(|n| n > answer + 38400)
    });
    assert_eq!(after.cue["generation"], next);
    assert_eq!(
        after.destinations[0].connection,
        s.destinations[0].connection
    );
    let raw = request(
        manager.address,
        &manager.token,
        json!({"command":"snapshot"}),
    )
    .unwrap()
    .unwrap();
    let origin = raw["destinations"][0]["source_origin_ms"].as_u64().unwrap() * 48;
    run.send(Action::Stop).unwrap();
    run.1.clear();
    finish(&mut receiver);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    json!({"actor":actor,"mode":s.mode,"review":review,"generation":next,"lock_48k":mute,"warm_ms":warmed,
        "start_48k":start,"end_48k":end,"reply_48k":answer,"stop_us":armed.cue["stop_us"],
        "unlock_refused":true,"stale_submissions":8,"one_time_mix":true,"manual_draft":true,"stale_session_rejected":true,"stale_renderer_rejected":true,
        "inputs_still_locked":true,"same_connection":true,"timing":played.dictation_timing,
        "rtmp":peaks(&dir.join("public.flv"),origin,start,end,answer),"mp4":peaks(&files[0],0,start,end,answer)})
}

#[test]
#[ignore = "isolated Windows room profile, installed Mandarin speech and model, packaged workers and loopback FFmpeg"]
fn protected_questions_in_native_and_scene_rooms() {
    for (actor, scene, review) in [
        ("orange-duck", false, false),
        ("studio-fox", true, true),
        ("seed-san", false, true),
        ("orange-duck", true, true),
        ("studio-fox", false, false),
        ("seed-san", true, false),
    ] {
        eprintln!("Room voice evidence {}", exercise(actor, scene, review));
    }
}
