//! Compare the edit receipts to actual decoded frames. Use glyph extent
//! and a gray plate on black, independent of the production compositor.
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    scene::{
        Input, Rect, Scene,
        live_text::{Action, Event},
        ticker::Ticker,
    },
    video::{Profile, Rate},
};

fn scene() -> Scene {
    let mut s = Scene::new(2, "Live title".into());
    s.background = [0; 3];
    for (text, size) in [("I", 76), ("播", 54)] {
        s.add(Input::Text {
            text: text.into(),
            size,
            rgb: [255; 3],
        })
        .unwrap();
    }
    s.layers[0].landscape.bounds = Rect {
        x: 50,
        y: 100,
        w: 900,
        h: 220,
    };
    s.layers[0].portrait = s.layers[0].landscape;
    let l = &mut s.layers[1];
    l.landscape.bounds = Rect {
        x: 100,
        y: 600,
        w: 200,
        h: 150,
    };
    l.portrait.bounds = Rect {
        x: 100,
        y: 600,
        w: 400,
        h: 110,
    };
    l.ticker = Some(Ticker {
        speed: 360,
        repeat: false,
        from_edge: true,
        background: Some([60; 3]),
        ..Default::default()
    });
    s
}

fn edit(revision: u64, layer: u32, action: Action, text: Option<&str>) -> Value {
    json!({"command":"scene_text","session_id":ID,"edit":{
        "target":{"version":1,"gate":0,"revision":revision,"layer":layer},"action":action,"text":text
    }})
}

fn send(addr: &str, revision: u64, layer: u32, action: Action, text: Option<&str>) -> u64 {
    let cmd = edit(revision, layer, action, text);
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["text_revision"], revision + 1, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "scene text changed");
    let s = wait(addr, |s| {
        s["scene"]["texts"]["pending"] == false && s["scene"]["texts"]["revision"] == revision + 1
    });
    let raw = s.to_string();
    assert!(!raw.contains("WWWW") && !raw.contains("新公告"));
    let event = &s["scene"]["texts"]["last"];
    assert_eq!(event["applied"], true);
    assert_eq!(event["action"], json!(action));
    assert_eq!(event["layer"], layer);
    assert_eq!(s["scene"]["version"], 1);
    assert_eq!(s["scene"]["media_revision"], 0);
    event["sample_48k"].as_u64().unwrap()
}

fn measure(file: &Path, origin: u64, portrait: bool, rate: Rate, times: &[u64; 10]) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let video = packets(file, "v");
    let raw = decode(
        file,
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
    assert_eq!(video.len() * w * h, raw.len());
    let extent = |region: &[u8]| {
        let mut left = w;
        let mut right = 0;
        for (i, v) in region.iter().enumerate() {
            if *v > 148 {
                left = left.min(i % w);
                right = right.max(1 + i % w);
            }
        }
        right.saturating_sub(left)
    };
    let step = rate.samples() as u64;
    let mut previous = None;
    let mut counts = [0; 11];
    let mut revealed = [0; 4];
    let mut travelled = [0usize; 2];
    for (packet, image) in video.iter().zip(raw.chunks_exact(w * h)) {
        let sample =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(sample, last + step)
        }
        previous = Some(sample);
        let stage = times.partition_point(|t| *t <= sample);
        counts[stage] += 1;
        let (top, bottom) = image.split_at(w * h / 2);
        let title = extent(top);
        match stage {
            0 | 3 | 9 => assert_eq!(title, 0, "hidden title at {sample} in stage {stage}"),
            2 | 4 => assert!(title > 60, "replacement width {title} at {sample}"),
            _ => assert!(
                (1..=10).contains(&title),
                "original width {title} at {sample}"
            ),
        }
        let peak = *bottom.iter().max().unwrap();
        let pass = match stage {
            1..=5 => Some((0, times[0])),
            6 => Some((1, times[5])),
            8 => Some((2, times[7])),
            10 => Some((3, times[9])),
            _ => None,
        };
        if let Some((index, start)) = pass {
            let age = (sample - start) / 48;
            if age < 650 {
                assert!(peak > 42, "missing plate in stage {stage} at {age}");
            }
            if (185..540).contains(&age) {
                let n = extent(bottom);
                assert!(n > 4, "missing text at {age} in {stage}");
                revealed[index] += 1;
                let kind = usize::from(index == 2);
                travelled[kind] = travelled[kind].max(n);
            }
            if age >= 1150 && index == 0 {
                assert!(peak < 22, "expired ticker visible");
            }
        } else {
            assert!(peak < 22, "hidden ticker in stage {stage} at {sample}");
        }
    }
    assert!(counts[1..].iter().all(|n| *n >= 4), "{counts:?}");
    assert!(revealed.iter().all(|n| *n >= 5), "{revealed:?}");
    assert!(travelled[1] > 2 * travelled[0], "{travelled:?}");
    json!({"portrait":portrait,"frames":video.len(),"stage_counts":counts,"visible_samples":revealed,"ticker_widths_px":travelled})
}

#[test]
#[ignore = "local classic room worker, FFmpeg and disposable MP4"]
fn classic_live_text_keeps_media_and_countdown_running() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut source = scene();
    source
        .add(Input::Media {
            clip: super::transitions::clip(root, 660),
        })
        .unwrap();
    source
        .add(Input::Timer {
            timer: Default::default(),
        })
        .unwrap();
    let cfg = json!({"scene":source,"session":{"id":ID,"room_id":1,"revision":1,"title":"Classic","actor_key":""},
        "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}});
    let (mut child, addr) = start_local(&worker(), root, json!([]), cfg, false);
    let position = |s: &Value| s["scene"]["media"][0]["position"].as_u64().unwrap_or(0);
    let initial = wait(&addr, |s| position(s) > 48000);
    let mut cmd = edit(0, 1, Action::Replace, Some("临时更正"));
    cmd["edit"]["target"]["version"] = 0.into();
    let mut stale = cmd.clone();
    stale["session_id"] = "another".into();
    assert_eq!(admin(&addr, stale)["error"], "stale session");
    assert_eq!(admin(&addr, cmd)["text_revision"], 1);
    let after = wait(&addr, |s| s["scene"]["texts"]["last"]["applied"] == true);
    let final_state = wait(&addr, |s| position(s) > position(&after) + 24000);
    let mut samples = vec![];
    let mut remaining = vec![];
    for state in [&initial, &after, &final_state] {
        let scene = &state["scene"];
        assert_eq!(scene["version"], 0);
        assert_eq!(scene["media_revision"], 0);
        assert_eq!(scene["timers"]["revision"], 0);
        samples.push((position(state), scene["media_sample"].as_u64().unwrap()));
        remaining.push(scene["countdowns"][0]["remaining_ms"].as_u64().unwrap());
    }
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    for pair in samples.windows(2) {
        assert!(pair[1].0 > pair[0].0);
        assert_eq!(pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
    }
    assert!(remaining.windows(2).all(|v| v[0] > v[1]));
    let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert!(record.recordings[0].complete);
    assert_eq!(
        record.events.iter().filter(|e| e.2 == "scene_text").count(),
        1
    );
    eprintln!(
        "Classic text evidence {}",
        json!({"media_position_and_sample":samples,"remaining_ms":remaining,"sealed":true,"wrong_session_rejected":true})
    );
}

fn exercise(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Edits","actor_key":""},
            "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}}),
        true,
    );
    let first = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|list| list.len() == 2 && list.iter().all(|t| t["state"] == "sending"))
    });
    let take = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":scene()});
    assert_eq!(admin(&addr, take.clone())["accepted"], 1);
    let visit = |version: u64| {
        wait(&addr, |s| s["scene"]["version"] == version)["scene"]["sample_48k"]
            .as_u64()
            .unwrap()
    };
    let start = visit(1);
    let invalid = edit(0, 1, Action::Replace, Some("a\nb\nc\nd\ne"));
    assert_eq!(admin(&addr, invalid)["error"], "invalid scene text");
    let mut stale = edit(0, 1, Action::Hide, None);
    stale["edit"]["target"]["gate"] = 1.into();
    assert!(admin(&addr, stale)["error"].is_string());
    let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
    hold(450);
    let replace = send(&addr, 0, 1, Action::Replace, Some("WWWWWWWW"));
    assert_eq!(admin(&addr, take)["accepted"], 1);
    hold(300);
    let hide = send(&addr, 1, 1, Action::Hide, None);
    hold(300);
    let show = send(&addr, 2, 1, Action::Show, None);
    hold(300);
    let restore = send(&addr, 3, 1, Action::Restore, None);
    hold(300);
    wait(&addr, |s| {
        s["scene"]["texts"]["items"][1]["finished"] == json!([true, true])
    });
    let slot = "c".repeat(32);
    let preload = json!({"command":"preload_scene","session_id":ID,"expected":1,"scene":blank,"slot":slot,"gate":0,"captures":{}});
    assert_eq!(admin(&addr, preload)["preloaded"], slot);
    let replay = send(&addr, 4, 2, Action::Show, None);
    hold(560);
    let hide_scroll = send(&addr, 5, 2, Action::Hide, None);
    hold(290);
    let change_scroll = send(&addr, 6, 2, Action::Replace, Some("新公告"));
    hold(620);
    let back = json!({"command":"take_scene","session_id":ID,"expected":1,"scene":blank,"preload":slot,"captures":{}});
    assert_eq!(admin(&addr, back)["accepted"], 2);
    let cut = visit(2);
    hold(300);
    let again = json!({"command":"take_scene","session_id":ID,"expected":2,"scene":scene()});
    assert_eq!(admin(&addr, again)["accepted"], 3);
    let restart = visit(3);
    assert_eq!(
        admin(&addr, edit(0, 2, Action::Hide, None))["error"],
        "scene text changed"
    );
    hold(650);
    let done = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(done["scene"]["texts"]["revision"], 0);
    assert_eq!(done["scene"]["texts"]["items"][1]["custom"], false);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let times = [
        start,
        replace,
        hide,
        show,
        restore,
        replay,
        hide_scroll,
        change_scroll,
        cut,
        restart,
    ];
    let mut log = vec![];
    orange_sessions::export(&profile, 1, ID, &mut log).unwrap();
    let export = std::str::from_utf8(&log).unwrap();
    assert!(!export.contains("WWWW") && !export.contains("新公告"));
    let events = export
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .unwrap()
                .get("scene_text")
                .map(|v| serde_json::from_value::<Event>(v.clone()).unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 7);
    for (i, e) in events.iter().enumerate() {
        assert!(e.applied && e.valid() && e.version == 1 && e.revision == i as u64 + 1);
        assert_eq!(e.sample_48k, times[i + 1]);
    }
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut receivers = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let destination = |v: &Value| {
            v["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let initial = destination(&first);
        assert_eq!(initial["connection"], destination(&done)["connection"]);
        receivers.push(measure(
            &root.join(format!("out{i}.flv")),
            initial["source_origin_ms"].as_u64().unwrap(),
            i == 1,
            rate,
            &times,
        ));
    }
    let recording = measure(
        Path::new(&record.recordings[0].path),
        0,
        false,
        rate,
        &times,
    );
    json!({"fps":rate.fps(),"times_48k":times,"same_connections":true,"redacted":true,
        "receipts":events.len(),"rejected_stale_requests":true,"preload_preserved":true,
        "receivers":receivers,"recording":recording})
}

#[test]
#[ignore = "packaged native worker, two local RTMP receivers and FFmpeg"]
fn live_text_replacement_hide_restore_and_replay_are_frame_exact() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = exercise(rate);
        eprintln!("Text evidence {report}");
    }
}
