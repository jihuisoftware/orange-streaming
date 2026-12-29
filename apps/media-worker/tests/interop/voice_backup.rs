//! Give a real presenter an unavailable voice ID. No speech engine mock is
//! used. Only the explicitly approved PCM tone may reach the two senders.
use super::{
    media::amplitude,
    pattern::{start_local, wait_exit},
    profiles::{ID, worker},
    *,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use orange_program::scene::{Input, Rect, Scene};

fn wait(addr: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed");
        assert_ne!(s["recording"]["state"], "failed");
        if pred(&s) {
            return s;
        }
        assert!(
            Instant::now() < until,
            "cue {:?}, backup {:?}",
            s["cue"]["state"],
            s["backup_voice"]
        );
        std::thread::sleep(Duration::from_millis(35));
    }
}
fn command(state: &Value, action: Value) -> Value {
    json!({"command":"backup_voice","session_id":ID,"edit":{
        "expected":state["backup_voice"]["revision"],"generation":state["backup_voice"]["generation"],
        "gate":state["standby"]["revision"],"host":state["handoff"]["revision"],"action":action}})
}
fn tone(seconds: usize) -> String {
    let bytes = (0..48000 * seconds)
        .flat_map(|i| {
            let t = std::f64::consts::TAU * i as f64 * 770. / 48000.;
            ((t.sin() * 6000.) as i16).to_le_bytes()
        })
        .collect::<Vec<_>>();
    STANDARD.encode(bytes)
}

fn measure(path: &Path, origin: u64, auto: u64, manual: u64, cut: u64) -> Value {
    let video = packets(path, "v");
    let audio = packets(path, "a");
    for (stream, step) in [(&video, 0.04), (&audio, 1024. / 48000.)] {
        let first = seconds(&stream[0]);
        for (n, p) in stream.iter().enumerate() {
            assert!(
                (seconds(p) - first - n as f64 * step).abs() < 0.002,
                "timestamp gap {n}"
            );
        }
    }
    let raw = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm = raw
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect::<Vec<_>>();
    let first = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let levels = [
        auto - 19200,
        auto + 9600,
        auto + 64000,
        manual + 4800,
        cut + 7200,
    ]
    .map(|at| amplitude(&pcm, (at - first) as usize, 770.).round() as u32);
    assert!(
        levels[0] < 30 && levels[1] > 4500 && levels[2] < 30 && levels[3] > 4500 && levels[4] < 30,
        "{levels:?}"
    );
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=160:96:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<15360>().0;
    assert_eq!(frames.len(), video.len());
    // The actor occupies the centre. No speech panel from the failed
    // utterance may appear at the bottom of the image.
    assert!(
        frames
            .iter()
            .all(|f| f[160 * 60..].iter().all(|v| *v < 150))
    );
    json!({"frames":frames.len(),"audio_packets":audio.len(),"origin_ms":origin,"tone":levels,"no_false_caption":true})
}

#[test]
#[ignore = "packaged media and avatar workers, Windows voice lookup, FFmpeg loopback"]
fn approved_backup_survives_missing_voice_and_obeys_human_takeover() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (mut child, addr, mut sinks) = launch(root, orange_program::video::Rate::Fps25);
    let initial = wait(&addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|v| v > 1400)
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let arm = |automatic: bool, n| json!({"op":"arm","approved":true,"automatic":automatic,"pcm":tone(n)});
    let mut denied = command(&initial, arm(true, 1));
    denied["edit"]["action"]["approved"] = false.into();
    assert_eq!(admin(&addr, denied)["error"], "backup approval required");
    let mut invalid = command(&initial, arm(true, 1));
    invalid["edit"]["action"]["pcm"] = "not a recording".into();
    assert_eq!(admin(&addr, invalid)["error"], "invalid backup audio");
    let prepared = command(&initial, arm(true, 1));
    assert_eq!(admin(&addr, prepared.clone())["backup_revision"], 1);
    assert!(admin(&addr, prepared)["error"].is_string());
    let ready = wait(&addr, |s| s["backup_voice"]["samples"] == 48000);
    assert!(ready["backup_voice"].get("pcm").is_none());
    let speak = |id| {
        admin(
            &addr,
            json!({"command":"speak","session_id":ID,"request_id":format!("{id:032x}"),"text":"未播出的故障台词"}),
        )
    };
    let one = speak(1);
    assert_eq!(one["generation"], 1, "{one}");
    let done = wait(&addr, |s| {
        s["cue"]["generation"] == 1 && s["cue"]["state"] == "finished"
    });
    assert_eq!(done["cue"]["samples"], 48000);
    assert_eq!(done["backup_voice"]["samples"], 0);
    assert_eq!(done["backup_voice"]["last"]["reason"], "synthesis");
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    let auto = done["cue"]["start_sample_48k"].as_u64().unwrap();
    assert!(admin(&addr, command(&ready, json!({"op":"play"})))["error"].is_string());
    assert_eq!(speak(1)["generation"], 1);
    assert_eq!(speak(2)["generation"], 2);
    let failed = wait(&addr, |s| {
        s["cue"]["generation"] == 2 && s["cue"]["state"] == "failed"
    });
    assert_eq!(failed["backup_voice"]["samples"], 0);
    assert_eq!(
        admin(&addr, command(&failed, arm(false, 3)))["backup_revision"],
        3
    );
    let armed = wait(&addr, |s| s["backup_voice"]["samples"] == 144000);
    std::thread::sleep(Duration::from_millis(720));
    let play = command(&armed, json!({"op":"play"}));
    assert_eq!(admin(&addr, play.clone())["backup_revision"], 4);
    assert!(admin(&addr, play)["error"].is_string());
    let live = wait(&addr, |s| {
        s["cue"]["generation"] == 3 && s["cue"]["state"] == "speaking"
    });
    let manual = live["cue"]["start_sample_48k"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(580));
    let takeover = |n, human| {
        admin(
            &addr,
            json!({"command":"set_handoff","session_id":ID,"expected":n,"human":human}),
        )
    };
    assert_eq!(takeover(0, true)["revision"], 1);
    let held = wait(&addr, |s| {
        s["handoff"]["human"] == true && s["handoff"]["pending"] == false
    });
    let cut = held["handoff"]["sample_48k"].as_u64().unwrap();
    assert!(cut > manual + 14400 && cut < manual + 144000);
    assert!(admin(&addr, command(&held, arm(false, 1)))["error"].is_string());
    std::thread::sleep(Duration::from_millis(510));
    assert_eq!(takeover(1, false)["revision"], 2);
    let back = wait(&addr, |s| {
        s["handoff"]["human"] == false
            && s["handoff"]["pending"] == false
            && s["backup_voice"]["busy"] == false
    });
    assert_eq!(
        admin(&addr, command(&back, arm(false, 1)))["backup_revision"],
        5
    );
    let clearing = wait(&addr, |s| s["backup_voice"]["revision"] == 5);
    assert_eq!(
        admin(&addr, command(&clearing, json!({"op":"clear"})))["backup_revision"],
        6
    );
    let final_state = wait(&addr, |s| s["backup_voice"]["revision"] == 6);
    assert_eq!(final_state["dialogue_memory"]["turns"], 0);
    assert_eq!(final_state["backup_voice"]["samples"], 0);
    assert_eq!(final_state["cue"]["state"], "cancelled");
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let d = &initial["destinations"][i];
        assert_eq!(
            d["connection"],
            final_state["destinations"][i]["connection"]
        );
        outputs.push(measure(
            &root.join(format!("out{i}.flv")),
            d["source_origin_ms"].as_u64().unwrap(),
            auto,
            manual,
            cut,
        ));
    }
    let db = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let log = orange_sessions::record(&db, 1, ID).unwrap();
    assert_eq!(log.recordings.len(), 1);
    assert!(log.recordings[0].complete);
    assert_eq!(
        log.events.iter().filter(|r| r.2 == "backup_voice").count(),
        2
    );
    let mut raw = vec![];
    orange_sessions::export(&db, 1, ID, &mut raw).unwrap();
    let export = String::from_utf8(raw).unwrap();
    assert!(
        !export.contains("未播出的故障台词")
            && !export.contains("intentionally-uninstalled")
            && !export.contains("127.0.0.1")
            && !export.contains(&tone(1)[..100])
    );
    outputs.push(measure(
        Path::new(&log.recordings[0].path),
        0,
        auto,
        manual,
        cut,
    ));
    eprintln!(
        "Backup voice evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"missing_voice":true,
        "automatic_48k":auto,"manual_48k":manual,"takeover_48k":cut,"same_connections":true,"manual_interrupted":true,
        "failed_without_reload":true,"approval_required":true,"stale_refused":true,"memory_turns":0,"redacted":true,
        "cleared":true,"events":2,"outputs":outputs})
    );
}

fn launch(root: &Path, rate: orange_program::video::Rate) -> (Process, String, [Process; 2]) {
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let digest = asset.content_digest().unwrap().to_owned();
    let mut scene = Scene::new(1, "Studio".into());
    scene
        .add(Input::Avatar {
            digest: digest.clone(),
        })
        .unwrap();
    let rect = Rect {
        x: 360,
        y: 210,
        w: 270,
        h: 270,
    };
    scene.layers[0].landscape.bounds = rect;
    scene.layers[0].portrait.bounds = rect;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let sinks = [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":scene,"video":orange_program::video::Profile{rate,..Default::default()},"mix":{},"scene_host":{"asset":asset,"name":"Host","rundown":{"show_captions":true,
            "presenters":{(digest):{"voice":{"id":"intentionally-uninstalled-local-voice"}}}}},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Voice fallback","actor_key":"orange-duck"},
            "recording":{"directory":root,"canvas":"portrait","container":"mp4","segment_seconds":60}}),
        true,
    );
    (child, addr, sinks)
}

#[path = "compression.rs"]
mod compression;
