//! Drive the real native speech cursor and compare its cue receipts to
//! both decoded canvases. Only synthetic shows and local receivers are used.
use super::*;
use orange_program::gesture::{
    Action, Phase,
    script::{Outcome, Receipt},
};

fn control(addr: &str, key: &str, op: Value) {
    let s = admin(addr, json!({"command":"snapshot"}));
    let revision = s["rundown"]["revision"].as_u64().unwrap();
    let cmd = json!({"command":"script","session_id":ID,"revision":revision,"request_id":key,"operation":op});
    let result = admin(addr, cmd.clone());
    assert!(
        result["revision"].as_u64().is_some_and(|r| r > revision),
        "{result}"
    );
    assert_eq!(admin(addr, cmd)["revision"], result["revision"]);
}
fn mark(addr: &str, visit: u64, offset: u32) -> Value {
    wait(addr, |s| {
        assert_ne!(s["rundown"]["state"], "failed", "speech unavailable");
        let cue = &s["gesture_cue"];
        cue["visit"] == visit && cue["mark"]["at_ms"] == offset
    })
}

fn check(
    file: &Path,
    canvas: Canvas,
    origin: u64,
    actor: &Character,
    scene: Option<&Scene>,
    rate: Rate,
    events: &[Event],
) -> Value {
    let mut result = measure(file, canvas, origin, actor, scene, rate, events);
    let raw = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let samples = raw.as_chunks::<2>().0;
    let peaks: Vec<_> = events
        .iter()
        .map(|e| {
            let start = (e.sample_48k - origin * 48) as usize;
            let end = (e.end_48k.unwrap() - origin * 48) as usize;
            samples[start..end]
                .iter()
                .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                .max()
                .unwrap()
        })
        .collect();
    assert!(
        peaks.iter().filter(|&&n| n > 800).count() >= 2,
        "speech during gestures {peaks:?}"
    );
    result["speech_peaks"] = json!(peaks);
    result
}

fn run_sheet(studio: bool, rate: Rate) -> Value {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let asset = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let actor = asset.read().unwrap().load().unwrap();
    let mut scene = Scene::new(1, "Presenter".into());
    scene.background = [22, 44, 61];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let sheet = json!({"opening_gestures":[{"at_ms":0,"action":"blink"}],"show_captions":false,
        "items":[{"title":"private-timeline","kind":"product",
        "text":"欢迎来到宠物街。小橘猫正在花园里晒太阳，旁边有一只小狗在玩球。我们一起去看看它们吧。".repeat(2),
        "gestures":[{"at_ms":0,"action":"greet"},{"at_ms":521,"action":"stop"},
         {"at_ms":1130,"action":"blink"},{"at_ms":1641,"action":"stop"},
         {"at_ms":2301,"action":"greet"},{"at_ms":3015,"action":"stop"},
         {"at_ms":3421,"action":"greet"},{"at_ms":4241,"action":"greet"}]}]});
    let host = json!({"asset":asset,"name":"Host","opening":"大家早上好。","rundown":sheet});
    let mut cfg = json!({"video":Profile{rate,resolution:Resolution::P540,..Default::default()},
        "session":{"id":ID,"room_id":1,"revision":1,"title":"Script","actor_key":"orange-duck"},
        "recording":{"directory":dir,"container":"mp4","canvas":"landscape","clean":studio,"segment_seconds":60}});
    if studio {
        cfg["scene"] = json!(scene);
        cfg["scene_host"] = host;
    } else {
        cfg["native"] = host;
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let urls = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", urls[i]), dir, &format!("lane{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        dir,
        json!([
        {"id":"wide","server":urls[0],"stream_key":"test","canvas":"landscape"},
        {"id":"tall","server":urls[1],"stream_key":"test","canvas":"portrait"}]),
        cfg,
        studio,
    );
    let initial = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let begin = mark(&addr, 2, 0);
    assert_eq!(begin["gesture_cue"]["outcome"], "started");
    assert_eq!(begin["rundown"]["index"], 1);
    wait(&addr, |s| {
        s["rundown"]["position_ms"]
            .as_u64()
            .is_some_and(|n| n >= 700)
    });
    let revision = request(&addr, "greet");
    event(&addr, revision, "running");
    let skipped = mark(&addr, 2, 1641);
    assert_eq!(skipped["gesture_cue"]["outcome"], "manual_priority");
    assert_eq!(skipped["gesture"]["last"]["revision"], revision);
    let pre = mark(&addr, 2, 3421);
    assert_eq!(pre["gesture_cue"]["outcome"], "started");
    std::thread::sleep(Duration::from_millis(240));
    control(&addr, "pause", json!({"action":"pause"}));
    let held = wait(&addr, |s| {
        s["rundown"]["state"] == "paused" && s["gesture"]["last"]["phase"] == "cancelled"
    });
    let pos = held["rundown"]["cursor_samples"].as_u64().unwrap();
    assert!(pos < 4241 * 48);
    std::thread::sleep(Duration::from_millis(550));
    let stable = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(stable["rundown"]["cursor_samples"], pos);
    control(&addr, "resume", json!({"action":"resume"}));
    let resumed = wait(&addr, |s| {
        s["rundown"]["cursor_samples"]
            .as_u64()
            .is_some_and(|v| v > pos)
    });
    let final_mark = mark(&addr, 2, 4241);
    let last = final_mark["gesture_cue"]["gesture_revision"]
        .as_u64()
        .unwrap();
    event(&addr, last, "completed");
    std::thread::sleep(Duration::from_millis(220));
    control(&addr, "jump", json!({"action":"jump","index":1}));
    let done = mark(&addr, 3, 521);
    assert_eq!(done["gesture_cue"]["outcome"], "stopped");
    assert_eq!(initial["recording"]["run"], done["recording"]["run"]);
    std::thread::sleep(Duration::from_millis(180));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let mut profile = dir.join(crate::WORKER_PROFILE);
    if studio {
        profile.push("SceneStudio");
    }
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut bytes = vec![];
    orange_sessions::export(&profile, 1, ID, &mut bytes).unwrap();
    let log = std::str::from_utf8(&bytes).unwrap();
    let rows = log
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    let receipts: Vec<Receipt> = rows
        .iter()
        .filter_map(|v| v.get("gesture_cue").cloned())
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    let events: Vec<Event> = rows
        .iter()
        .filter_map(|v| v.get("presenter_gesture").cloned())
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    assert_eq!(receipts.len(), 11, "{receipts:?}");
    assert!(receipts.iter().all(|r| r.valid() && r.cycle == 1));
    assert_eq!(receipts[0].segment, None);
    assert_eq!(receipts[0].mark.action, Action::Blink);
    assert_eq!(receipts[0].outcome, Outcome::Started);
    let start = receipts[1].sample_48k;
    let step = rate.samples() as u64;
    let rounded = |ms: u32| (u64::from(ms) * 48).div_ceil(step) * step;
    for r in &receipts[1..8] {
        assert_eq!(r.segment, Some(1));
        assert_eq!(r.sample_48k, start + rounded(r.mark.at_ms));
    }
    let after = &resumed["rundown"];
    let resumed_origin =
        after["sample_48k"].as_u64().unwrap() + step - after["cursor_samples"].as_u64().unwrap();
    assert_eq!(receipts[8].sample_48k, resumed_origin + rounded(4241));
    assert!(resumed_origin - start >= 480 * 48);
    assert_eq!(
        receipts[10].sample_48k - receipts[9].sample_48k,
        rounded(521)
    );
    assert_eq!(receipts[9].visit, 3);
    assert_eq!(receipts[3].outcome, Outcome::ManualPriority);
    assert_eq!(receipts[4].outcome, Outcome::ManualPriority);
    assert_eq!(events.len(), 7, "{events:?}");
    let find = |i: usize| {
        *events
            .iter()
            .find(|e| Some(e.revision) == receipts[i].gesture_revision)
            .unwrap()
    };
    assert_eq!(find(7).phase, Phase::Cancelled);
    assert_eq!(find(8).phase, Phase::Completed);
    let checks = [find(1), find(5), find(7), find(8), find(9)];
    for event in &checks {
        assert!(event.valid() && event.rendered_48k.is_some());
    }
    let layers = studio.then_some(&scene);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let dest = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let d = dest(&initial);
        assert_eq!(d["connection"], dest(&done)["connection"]);
        outputs.push(check(
            &dir.join(format!("lane{i}.flv")),
            [Canvas::Landscape, Canvas::Portrait][i],
            d["source_origin_ms"].as_u64().unwrap(),
            &actor,
            layers,
            rate,
            &checks,
        ));
    }
    outputs.push(check(
        Path::new(&record.recordings[0].path),
        Canvas::Landscape,
        0,
        &actor,
        layers,
        rate,
        &checks,
    ));
    json!({"studio":studio,"fps":rate.fps(),"receipts":receipts,"events":events,"held_cursor":pos,
        "pause_shift_48k":resumed_origin-start,"connections_kept":true,"recording_sealed":true,"outputs":outputs})
}

#[test]
#[ignore = "local Mandarin voice, packaged native presenters, two local RTMP receivers and MP4"]
fn scripted_gestures_track_speech_pauses_overrides_and_reentry() {
    for (studio, rate) in [(true, Rate::Fps25), (false, Rate::Fps30)] {
        let evidence = run_sheet(studio, rate);
        eprintln!("Script gestures evidence {evidence}");
    }
}

#[test]
#[ignore = "local Mandarin voice, packaged GLB presenter and recording-only MP4"]
fn scripted_gestures_skip_unsupported_blink_and_play_the_opening_once() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let asset = Asset::Builtin {
        id: "copper-fox".into(),
    };
    let cfg = json!({
        "video":Profile{rate:Rate::Fps25,resolution:Resolution::P540,..Default::default()},
        "session":{"id":ID,"room_id":1,"revision":1,"title":"Opening","actor_key":"copper-fox"},
        "recording":{"directory":dir,"container":"mp4","canvas":"landscape","segment_seconds":60},
        "native":{"asset":asset,"name":"Host","opening":"欢迎来到宠物街，今天我们一起去看看小猫和小狗。",
            "rundown":{"looping":true,"opening_gestures":[
                {"at_ms":0,"action":"blink"},{"at_ms":451,"action":"greet"}
            ]}}
    });
    let (mut child, addr) = start_local(&worker(), dir, json!([]), cfg, false);
    let done = wait(&addr, |s| {
        assert_ne!(s["rundown"]["state"], "failed");
        s["rundown"]["state"] == "completed"
    });
    assert_eq!(done["gesture"]["last"]["phase"], "completed");
    assert!(done["gesture"]["last"]["rendered_48k"].is_u64());
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let profile = dir.join(crate::WORKER_PROFILE);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut bytes = vec![];
    orange_sessions::export(&profile, 1, ID, &mut bytes).unwrap();
    let cues: Vec<Receipt> = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter_map(|row| row.get("gesture_cue").cloned())
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    assert_eq!(cues.len(), 2);
    assert!(
        cues.iter()
            .all(|c| c.valid() && c.segment.is_none() && c.visit == 1 && c.cycle == 1)
    );
    assert_eq!(cues[0].outcome, Outcome::Unsupported);
    assert_eq!(cues[1].outcome, Outcome::Started);
    assert_eq!(cues[1].sample_48k - cues[0].sample_48k, 480 * 48);
    let raw = decode(
        Path::new(&record.recordings[0].path),
        &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"],
    );
    let peak = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 800);
    eprintln!(
        "Script opening evidence {}",
        json!({"receipts":cues,"action":done["gesture"]["last"],"speech_peak":peak,"recording_sealed":true})
    );
}
