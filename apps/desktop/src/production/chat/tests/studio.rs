use super::{contract::Service, *};
#[path = "studio/watch.rs"]
mod watch;
use crate::production::{
    Panel,
    tests::{begin, destination, finish, listen, movies, path, prepare, stop, wait},
};
use crate::relay::scenes::Editor;
use orange_program::{
    canvas::Canvas,
    scene::{Deck, ImageStore, Input, Scene},
    viewing::{Check, Receiver},
};
use std::{fs, net::TcpListener, process::Command, sync::atomic::Ordering, thread, time::Duration};

fn pump(panel: &mut Panel, until: impl Fn(&Desk, &Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(185);
    loop {
        let run = panel.active.as_ref().unwrap();
        let state = run.state();
        assert!(state.result.is_none(), "unexpected worker exit");
        panel.chat.tick(&state.snapshot, run);
        let s = state.snapshot;
        if until(&panel.chat, &s) {
            return s;
        }
        assert!(
            Instant::now() < deadline
                && s["cue"]["state"] != "failed"
                && s["cue"]["state"] != "expired",
            "status {:?} / {} / {}",
            state.note,
            s["cue"]["state"],
            panel.chat.sources.values().next().map_or("", |s| s.status)
        );
        thread::sleep(Duration::from_millis(40));
    }
}

fn decoded(file: &std::path::Path, kind: &str) -> Vec<u8> {
    let bin = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let mut c = Command::new(bin);
    c.args(["-nostdin", "-v", "error", "-i"]).arg(file);
    if kind == "audio" {
        c.args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    } else {
        c.args([
            "-an",
            "-vf",
            "scale=16:16",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ]);
    }
    let out = c.arg("-").output().unwrap();
    assert!(out.status.success());
    out.stdout
}
fn verify(file: &std::path::Path, at: usize) -> Value {
    let audio = decoded(file, "audio");
    let video = decoded(file, "video");
    assert!(
        video.len() > 768 * 25
            && video
                .as_chunks::<768>()
                .0
                .iter()
                .all(|pixels| pixels.iter().any(|&p| p > 100))
    );
    let peak = |bytes: &[u8]| {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    let held = peak(&audio[..(at - 12000) * 2]);
    let spoken = peak(&audio[(at + 5000) * 2..]);
    assert!(held <= 2 && spoken > 650, "peak {held} / {spoken}");
    json!({"frames":video.len()/768,"preapproval_peak":held,"approved_peak":spoken})
}
#[test]
#[ignore = "requires local Ollama, Mandarin synthesis, media workers and an isolated loopback receiver"]
fn selected_comment_to_approved_voice_and_history() {
    exercise(Platform::Youtube, "audience");
}

#[test]
#[ignore = "requires local Ollama, Mandarin synthesis, media workers and an isolated loopback receiver"]
fn twitch_selected_comment_to_approved_voice_and_history() {
    exercise(Platform::Twitch, "audience-twitch");
}

fn exercise(platform: Platform, case: &str) {
    let (dir, editor, mut panel, asset, model, warm_ms) = setup(case);
    let mut receiver = add_target(&dir, &mut panel, platform, Canvas::Landscape, "audience");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let live = wait(run, |s| connection(s, 1).is_some());
    let id = live["session_id"].as_str().unwrap().to_owned();
    let stream = connection(&live, 1).unwrap();
    take_scene(run, &live, &asset);
    let youtube;
    let twitch;
    let (feed, deleted, revoked) = if platform == Platform::Twitch {
        twitch = super::twitch::tests::Service::new(false);
        (
            twitch.subscribe(),
            &twitch.flags.deleted,
            &twitch.flags.revoked,
        )
    } else {
        youtube = Service::new(false);
        (
            youtube.subscribe(),
            &youtube.flags.deleted,
            &youtube.flags.revoked,
        )
    };
    let source = panel.chat.sources.get_mut(&1).unwrap();
    source.video = super::contract::VIDEO.into();
    source.login = "owner".into();
    source.connect(feed);
    let (prepared, _) = panel.speaker.last_warm().unwrap();
    assert_eq!(prepared, model);
    panel.chat.model = prepared.to_owned();
    pump(&mut panel, |desk, s| {
        desk.sources[&1].inbox.pending.len() == 2
            && (platform != Platform::Twitch || desk.sources[&1].inbox.accepted == 3)
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    let status_check = &mut panel
        .chat
        .sources
        .get_mut(&1)
        .unwrap()
        .feed
        .as_mut()
        .unwrap()
        .check;
    assert!(status_check.ask(stream));
    assert!(!status_check.ask(stream));
    let first = pump(&mut panel, |desk, _| {
        desk.sources[&1]
            .feed
            .as_ref()
            .unwrap()
            .check
            .current()
            .is_some()
    });
    assert_eq!(
        panel.chat.sources[&1]
            .feed
            .as_ref()
            .unwrap()
            .check
            .current(),
        Some(status::Report::Broadcast(
            orange_youtube::broadcast::State::Live
        ))
    );
    assert!(first["destinations"][0]["viewing"].is_null());
    panel
        .chat
        .pick(
            next_row(&panel.chat, 1),
            &first,
            panel.active.as_ref().unwrap(),
            &panel.speaker,
        )
        .unwrap();
    let initial = pump(&mut panel, |_, s| s["cue"]["state"] == "awaiting_review");
    assert_eq!(initial["cue"]["comment"]["number"], 1);
    assert!(initial["cue"]["draft"].as_str().unwrap().contains('橙'));
    assert!(
        panel
            .chat
            .pick(
                next_row(&panel.chat, 1),
                &initial,
                panel.active.as_ref().unwrap(),
                &panel.speaker
            )
            .is_err()
    );
    deleted.store(true, Ordering::SeqCst);
    let removed = pump(&mut panel, |_, s| s["cue"]["state"] == "cancelled");
    assert_eq!(panel.chat.sources[&1].inbox.pending.len(), 1);
    panel
        .chat
        .pick(
            next_row(&panel.chat, 1),
            &removed,
            panel.active.as_ref().unwrap(),
            &panel.speaker,
        )
        .unwrap();
    let second = pump(&mut panel, |_, s| s["cue"]["state"] == "awaiting_review");
    assert_eq!(second["cue"]["comment"]["number"], 2);
    assert!(
        !second["cue"]["material_refs"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let approved = "谢谢你的提问，试播杯的颜色是橙色。";
    panel.speaker.dispatch(
        panel.active.as_ref().unwrap(),
        &second,
        json!({"command":"review","generation":second["cue"]["generation"],"text":approved}),
    );
    let done = pump(&mut panel, |_, s| s["cue"]["state"] == "finished");
    assert_eq!(done["cue"]["utterance"], approved);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(done["dialogue_memory"]["revision"], 0);
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    assert_eq!(connection(&done, 1), Some(stream));
    assert!(panel.chat.sources[&1].inbox.pending.is_empty());
    revoked.store(true, Ordering::SeqCst);
    let after = pump(&mut panel, |desk, _| desk.sources[&1].feed.is_none());
    assert_eq!(connection(&after, 1), Some(stream));
    let file = dir.join("audience.flv");
    let observed = verify(&file, at);
    let check = Check {
        request_id: nonce().unwrap(),
        destination: "target-1".into(),
        connection: stream,
        receiver: Receiver::ControlledReceiver,
        picture: true,
        sound: true,
        evidence_sha256: None,
    };
    panel
        .active
        .as_ref()
        .unwrap()
        .send(json!({"command":"viewer_check","check":check}));
    let seen = pump(&mut panel, |_, s| {
        s["destinations"][0]["viewing"][0]["check"]["receiver"] == "controlled_receiver"
    });
    assert_eq!(seen["destinations"][0]["quality"]["skipped_frames"], 0);
    stop(&mut panel);
    finish(&mut receiver);
    let output = verify(&file, at);
    let recording = verify(&movies(&dir)[0], at);
    let profile = if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    };
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(profile);
    let record = orange_sessions::record(&home, 1, &id).unwrap();
    assert_eq!(record.outputs[0].platform, platform.key());
    assert_eq!(record.viewing.len(), 1);
    assert_eq!(record.outputs[0].connections.unchecked, 1);
    assert_eq!(record.answers.len(), 2);
    assert_eq!(record.answers[0].number, 2);
    assert_eq!(record.answers[0].state, "finished");
    assert!(record.answers[0].approved_ms.is_some());
    assert_eq!(record.answers[1].state, "cancelled");
    assert!(record.answers[1].approved_ms.is_none());
    assert_eq!(
        record.viewing[0].check.receiver,
        Receiver::ControlledReceiver
    );
    assert_eq!(
        record
            .events
            .iter()
            .filter(|e| e.2 == "comment_selected")
            .count(),
        2
    );
    let mut diag = vec![];
    orange_sessions::export(&home, 1, &id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    let selected = diag
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row["type"] == "studio_answer")
        .collect::<Vec<_>>();
    assert_eq!(selected.len(), 2);
    assert!(
        selected
            .iter()
            .all(|r| r["destination"] == "output-1" && r["connection"] == stream)
    );
    check_private(&diag);
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"platform":platform.key(),"contract":"loopback","selections":2,"withdrawn":1,"approvals":1,
        "model_warm_ms":warm_ms,"platform_status":"simulated_live","platform_viewer_unchecked":true,"viewer":"controlled_receiver","stream_connection":stream,"speech_at":at,"live_decode":observed,"output":output,"recording":recording,"private_fields_excluded":true});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    println!("{summary}");
}

fn setup(
    case: &str,
) -> (
    std::path::PathBuf,
    Editor,
    Panel,
    orange_avatar::Asset,
    String,
    u128,
) {
    let (dir, editor, mut panel, asset) = setup_offline(case);
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    let warm_ms = panel.speaker.warm_test(&model).as_millis();
    (dir, editor, panel, asset, model, warm_ms)
}

fn setup_offline(case: &str) -> (std::path::PathBuf, Editor, Panel, orange_avatar::Asset) {
    with_materials(
        case,
        json!({"cards":[{"code":"cup","title":"试播杯","kind":"product","approved":true,"facts":"试播杯是橙色的。","script":manual::LINE}]}),
    )
}

fn with_materials(
    case: &str,
    materials: Value,
) -> (std::path::PathBuf, Editor, Panel, orange_avatar::Asset) {
    let (dir, _, mut panel) = prepare(case);
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    editor.select_actor(&asset, "主持");
    let plan = json!({"version":1,"name":"讲解员","opening":"","sheet":{"review_answers":false,"show_captions":true,
        "materials":materials}});
    fs::write(dir.join("presenter.json"), plan.to_string()).unwrap();
    panel.host_profile(&dir);
    panel.host.enabled = true;
    (dir, editor, panel, asset)
}

fn add_target(
    dir: &std::path::Path,
    panel: &mut Panel,
    platform: Platform,
    canvas: Canvas,
    name: &str,
) -> crate::production::tests::Receiver {
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let receiver = listen(dir, &addr, name);
    let mut dest = destination(&addr, canvas);
    dest.platform = platform;
    panel.destinations.push(dest);

    receiver
}
fn take_scene(run: &Run, live: &Value, asset: &orange_avatar::Asset) {
    let mut scene = Scene::new(3, "测试形象".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    run.send(json!({"command":"take_scene","scene":scene,"expected":live["scene"]["version"],"captures":{}}));
}

fn check_private(diag: &str) {
    for marker in [
        "private-source-id",
        "author-private",
        "试播杯",
        "观众",
        "fixture-chat",
        "example_123",
        "test-access",
        "private-device",
        "private-transmission",
        "private-refresh",
        "ACTIVATE",
        "sampleapp",
        "studio-check",
        "127.0.0.1",
    ] {
        assert!(!diag.contains(marker), "private value in export");
    }
}
mod dual;
mod guided;
mod manual;
mod narration;
mod rehearsal;

fn next_row(desk: &Desk, target: usize) -> RowId {
    desk.rows()
        .into_iter()
        .find(|(id, _)| id.target == target)
        .unwrap()
        .0
}
