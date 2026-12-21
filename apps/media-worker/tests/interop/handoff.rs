use super::*;

fn snapshot(addr: &str) -> Value {
    admin(addr, json!({"command":"snapshot"}))
}

fn until(addr: &str, check: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(25);
    loop {
        let s = snapshot(addr);
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        assert_ne!(s["rundown"]["state"], "failed", "{s}");
        assert_ne!(s["cue"]["state"], "failed", "{s}");
        if check(&s) {
            return s;
        }
        assert!(Instant::now() < end, "{s}");
        std::thread::sleep(Duration::from_millis(12));
    }
}
fn change(addr: &str, expected: u64, human: bool) -> Value {
    let cmd = json!({"command":"set_handoff","expected":expected,"human":human});
    let first = command(addr, cmd.clone());
    assert_eq!(first["revision"], expected + 1);
    assert_eq!(first, command(addr, cmd));
    let state = until(addr, |s| {
        s["handoff"]["pending"] == false && s["handoff"]["revision"] == expected + 1
    });
    assert_eq!(state["handoff"]["human"], human);
    assert!(stamp(&state).is_multiple_of(1920));
    assert!(state["mix"]["microphone"].is_null() && state["mix"]["system"].is_null());
    state
}
fn stamp(s: &Value) -> u64 {
    s["handoff"]["sample_48k"].as_u64().unwrap()
}
fn cursor(s: &Value) -> u64 {
    s["rundown"]["cursor_samples"].as_u64().unwrap()
}

#[derive(Clone, Copy, serde::Serialize)]
struct Trial {
    request_sample: u64,
    applied_sample: u64,
    server_ms: u64,
    controller_ms: u64,
}

fn p95(mut values: Vec<u64>) -> u64 {
    assert_eq!(values.len(), 30);
    values.sort_unstable();
    values[28]
}

fn measure_tail(path: &Path, origin_ms: u64, trials: &[Trial]) -> Value {
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let first = origin_ms * 48 + (seconds(&packets(path, "a")[0]) * 48000.).round() as u64;
    let video = packets(path, "v");
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    let mut tails = vec![];
    let mut music = vec![];
    for t in trials {
        // Compare in programme time, including AAC priming. The reference is
        // the last observed mixer frame before issuing the command, not the
        // receiver's wall clock or the playback latency of an external CDN.
        let request = t.request_sample - first;
        let applied = t.applied_sample - first;
        assert!(audio_levels(&pcm, request - 14400, 14400).1 > 200.);
        let mut tail = 0;
        let mut offset = request;
        while offset + 480 <= applied + 14400 {
            let (bed, residual) = audio_levels(&pcm, offset, 480);
            if residual > 200. {
                tail = offset + 480 - request;
            }
            if offset >= applied + 4800 {
                assert!(
                    residual < 100.,
                    "speech returned at {offset}, rms={residual}"
                );
                assert!(
                    (1150.0..1700.0).contains(&bed),
                    "lost music at {offset}: {bed}"
                );
                music.push(bed);
            }
            offset += 480;
        }
        tails.push(tail / 48);
    }
    let p = p95(tails.clone());
    json!({"frames":video.len(),"origin_ms":origin_ms,"tail_ms":tails,"tail_p95_ms":p,
        "tail_max_ms":tails.iter().max(),"tone_windows":music.len(),
        "tone_min":music.iter().copied().fold(f64::MAX,f64::min),
        "tone_max":music.iter().copied().fold(0.,f64::max)})
}

#[test]
#[ignore = "requires a preinstalled local Ollama model, Mandarin voice and FFmpeg"]
fn local_model_handoff_cancels_review_and_streaming_answers() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").expect("set ORANGE_TEST_NATIVE_MODEL");
    let mut dialogue = orange_dialogue::Dialogue::open().unwrap();
    dialogue.warm(&model);
    let end = Instant::now() + Duration::from_secs(190);
    loop {
        match dialogue.poll() {
            Some(orange_dialogue::Reply::Warmed(_)) => break,
            Some(orange_dialogue::Reply::Error(e)) => panic!("model warmup: {e}"),
            None => std::thread::sleep(Duration::from_millis(40)),
            _ => panic!("unexpected warmup response"),
        }
        assert!(Instant::now() < end);
    }
    let proof = evidence("model-handoff");
    for review in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join(crate::WORKER_PROFILE);
        let actor = Asset::Builtin {
            id: "orange-duck".into(),
        };
        let mut scene = scene_for(&actor, 1);
        let mut bed = super::super::media::generate(&ImageStore::new(&profile), dir.path(), "wav");
        bed.repeat = true;
        bed.audio.percent = 25;
        scene.add(Input::Media { clip: bed }).unwrap();
        let (mut worker, addr) = start_executable(
            &executable(),
            dir.path(),
            json!([]),
            json!({
                "session":{"id":ID,"room_id":1,"revision":1,"title":"现场问答交接","actor_key":"orange-duck"},
                "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":120},
                "scene":scene,"mix":{},"scene_host":{"asset":actor,"name":"小橙",
                    "rundown":{"show_captions":true,"review_answers":review,"materials":{"cards":[{
                        "approved":true,"code":"demo","title":"试播杯","kind":"product",
                        "facts":"试播杯是橙色的，杯身带有一颗星星，容量为三百毫升，杯盖有提手。"}]}}}
            }),
        );
        until(&addr, |s| {
            s["scene"]["renderer_pid"].is_number()
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
        });
        let ask = |n| {
            command(&addr,json!({"command":"ask","request_id":format!("demo-{n}"),"model":model,
            "host_revision":n,"question":"请用三句中文介绍试播杯，说明颜色、图案、容量和杯盖的特点。"}))["generation"].as_u64().unwrap()
        };
        let first = ask(0);
        if review {
            let ready = until(&addr, |s| s["cue"]["state"] == "awaiting_review");
            assert!(ready["cue"]["draft"].as_str().unwrap().contains("橙"));
            assert!(ready["cue"]["start_sample_48k"].is_null());
        }
        let controlled = change(&addr, 0, true);
        assert!(controlled["cue"]["draft"].is_null());
        assert_eq!(controlled["cue"]["state"], "cancelled");
        std::thread::sleep(Duration::from_millis(750));
        change(&addr, 1, false);
        reject(
            &addr,
            json!({"command":"review","generation":first,"host_revision":2,"text":"不应播出"}),
            "stale answer",
        );
        let start = Instant::now();
        let second = ask(2);
        let mut approved = None;
        if review {
            let ready = until(&addr, |s| s["cue"]["state"] == "awaiting_review");
            let answer = ready["cue"]["draft"].as_str().unwrap();
            assert!(answer.contains("橙"), "{answer}");
            approved = Some(answer.to_owned());
            command(
                &addr,
                json!({"command":"review","generation":second,"host_revision":2,"text":answer}),
            );
        }
        let speaking = until(&addr, |s| {
            s["cue"]["generation"] == second && s["cue"]["state"] == "speaking"
        });
        let response_ms = start.elapsed().as_millis();
        let from = speaking["cue"]["start_sample_48k"].as_u64().unwrap();
        until(&addr, |s| {
            s["cue"]["state"] == "speaking"
                && s["scene"]["media_sample"].as_u64().unwrap_or(0) >= from + 33600
        });
        let held = change(&addr, 2, true);
        std::thread::sleep(Duration::from_millis(850));
        let returned = change(&addr, 3, false);
        std::thread::sleep(Duration::from_millis(950));
        let after = snapshot(&addr);
        assert_eq!(after["cue"]["generation"], held["cue"]["generation"]);
        assert_eq!(after["cue"]["state"], "cancelled");
        assert!(after["cue"]["draft"].is_null() && after["cue"]["utterance"].is_null());
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut worker);
        let history = orange_sessions::record(&profile, 1, ID).unwrap();
        let path = Path::new(&history.recordings[0].path);
        let audio = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let levels = [
            stamp(&controlled) + 7200,
            from + 2400,
            stamp(&held) + 9600,
            stamp(&returned) + 9600,
        ]
        .map(|t| audio_levels(&audio, t, 24000));
        let result = json!({"model":model,"review":review,"approved":approved,"first_clause":speaking["cue"]["utterance"],
            "response_to_speaking_ms":response_ms,"handoff_ms":held["handoff"]["elapsed_ms"],"levels":levels});
        eprintln!("{result}");
        if let Some(root) = &proof {
            let tag = if review { "review" } else { "stream" };
            std::fs::copy(path, root.join(format!("{tag}.flv"))).unwrap();
            std::fs::write(root.join(format!("{tag}.json")), result.to_string()).unwrap();
        }
        assert!(levels[1].1 > 200.);
        for i in [0, 2, 3] {
            assert!(levels[i].1 < 70. && (950.0..1100.0).contains(&levels[i].0));
        }
    }
}

#[test]
#[ignore = "requires local Windows Mandarin voice, two loopback FFmpeg receivers and matching workers"]
fn mixed_speech_thirty_takeovers_across_dual_outputs_and_recording() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let asset = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = scene_for(&asset, 1);
    let mut music = super::super::media::generate(&ImageStore::new(&profile), dir.path(), "wav");
    music.repeat = true;
    music.audio.percent = 35;
    scene.add(Input::Media { clip: music }).unwrap();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = sockets
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(sockets);
    let mut sinks = [0, 1].map(|n| {
        receiver(
            &format!("{}/play", servers[n]),
            dir.path(),
            &format!("sink{n}"),
        )
    });
    let (mut worker, addr) = start_executable(
        &executable(),
        dir.path(),
        json!([
            {"id":"wide","server":servers[0],"stream_key":"play","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"play","canvas":"portrait"}
        ]),
        json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"连续主持交接","actor_key":"orange-duck"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":120},
            "scene":scene,"mix":{},"scene_host":{"asset":asset,"name":"橙子","rundown":{"show_captions":true}}
        }),
    );
    let live = until(&addr, |s| {
        s["scene"]["renderer_pid"].is_number()
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    let sample = |s: &Value| s["scene"]["media_sample"].as_u64().unwrap();
    let mut trials = vec![];
    for n in 0..30 {
        let msg = [
            "欢迎来到橙子直播工作台。今天为您介绍直播间的新功能。",
            "请大家留意画面右边的商品信息，主播稍后将详细说明。",
            "下面将由真人主播来演示，请看接下来的节目。",
        ][n as usize % 3];
        let reply = command(
            &addr,
            json!({"command":"speak","host_revision":2*n,"request_id":format!("trial-{n}"),"text":msg}),
        );
        let spoken = until(&addr, |s| {
            s["cue"]["generation"] == reply["generation"]
                && s["cue"]["state"] == "speaking"
                && sample(s)
                    >= s["cue"]["start_sample_48k"].as_u64().unwrap() + 24000 + (n % 5) * 1920
                && s["mix"]["meter"]["presenter"].as_u64().unwrap_or(0) > 3000
        });
        let now = Instant::now();
        let ack = change(&addr, 2 * n, true);
        let trial = Trial {
            request_sample: sample(&spoken),
            applied_sample: stamp(&ack),
            server_ms: ack["handoff"]["elapsed_ms"].as_u64().unwrap(),
            controller_ms: now.elapsed().as_millis() as u64,
        };
        assert!(trial.applied_sample > trial.request_sample);
        until(&addr, |s| sample(s) > trial.applied_sample + 19200);
        change(&addr, 2 * n + 1, false);
        trials.push(trial);
    }
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let history = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 1);
    let local = Path::new(&history.recordings[0].path);
    let proof = evidence("thirty-takeovers");
    let mut report = json!({"trials":trials,"server_p95_ms":p95(trials.iter().map(|t|t.server_ms).collect()),
        "controller_p95_ms":p95(trials.iter().map(|t|t.controller_ms).collect())});
    if let Some(root) = &proof {
        std::fs::copy(local, root.join("recording.flv")).unwrap();
    }
    report["recording"] = measure_tail(local, 0, &trials);
    for (n, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let name = ["wide", "tall"][n];
        let o = live["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == name)
            .unwrap();
        let origin = o["source_origin_ms"].as_u64().unwrap();
        let path = dir.path().join(format!("sink{n}.flv"));
        if let Some(root) = &proof {
            std::fs::copy(&path, root.join(format!("{name}.flv"))).unwrap();
        }
        report[name] = measure_tail(&path, origin, &trials);
    }
    if let Some(root) = proof {
        std::fs::write(
            root.join("timings.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
    eprintln!(
        "ack p95={} ms, controller={} ms",
        report["server_p95_ms"], report["controller_p95_ms"]
    );
    for name in ["recording", "wide", "tall"] {
        eprintln!("{name} {}", report[name]);
        assert!(report[name]["tail_p95_ms"].as_u64().unwrap() <= 250);
    }
    assert!(report["server_p95_ms"].as_u64().unwrap() <= 250);
}
fn reject(addr: &str, mut cmd: Value, reason: &str) {
    cmd["session_id"] = json!(ID);
    let result = admin(addr, cmd);
    assert_eq!(result["error"], reason, "{result}");
}
fn hold_scene(addr: &str, scene: &Scene, version: u64, position: u64) {
    let ack = command(
        addr,
        json!({"command":"take_scene","scene":scene,"expected":version,
        "transition":{"effect":"dissolve","duration_ms":400}}),
    );
    assert_eq!(ack["accepted"], version + 1);
    let done = until(addr, |s| s["scene"]["version"] == version + 1);
    assert_eq!(done["handoff"]["human"], true);
    assert_eq!(cursor(&done), position);
}
#[test]
#[ignore = "needs Windows Mandarin speech, FFmpeg and matching release workers"]
fn mixed_speech_takeover_blocks_stale_commands_and_preserves_music_and_script() {
    let proof = evidence("takeover");
    for (name, mixed) in [
        ("orange-duck", true),
        ("copper-fox", true),
        ("seed-san", true),
        ("orange-duck", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join(crate::WORKER_PROFILE);
        let asset = Asset::Builtin { id: name.into() };
        let mut scene = scene_for(&asset, 1);
        let mut plain = Scene::new(2, "现场".into());
        let script = "欢迎来到橙子直播工作台。接下来我们会依次介绍产品的外观、使用方法、购买渠道和售后服务。您也可以随时在直播间留言，主播稍后会解答大家的问题。";
        let host = json!({"name":name,"asset":asset,"rundown":{"show_captions":true,
            "items":[{"title":"介绍","text":script}]}});
        let mut cfg = json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"主持交接","actor_key":name},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},"mix":{}
        });
        if mixed {
            let mut music =
                super::super::media::generate(&ImageStore::new(&profile), dir.path(), "wav");
            music.repeat = true;
            music.audio.percent = 35;
            scene
                .add(Input::Media {
                    clip: music.clone(),
                })
                .unwrap();
            plain.add(Input::Media { clip: music }).unwrap();
            cfg["scene"] = json!(scene);
            cfg["scene_host"] = host;
        } else {
            cfg["native"] = host;
        }
        let (mut worker, addr) = start_executable(&executable(), dir.path(), json!([]), cfg);
        let before = until(&addr, |s| {
            s["rundown"]["state"] == "playing" && cursor(s) > 60000
        });
        assert_eq!(before["handoff"]["revision"], 0);
        let wrong = admin(
            &addr,
            json!({"command":"set_handoff","session_id":"wrong","expected":0,"human":true}),
        );
        assert_eq!(wrong["error"], "stale session");
        let held = change(&addr, 0, true);
        let paused = cursor(&held);
        assert!(paused >= cursor(&before));
        assert_eq!(held["rundown"]["state"], "human");
        let stale = json!({"command":"speak","request_id":"stale","text":"过期插播不可播出"});
        for cmd in [
            stale.clone(),
            json!({"command":"interrupt"}),
            json!({"command":"review","generation":1,"text":"不能通过"}),
            json!({"command":"script","request_id":"late","revision":held["rundown"]["revision"],"operation":{"action":"skip"}}),
            json!({"command":"ask","question":"不能提交的问题","model":"offline","request_id":"blocked"}),
        ] {
            reject(&addr, cmd, "human in control");
        }
        std::thread::sleep(Duration::from_millis(500));
        if mixed {
            hold_scene(&addr, &plain, 0, paused);
            hold_scene(&addr, &scene, 1, paused);
        } else {
            std::thread::sleep(Duration::from_millis(750));
        }
        let still = snapshot(&addr);
        assert_eq!(cursor(&still), paused);
        assert_eq!(still["mix"]["levels"], before["mix"]["levels"]);
        let returned = change(&addr, 1, false);
        reject(&addr, stale, "handoff changed");
        reject(
            &addr,
            json!({"command":"set_handoff","expected":0,"human":true}),
            "handoff changed",
        );
        let playing = until(&addr, |s| {
            s["rundown"]["state"] == "playing" && cursor(s) > paused + 57600
        });
        // The snapshot may be observed between generating a block and
        // submitting that same block. No already-sent samples can be replayed.
        let since = playing["rundown"]["sample_48k"].as_u64().unwrap() - stamp(&returned);
        assert!(
            [since, since + 1920].contains(&(cursor(&playing) - paused)),
            "{playing}"
        );
        command(
            &addr,
            json!({"command":"script","host_revision":2,"request_id":"pause","revision":playing["rundown"]["revision"],"operation":{"action":"pause"}}),
        );
        let manual = json!({"command":"speak","host_revision":2,"request_id":"present","text":"这是现场插播，现在开始测试主持交接。请继续关注接下来的节目。"});
        command(&addr, manual.clone());
        let spoken = until(&addr, |s| {
            s["cue"]["state"] == "speaking"
                && s["rundown"]["sample_48k"].as_u64().unwrap_or(0)
                    > s["cue"]["start_sample_48k"].as_u64().unwrap() + 57600
        });
        let takeover = change(&addr, 2, true);
        assert_eq!(takeover["cue"]["state"], "cancelled");
        let cancelled = takeover["cue"]["generation"].clone();
        assert_ne!(cancelled, spoken["cue"]["generation"]);
        std::thread::sleep(Duration::from_millis(1050));
        let back = change(&addr, 3, false);
        assert_eq!(back["rundown"]["state"], "paused");
        reject(&addr, manual, "handoff changed");
        std::thread::sleep(Duration::from_millis(850));
        let after = snapshot(&addr);
        assert_eq!(after["cue"]["generation"], cancelled);
        assert_eq!(after["cue"]["state"], "cancelled");
        assert_eq!(cursor(&after), cursor(&takeover));
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut worker);
        let journal = orange_sessions::record(&profile, 1, ID).unwrap();
        let log: Vec<_> = journal
            .events
            .iter()
            .filter(|e| e.2 == "handoff")
            .map(|e| e.3.clone())
            .collect();
        assert_eq!(log.len(), 4);
        assert_eq!(
            journal
                .events
                .iter()
                .filter(|e| e.2 == "script" && e.3.starts_with("segment_started"))
                .count(),
            1
        );
        let path = Path::new(&journal.recordings[0].path);
        let audio = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let levels = [
            stamp(&held) - 43200,
            stamp(&held) + 14400,
            stamp(&returned) + 7200,
            stamp(&takeover) - 43200,
            stamp(&takeover) + 14400,
            stamp(&back) + 9600,
        ]
        .map(|t| audio_levels(&audio, t, 24000));
        let frames = packets(path, "v");
        assert!(
            frames
                .windows(2)
                .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
        );
        let results = json!({"mixed":mixed,"name":name,"events":log,"cursor_before":paused,"cursor_after":cursor(&playing),
            "audio":levels,"frames":frames.len(),"ack_ms":[held["handoff"]["elapsed_ms"],takeover["handoff"]["elapsed_ms"]]});
        eprintln!("{results}");
        if let Some(root) = &proof {
            let prefix = if mixed { name } else { "standalone" };
            std::fs::copy(path, root.join(format!("{prefix}.flv"))).unwrap();
            std::fs::write(root.join(format!("{prefix}.json")), results.to_string()).unwrap();
        }
        for i in [0, 2, 3] {
            assert!(levels[i].1 > 200., "{levels:?}");
        }
        for i in [1, 4, 5] {
            assert!(levels[i].1 < 70., "{levels:?}");
            if mixed {
                assert!((1320.0..1550.0).contains(&levels[i].0));
            } else {
                assert!(levels[i].0 < 10.);
            }
        }
    }
}
