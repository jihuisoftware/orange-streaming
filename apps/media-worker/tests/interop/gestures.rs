//! Compare decoded pictures to the affected pixels of two independent
//! reference poses. Keep the same worker and connection for every action.
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
#[path = "script_gestures.rs"]
mod script;
use orange_avatar::{Asset, Character, Pose};
use orange_program::{
    canvas::Canvas,
    gesture::Event,
    scene::{Compositor, Input, Scene},
    video::{Profile, Rate, Resolution},
};

fn request(addr: &str, action: &str) -> u64 {
    let s = admin(addr, json!({"command":"snapshot"}));
    let rev = s["gesture"]["revision"].as_u64().expect("gesture revision");
    let cmd = json!({"command":"presenter_gesture","session_id":ID,"host_revision":s["handoff"]["revision"].as_u64().unwrap_or(0),"edit":{"revision":rev,"action":action}});
    let reply = admin(addr, cmd.clone());
    assert_eq!(reply["gesture_revision"], rev + 1, "{reply}");
    assert!(admin(addr, cmd)["error"].is_string());
    rev + 1
}
fn event(addr: &str, rev: u64, phase: &str) -> Event {
    let s = wait(addr, |s| {
        let e = &s["gesture"]["last"];
        assert_ne!(e["phase"], "missed", "{e}");
        e["revision"] == rev && e["phase"] == phase && e["rendered_48k"].is_u64()
    });
    let e: Event = serde_json::from_value(s["gesture"]["last"].clone()).unwrap();
    assert!(e.valid());
    e
}

fn template(
    actor: &Character,
    scene: Option<&Scene>,
    canvas: Canvas,
    action: Event,
) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = match canvas {
        Canvas::Landscape => (320, 180),
        Canvas::Portrait => (180, 320),
    };
    let elapsed = action.duration_ms / 2;
    let pose = Pose {
        time_ms: action.sample_48k / 48 + u64::from(elapsed),
        ..Default::default()
    };
    let render = |pose| {
        let bytes = if let Some(scene) = scene {
            let mut comp = Compositor::prepare(scene, canvas, true).unwrap();
            let mut frames = Default::default();
            scene.place_host(&mut frames, actor.render_layer(pose, 480, 480).unwrap());
            let mut rgba = vec![0; w * h * 4];
            comp.render_frames(0, &mut rgba, &frames);
            rgba
        } else {
            actor
                .render(pose, w as u32, h as u32)
                .unwrap()
                .as_raw()
                .clone()
        };
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2]])
            .collect::<Vec<u8>>()
    };
    let greet = action.action == orange_program::gesture::Action::Greet;
    (
        render(pose),
        render(Pose {
            greeting: greet,
            blink: !greet,
            greeting_ms: elapsed,
            ..pose
        }),
    )
}

fn measure(
    file: &Path,
    canvas: Canvas,
    origin: u64,
    actor: &Character,
    scene: Option<&Scene>,
    rate: Rate,
    events: &[Event],
) -> Value {
    let size = match canvas {
        Canvas::Landscape => "320:180",
        Canvas::Portrait => "180:320",
    };
    let video = packets(file, "v");
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={size}:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<172800>().0;
    assert_eq!(frames.len(), video.len());
    let step = rate.samples() as u64;
    let stamps: Vec<_> = video
        .iter()
        .map(|p| (((seconds(p) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step)
        .collect();
    assert!(stamps.windows(2).all(|w| w[1] == w[0] + step));
    let mut results = vec![];
    for &action in events {
        let (neutral, posed) = template(actor, scene, canvas, action);
        let distance = |a: &[u8], b: &[u8]| {
            a.iter()
                .zip(b)
                .map(|(&x, &y)| u32::from(x.abs_diff(y)))
                .sum::<u32>()
        };
        let mask: Vec<_> = (0..neutral.len())
            .step_by(3)
            .filter(|&i| distance(&neutral[i..i + 3], &posed[i..i + 3]) > 100)
            .collect();
        assert!(
            mask.len() >= 4,
            "{canvas:?} {action:?} has no reference difference"
        );
        let score = |f: &[u8]| {
            let votes = mask
                .iter()
                .filter(|&&i| {
                    let p = &f[i..i + 3];
                    distance(p, &posed[i..i + 3]) < distance(p, &neutral[i..i + 3])
                })
                .count();
            100 * votes / mask.len()
        };
        let start = action.sample_48k;
        let end = action.end_48k.unwrap();
        let active = stamps
            .iter()
            .zip(frames)
            .filter(|(t, _)| (start..end).contains(t))
            .map(|(_, f)| score(f))
            .collect::<Vec<_>>();
        let peak = *active.iter().max().unwrap();
        let before = score(&frames[stamps.iter().rposition(|t| *t < start).unwrap()]);
        let after = score(&frames[stamps.iter().position(|t| *t >= end).unwrap()]);
        assert!(
            peak > 35 && peak > before + 12 && peak > after + 12,
            "canvas {canvas:?} {action:?} mask {} before {before} active {active:?} after {after}",
            mask.len()
        );
        results.push(json!({"action":action.action,"mask":mask.len(),"before":before,"peak":peak,"after":after,"frames":active.len()}));
    }
    let audio = packets(file, "a");
    assert!(
        audio.len() > 50
            && audio
                .windows(2)
                .all(|a| (0.019..0.024).contains(&(seconds(&a[1]) - seconds(&a[0]))))
    );
    json!({"canvas":canvas,"frames":frames.len(),"audio_packets":audio.len(),"actions":results})
}

fn trial(name: &str, full: bool, studio: bool, rate: Rate) -> Value {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let asset = Asset::Builtin { id: name.into() };
    let actor = asset.read().unwrap().load().unwrap();
    let controls = actor.gestures();
    assert!(controls.greet_ms > 0);
    let mut scene = Scene::new(1, "Presenter".into());
    scene.background = [11, 33, 60];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut cfg = json!({"video":Profile{rate,resolution:Resolution::P540,..Default::default()},
        "session":{"id":ID,"room_id":1,"revision":1,"title":"Actions","actor_key":name},
        "recording":{"canvas":"landscape","clean":!full,"container":"mp4","directory":dir,"segment_seconds":60}});
    if full {
        cfg["native"] = json!({"asset":asset,"name":"Host"});
    } else {
        cfg["scene"] = json!(scene);
        cfg["scene_host"] = json!({"asset":asset,"name":"Host","visual_only":studio});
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
        json!([{"id":"wide","server":urls[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":urls[1],"stream_key":"test","canvas":"portrait"}]),
        cfg,
        studio,
    );
    let initial = wait(&addr, |s| {
        s["gesture"]["revision"].is_number()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 440
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let pid = |s: &Value| {
        if full {
            s["programme"]["renderer_pid"].clone()
        } else {
            s["scene"]["renderer_pid"].clone()
        }
    };
    assert!(pid(&initial).is_u64());
    assert_eq!(initial["gesture"]["greet_ms"], controls.greet_ms);
    assert_eq!(initial["gesture"]["blink"], controls.blink);
    let mut bad = json!({"command":"presenter_gesture","session_id":"other","edit":{"revision":initial["gesture"]["revision"],"action":"greet"}});
    assert_eq!(admin(&addr, bad.clone())["error"], "stale session");
    bad["session_id"] = ID.into();
    bad["host_revision"] = 1.into();
    assert!(admin(&addr, bad.clone())["error"].is_string());
    if !controls.blink {
        bad["edit"]["action"] = "blink".into();
        bad["host_revision"] = 0.into();
        assert!(admin(&addr, bad)["error"].is_string());
    }
    let mut expected = vec![];
    let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
    for action in ["greet", "blink"] {
        if action == "blink" && !controls.blink {
            continue;
        }
        let rev = request(&addr, action);
        let e = event(&addr, rev, "completed");
        let distance = e.end_48k.unwrap() - e.sample_48k;
        let duration = u64::from(e.duration_ms) * 48;
        assert!((duration..duration + rate.samples() as u64).contains(&distance));
        expected.push(e);
        hold(200);
    }
    let normal = expected.len();
    let restart = request(&addr, "greet");
    event(&addr, restart, "running");
    hold(250);
    request(&addr, "stop");
    let stopped = event(&addr, restart, "stopped");
    assert!(stopped.end_48k.unwrap() - stopped.sample_48k < u64::from(stopped.duration_ms) * 48);
    expected.push(stopped);
    hold(200);
    let active = request(&addr, "greet");
    event(&addr, active, "running");
    let cover = super::standby::switch(&addr, 0, true, if full { None } else { Some(0) });
    assert!(cover["gesture"].is_null());
    let before = admin(
        &addr,
        json!({"command":"presenter_gesture","session_id":ID,"edit":{"action":"blink","revision":active}}),
    );
    assert!(before["error"].is_string());
    super::standby::switch(&addr, 1, false, if full { None } else { Some(0) });
    let done = wait(&addr, |s| s["gesture"]["last"]["phase"] == "cancelled");
    assert_eq!(pid(&initial), pid(&done));
    let cancelled: Event = serde_json::from_value(done["gesture"]["last"].clone()).unwrap();
    assert_eq!(cancelled.revision, active);
    let resumed = request(&addr, "greet");
    event(&addr, resumed, "running");
    hold(140);
    request(&addr, "stop");
    let resumed_event = event(&addr, resumed, "stopped");
    expected.push(cancelled);
    expected.push(resumed_event);
    hold(200);
    let unfinished = request(&addr, "greet");
    event(&addr, unfinished, "running");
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
    assert!(record.recordings[0].complete);
    let mut log = vec![];
    orange_sessions::export(&profile, 1, ID, &mut log).unwrap();
    let events: Vec<Event> = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            row.get("presenter_gesture")
                .map(|v| serde_json::from_value(v.clone()).unwrap())
        })
        .collect();
    assert_eq!(events.len(), expected.len() + 1);
    assert_eq!(&events[..expected.len()], &expected);
    let last = events.last().unwrap();
    assert_eq!(last.revision, unfinished);
    assert_eq!(last.phase, orange_program::gesture::Phase::Cancelled);
    assert!(last.rendered_48k.is_some());
    let layers = (!full).then_some(&scene);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let target = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let d = target(&initial);
        assert_eq!(d["connection"], target(&done)["connection"]);
        outputs.push(measure(
            &dir.join(format!("lane{i}.flv")),
            [Canvas::Landscape, Canvas::Portrait][i],
            d["source_origin_ms"].as_u64().unwrap(),
            &actor,
            layers,
            rate,
            &events[..normal],
        ));
    }
    outputs.push(measure(
        Path::new(&record.recordings[0].path),
        Canvas::Landscape,
        0,
        &actor,
        layers,
        rate,
        &events[..normal],
    ));
    json!({"asset":name,"studio":studio,"full_screen":full,"fps":rate.fps(),"events":events,"outputs":outputs,"same_renderer":true,"same_connections":true,"clean_recording":!full,"caps":controls})
}

#[test]
#[ignore = "packaged avatar and media workers, FFmpeg loopback receivers and local recording"]
fn presenter_gestures_in_layered_and_full_screen_programmes() {
    for (name, full, studio, rate) in [
        ("orange-duck", false, true, Rate::Fps25),
        ("copper-fox", false, false, Rate::Fps30),
        ("studio-fox", false, true, Rate::Fps25),
        ("seed-san", false, true, Rate::Fps30),
        ("orange-duck", true, false, Rate::Fps25),
    ] {
        let evidence = trial(name, full, studio, rate);
        eprintln!("Gesture evidence {evidence}");
    }
}
