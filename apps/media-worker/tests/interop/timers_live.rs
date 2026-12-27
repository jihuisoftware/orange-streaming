//! Exercise timer transport on the actual native output clock. No remote
//! services, device capture, model or production user profile is used.
use super::*;
use orange_program::scene::timer::live::{Action, Event as TimerEvent};

fn command(s: &Value, action: Action) -> Value {
    let scene = &s["scene"];
    let timers = &scene["timers"];
    json!({"command":"scene_timer","session_id":ID,"edit":{"version":scene["version"],
        "gate":s["standby"]["revision"],"layer":1,"revision":timers["revision"],
        "link":timers["items"][0]["link"],"action":action}})
}

fn edit(addr: &str, s: &Value, action: Action) -> Value {
    let cmd = command(s, action);
    let rev = cmd["edit"]["revision"].as_u64().unwrap() + 1;
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["timer_revision"], rev, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "scene timer changed");
    let updated = wait(addr, |r| {
        r["scene"]["timers"]["pending"] == false && r["scene"]["timers"]["revision"] == rev
    });
    assert_eq!(updated["scene"]["timers"]["cancelled"], false);
    updated
}

struct Trace {
    start: u64,
    set: u64,
    resume: u64,
    pause: u64,
    release: u64,
    cut: u64,
    last: u64,
    freeze: u64,
    unfreeze: u64,
    stop: u64,
}

fn verify_file(path: &Path, origin: u64, rate: Rate, portrait: bool, trace: &Trace) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let video = packets(path, "v");
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(raw.len(), video.len() * w * h);
    let step = rate.samples() as u64;
    let mut reference = None;
    let mut previous = None;
    let mut max_error = 0f64;
    let mut held = [0, 0];
    let mut checked = 0;
    for (p, pixels) in video.iter().zip(raw.chunks_exact(w * h)) {
        let t = (((seconds(p) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(t, last + step);
        }
        previous = Some(t);
        if t < trace.start {
            continue;
        }
        if (trace.cut..trace.last).contains(&t) {
            assert!(pixels.iter().all(|v| *v < 25), "nonblank at {t}");
            continue;
        }
        let expected = if t < trace.set {
            1.0
        } else if t < trace.last {
            let played =
                t.min(trace.pause).saturating_sub(trace.resume) + t.saturating_sub(trace.release);
            if (trace.pause..trace.release).contains(&t) {
                held[0] += 1;
            }
            (3 - played / 48000) as f64 / 6.
        } else {
            let played = t.min(trace.freeze) - trace.last + t.saturating_sub(trace.unfreeze);
            if (trace.freeze..trace.unfreeze).contains(&t) {
                held[1] += 1;
            }
            (2 - played / 48000) as f64 / 2.
        };
        let width = pixels
            .chunks_exact(w)
            .rev()
            .find_map(|row| {
                let n = row.iter().filter(|v| **v > 150).count();
                (n >= 5).then_some(n)
            })
            .unwrap();
        let full = *reference.get_or_insert(width);
        assert!(full > 40);
        let error = (width as f64 / full as f64 - expected).abs();
        assert!(
            error < 0.055,
            "bar at {t} got {width}/{full} expected {expected}"
        );
        max_error = max_error.max(error);
        checked += 1;
    }
    assert_eq!(previous, Some(trace.stop - step));
    assert!(held.iter().all(|n| *n >= rate.fps() * 2));
    json!({"portrait":portrait,"decoded":video.len(),"checked":checked,"held":held,"max_fraction_error":max_error,"last_sample":previous})
}

#[test]
#[ignore = "local classic room worker with isolated MP4 recording"]
fn classic_room_controls_a_timer_without_studio_mode() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cfg = json!({"scene":countdown(1,30),"session":{"id":ID,"room_id":1,"revision":1,"title":"Classic","actor_key":""},
        "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}});
    let (mut child, addr) = start_local(&worker(), root, json!([]), cfg, false);
    let initial = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
    });
    let held = edit(&addr, &initial, Action::Pause);
    let adjusted = edit(&addr, &held, Action::Set { seconds: 15 });
    assert_eq!(adjusted["scene"]["countdowns"][0]["remaining_ms"], 15_000);
    let resumed = edit(&addr, &adjusted, Action::Resume);
    assert_eq!(resumed["scene"]["timers"]["items"][0]["paused"], false);
    wait(&addr, |s| {
        s["scene"]["countdowns"][0]["remaining_ms"]
            .as_u64()
            .is_some_and(|n| n < 14_500)
    });
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(
        record
            .events
            .iter()
            .filter(|e| e.2 == "scene_timer")
            .count(),
        3
    );
    assert!(record.recordings[0].complete);
    eprintln!(
        "Classic timer evidence {}",
        json!({"edits":3,"set_remaining_ms":15000,"recording_sealed":true})
    );
}

fn verify(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let mut scene = countdown(2, 6);
    // Keep both bars white, so their length can be checked in grayscale.
    if let Input::Timer { timer } = &mut scene.layers[0].input {
        timer.warning_seconds = 0;
        timer.finish = orange_program::scene::timer::Finish::Message {
            text: "private-timer".into(),
        };
    }
    scene
        .add(Input::Timer {
            timer: Timer {
                countdown: None,
                size: 60,
                ..Default::default()
            },
        })
        .unwrap();
    scene.layers[1].landscape.bounds.y = 50;
    scene.layers[1].landscape.bounds.h = 150;
    scene.layers[1].portrait = scene.layers[1].landscape;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([
        {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
        {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Timers","actor_key":""},
            "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}}),
        true,
    );
    let initial = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|items| items.len() == 2 && items.iter().all(|t| t["state"] == "sending"))
    });

    let take = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":scene});
    assert_eq!(admin(&addr, take)["accepted"], 1);
    let current = wait(&addr, |s| s["scene"]["version"] == 1);
    let start = current["scene"]["sample_48k"].as_u64().unwrap();
    let mut stale = command(&current, Action::Pause);
    stale["session_id"] = "0".repeat(32).into();
    assert_eq!(admin(&addr, stale)["error"], "stale session");
    let mut wrong = command(&current, Action::Pause);
    wrong["edit"]["gate"] = 1.into();
    assert_eq!(admin(&addr, wrong)["error"], "scene timer changed");
    for n in [0, 7] {
        assert!(admin(&addr, command(&current, Action::Set { seconds: n }))["error"].is_string());
    }
    let frozen = edit(&addr, &current, Action::Pause);
    let reset = edit(&addr, &frozen, Action::Restart);
    assert_eq!(reset["scene"]["timers"]["items"][0]["paused"], true);
    let adjusted = edit(&addr, &reset, Action::Set { seconds: 3 });
    assert_eq!(adjusted["scene"]["countdowns"][0]["remaining_ms"], 3000);
    let slot = "e".repeat(32);
    let preload = json!({"command":"preload_scene","session_id":ID,"expected":1,"gate":0,"scene":blank,"slot":slot,"captures":{}});
    assert_eq!(admin(&addr, preload)["preloaded"], slot);
    let mut arm = json!({"command":"arm_scene","session_id":ID,"slot":slot,"scene":blank,"captures":{},
        "plan":{"expected":1,"prior":0,"gate":0,"trigger":{"kind":"countdown","layer":1,"seconds":6},
            "transition":{"effect":"cut","duration_ms":0}}});
    assert_eq!(
        admin(&addr, arm.clone())["error"],
        "automatic countdown changed"
    );
    arm["plan"]["trigger"]["timer_revision"] = 3.into();
    let ack = admin(&addr, arm);
    assert_eq!(ack["armed"], 1, "{ack}");
    let armed = wait(&addr, |s| s["scene"]["automatic"]["timer_paused"] == true);
    assert!(admin(&addr, command(&adjusted, Action::Resume))["error"].is_string());
    assert!(admin(&addr, command(&armed, Action::Set { seconds: 1 }))["error"].is_string());
    edit(&addr, &armed, Action::Resume);
    let running = wait(&addr, |s| {
        s["scene"]["automatic"]["remaining_ms"]
            .as_u64()
            .is_some_and(|n| n < 1820)
    });
    let pause = edit(&addr, &running, Action::Pause);
    let left = &pause["scene"]["automatic"]["remaining_ms"];
    std::thread::sleep(Duration::from_millis(2160));
    let held = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(held["scene"]["version"], 1);
    assert_eq!(held["scene"]["automatic"]["remaining_ms"], *left);
    let count = |s: &Value| {
        s["scene"]["timers"]["items"][1]["reading"]
            .as_u64()
            .unwrap()
    };
    assert!(count(&held) >= count(&pause) + 2);
    edit(&addr, &held, Action::Resume);
    let done = wait(&addr, |s| s["scene"]["version"] == 2);
    let cut = done["scene"]["sample_48k"].as_u64().unwrap();
    assert!(
        done["scene"]["timers"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(admin(&addr, command(&held, Action::Resume))["error"].is_string());
    std::thread::sleep(Duration::from_millis(220));

    let mut last = countdown(3, 2);
    if let Input::Timer { timer } = &mut last.layers[0].input {
        timer.warning_seconds = 0;
    }
    let hold = json!({"kind":"countdown","layer":1,"seconds":2});
    let request = json!({"command":"start_playlist","session_id":ID,"playlist":{"expected":2,
        "gate":0,"prior":0,"automatic":1,"rounds":1,"finish_after":hold,
        "items":[{"scene":last,"captures":{},"transition":{"effect":"cut","duration_ms":0},"hold":hold}]}});
    assert_eq!(admin(&addr, request)["playlist_run"], 1);
    let last = wait(&addr, |s| {
        s["scene"]["playlist"]["final_hold"] == true
            && s["scene"]["playlist"]["remaining_ms"]
                .as_u64()
                .is_some_and(|m| m < 1600)
    });
    assert_eq!(last["scene"]["timers"]["revision"], 0);
    assert!(admin(&addr, command(&last, Action::Restart))["error"].is_string());
    let frozen = edit(&addr, &last, Action::Pause);
    std::thread::sleep(Duration::from_millis(2160));
    let held = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(held["scene"]["playlist"]["timer_paused"], true);
    assert_eq!(
        frozen["scene"]["playlist"]["remaining_ms"],
        held["scene"]["playlist"]["remaining_ms"]
    );
    for (a, b) in initial["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .zip(held["destinations"].as_array().unwrap())
    {
        assert_eq!(a["connection"], b["connection"]);
        assert_eq!(b["state"], "sending");
    }
    edit(&addr, &held, Action::Resume);
    wait_exit(&mut child);
    let mut bytes = vec![];
    orange_sessions::export(&profile, 1, ID, &mut bytes).unwrap();
    let exported = std::str::from_utf8(&bytes).unwrap();
    assert!(!exported.contains("private-timer"));
    let rows = exported
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    let events: Vec<TimerEvent> = rows
        .iter()
        .filter_map(|r| r.get("scene_timer"))
        .map(|v| serde_json::from_value(v.clone()).unwrap())
        .collect();
    assert_eq!(events.len(), 8, "{events:?}");
    assert!(events.iter().all(|e| e.applied && e.valid()));
    let stop = rows
        .iter()
        .find(|v| v["playlist"]["phase"] == "stopping")
        .unwrap()["playlist"]["sample_48k"]
        .as_u64()
        .unwrap();
    let trace = Trace {
        start,
        set: events[2].sample_48k,
        resume: events[3].sample_48k,
        pause: events[4].sample_48k,
        release: events[5].sample_48k,
        cut,
        last: last["scene"]["sample_48k"].as_u64().unwrap(),
        freeze: events[6].sample_48k,
        unfreeze: events[7].sample_48k,
        stop,
    };
    assert_eq!(cut, trace.resume + 3 * 48000 + trace.release - trace.pause);
    assert_eq!(stop, trace.last + 2 * 48000 + trace.unfreeze - trace.freeze);
    assert_eq!(
        orange_sessions::end_reason(&profile, ID).unwrap().unwrap(),
        "playlist_stop"
    );
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(record.recordings[0].complete);
    let mut receivers = vec![];
    for (i, process) in sinks.iter_mut().enumerate() {
        wait_exit(process);
        let target = initial["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["destination"] == ["wide", "tall"][i])
            .unwrap();
        receivers.push(verify_file(
            &root.join(format!("out{i}.flv")),
            target["source_origin_ms"].as_u64().unwrap(),
            rate,
            i == 1,
            &trace,
        ));
    }
    let recording = verify_file(
        Path::new(&record.recordings[0].path),
        0,
        rate,
        false,
        &trace,
    );
    json!({"fps":rate.fps(),"start":trace.start,"cut":cut,"last":trace.last,"stop":stop,
        "other_timer_advanced":true,"stale_edits_rejected":true,"linked_positions_locked":true,"same_connections":true,
        "redacted":true,"events":events,"receivers":receivers,"recording":recording})
}

#[test]
#[ignore = "native worker, disposable studio, two loopback receivers and FFmpeg"]
fn independent_clocks_freeze_the_linked_take_and_final_stop() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let result = verify(rate);
        eprintln!("Live timer evidence {result}");
    }
}
