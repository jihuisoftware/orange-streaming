//! Drive the actual egui controls and local worker, with an in-memory
//! Mandarin utterance in place of the capture device.
use super::*;
use egui::{Context, Event, Key, PointerButton, Pos2};

fn draw(ctx: &Context, p: &mut Panel, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            focused: true,
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(1150., 1500.),
            )),
            ..Default::default()
        },
        |ctx| {
            let run = p.active.as_ref().unwrap();
            let s = run.state();
            assert!(s.result.is_none(), "worker stopped");
            assert!(s.note.is_none(), "{:?}", s.note);
            p.speaker.guard_voice(ctx, Some(&s.snapshot));
            egui::CentralPanel::default().show(ctx, |ui| {
                p.speaker.show(ui, run, &s.snapshot, false, &p.chat)
            });
        },
    )
}
fn click(ctx: &Context, p: &mut Panel, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(3);
    let pos = loop {
        let output = draw(ctx, p, vec![]);
        if let Some(pos) = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                r.is_positive().then(|| r.center())
            }
            _ => None,
        }) {
            break pos;
        }
        assert!(Instant::now() < deadline, "missing {label}");
        thread::sleep(Duration::from_millis(20));
    };
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(ctx, p, vec![Event::PointerMoved(pos), press(true)]);
    draw(ctx, p, vec![press(false)]);
    // A headless egui context advances by a frame interval, not by wall
    // time. Let the actual collapsing header finish opening before typing.
    for _ in 0..16 {
        draw(ctx, p, vec![]);
    }
}

fn reject_stale(run: &worker::Run, s: &Value, model: &str) {
    let guard = json!({"scene_version":s["scene"]["version"],"renderer_pid":s["scene"]["renderer_pid"],
        "generation":s["cue"]["generation"].as_u64().unwrap_or(0),
        "memory_revision":s["dialogue_memory"]["revision"],"standby_revision":s["standby"]["revision"],
        "review":false,"sent_ms":orange_program::presenter::Dictation::now_ms().unwrap(),"transcribed_ms":260});
    for which in [
        "scene_version",
        "renderer_pid",
        "generation",
        "memory_revision",
        "standby_revision",
        "sent_ms",
        "transcribed_ms",
        "review",
    ] {
        let mut d = guard.clone();
        d[which] = match which {
            "sent_ms" => 0.into(),
            "transcribed_ms" => 16000.into(),
            "review" => true.into(),
            _ => (d[which].as_u64().unwrap() + 1).into(),
        };
        let result=run.fixture_command(json!({"command":"ask","request_id":nonce().unwrap(),
            "host_revision":s["handoff"]["revision"],"question":"过期问题","model":model,"dictation":d}));
        assert!(result.is_err(), "stale {which} accepted");
    }
    let latest = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    assert_eq!(latest["cue"]["generation"], s["cue"]["generation"]);
    assert_eq!(latest["dialogue_memory"]["busy"], false);
    assert!(latest["dictation_timing"].is_null());
}

fn key(pressed: bool) -> Event {
    Event::Key {
        key: Key::F8,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Default::default(),
    }
}

fn check_one_time_mix(ctx: &Context, p: &mut Panel) {
    let _ = p.speaker.microphone_fixture("这是一次普通提问");
    click(ctx, p, "仅下次提问保留节目输入");
    draw(ctx, p, vec![key(true)]);
    let until = Instant::now() + Duration::from_secs(4);
    while !p.speaker.collecting_fixture() {
        draw(ctx, p, vec![]);
        assert!(Instant::now() < until, "one-time gesture did not start");
        thread::sleep(Duration::from_millis(15));
    }
    let s = current(p).state().snapshot;
    assert_eq!(s["mix"]["question_input"]["ticket"], 0);
    assert!(s["mix"]["input_mute"]["last"].is_null());
    draw(ctx, p, vec![key(false)]);
    click(ctx, p, "丢弃转写");
    let after = current(p).state().snapshot;
    assert!(after["mix"]["input_mute"]["last"].is_null());
    assert_eq!(after["cue"]["generation"], s["cue"]["generation"]);
}

/// Inject no audio into the programme. The fixture has a silent pattern
/// and a real presenter, so inspect the receiver and the recording separately.
fn verify_sound(file: &std::path::Path, origin: u64, turns: &[Value]) -> Value {
    let output = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(file)
        .args(["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let samples = output.stdout.as_chunks::<2>().0;
    let mut peaks = vec![];
    for row in turns {
        let start = row["ready_through_48k"].as_u64().unwrap() + 9600;
        let end = row["held_through_48k"].as_u64().unwrap() - 9600;
        let answer = row["onset_sample_48k"].as_u64().unwrap();
        assert!(start >= origin && end > start + 9600 && answer > end);
        let peak = |a: u64, b: u64| {
            samples[(a - origin) as usize..(b - origin) as usize]
                .iter()
                .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                .max()
                .unwrap()
        };
        let held = peak(start, end);
        let spoken = peak(answer, answer + 19200);
        assert!(
            held <= 8 && spoken > 500,
            "unexpected PCM peaks {held} and {spoken}"
        );
        peaks.push(json!({"hold_peak":held,"hold_samples":end-start,"answer_peak":spoken}));
    }
    json!({"decoded_samples":samples.len(),"origin_48k":origin,"turns":peaks})
}
fn exercise(actor: &str, model: &str) {
    let (dir, _, mut panel) = prepare(&format!("f8-{actor}"));
    let asset = orange_avatar::Asset::Builtin { id: actor.into() };
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "主持");
    let sheet = json!({"version":1,"name":"小橘","opening":"","sheet":{"review_answers":false,
        "show_captions":true,"insert_wait_secs":180}});
    fs::write(dir.join("presenter.json"), sheet.to_string()).unwrap();
    panel.host_profile(&dir);
    panel.host.enabled = true;
    // This optional integration mode runs real RTMP and local recording
    // together. Exercise the desk's per-show override separately from the
    // process-wide default, including the prewarm request.
    if let Ok(n) = std::env::var("ORANGE_TEST_DESK_THREADS") {
        let n = n.parse::<usize>().unwrap();
        panel.speaker.set_test_threads(n);
        assert_eq!(panel.speaker.model_threads(), n);
    }
    let threads = panel.speaker.model_threads();
    let mut sink = if std::env::var("ORANGE_TEST_F8_RTMP").as_deref() == Ok("1") {
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .to_string();
        let rx = listen(&dir, &addr, "f8");
        panel
            .destinations
            .push(destination(&addr, Canvas::Landscape));
        Some(rx)
    } else {
        None
    };
    panel.speaker.warm_test(model);
    begin(&mut panel, &editor);
    let initial = wait(current(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 600
            && (sink.is_none() || s["destinations"][0]["state"] == "sending")
    });
    let mut scene = Scene::new(3, "语音提问".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    current(&panel).send(json!({"command":"take_scene","scene":scene,"expected":initial["scene"]["version"],"captures":{}}));
    let s = wait(current(&panel), |s| {
        s["scene"]["host_present"] == true
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    assert_eq!(s["dialogue_memory"]["context_limit"], 6);

    let ctx = Context::default();
    draw(&ctx, &mut panel, vec![]);
    click(&ctx, &mut panel, "本机模型问答");
    click(&ctx, &mut panel, "2");
    let s = wait(current(&panel), |st| {
        st["dialogue_memory"]["context_limit"] == 2
    });
    reject_stale(current(&panel), &s, model);
    let mut results: Vec<Value> = vec![];
    let prompts = [
        "你喜欢什么颜色",
        "今天要介绍什么",
        "请说一句欢迎词",
        "你叫什么名字",
        "这是什么动物",
        "请给大家打个招呼",
        "你住在哪里",
        "我可以和你聊天吗",
        "你最喜欢的季节是什么",
        "请介绍一种水果",
    ];
    let count = if std::env::var("ORANGE_TEST_F8_SERIES").as_deref() == Ok("1") {
        30
    } else {
        1
    };
    let decode = sink.is_some() && count == 1;
    if decode {
        // The following protected key press must not inherit this choice.
        check_one_time_mix(&ctx, &mut panel);
    }
    let mut review_pause = None;
    for trial in 0..=count {
        let reviewed = trial == count;
        if reviewed {
            click(&ctx, &mut panel, "单独回答观众问题");
            let s = current(&panel).state().snapshot;
            dispatch(
                &mut panel,
                &s,
                json!({"command":"speak","text":"这是一段较长的现场解说。接下来的观众提问将打断本次播报。后半段台词不应继续重复播出。"}),
            );
            wait(current(&panel), |s| {
                s["cue"]["state"] == "speaking"
                    && s["cue"]["generation"] != results.last().unwrap()["generation"]
            });
        }
        let duration = panel
            .speaker
            .microphone_fixture(prompts[trial % prompts.len()]);
        if trial == 0 || reviewed {
            click(&ctx, &mut panel, "松开后自动向本机模型提问");
        }
        draw(&ctx, &mut panel, vec![key(true)]);
        let deadline = Instant::now() + Duration::from_secs(4);
        while !panel.speaker.collecting_fixture() {
            draw(&ctx, &mut panel, vec![]);
            assert!(Instant::now() < deadline, "microphone fixture never armed");
            thread::sleep(Duration::from_millis(15));
        }
        // Real gestures last the duration of the spoken prompt. Only local
        // preparation can overlap this interval. The PCM is withheld until key-up.
        let captured = Instant::now();
        let armed = current(&panel).state().snapshot;
        let mix = &armed["mix"];
        let ticket = mix["question_input"]["ticket"].as_u64().unwrap();
        let at = mix["question_input"]["sample_48k"].as_u64().unwrap();
        assert!(ticket > 0 && at < mix["input_mute"]["through_48k"].as_u64().unwrap());
        assert_eq!(
            mix["input_mute"]["last"]["locks"],
            json!({"microphone":true,"system":true})
        );
        assert_eq!(mix["input_mute"]["last"]["sample_48k"], at);
        assert!(current(&panel).fixture_command(json!({"command":"input_mute","edit":{
            "action":"release","input":"microphone","mix":mix["version"],"gate":armed["standby"]["revision"],
            "revision":mix["input_mute"]["last"]["revision"],"through_48k":mix["input_mute"]["through_48k"]
        }})).is_err());
        assert!(current(&panel).fixture_command(json!({"command":"protect_question",
            "host_revision":armed["handoff"]["revision"],"generation":armed["cue"]["generation"].as_u64().unwrap_or(0),
            "standby_revision":armed["standby"]["revision"],"scene_version":armed["scene"]["version"],"interrupt":false
        })).is_err());
        while captured.elapsed() < duration {
            draw(&ctx, &mut panel, vec![]);
            thread::sleep(Duration::from_millis(20));
        }
        assert!(panel.speaker.collecting_fixture());
        let held_ms = captured.elapsed().as_millis();
        let before = current(&panel).state().snapshot;
        if reviewed {
            assert_eq!(before["cue"]["state"], "cancelled");
            assert_eq!(before["cue"]["silenced"], true);
        }
        let previous = before["cue"]["generation"].as_u64().unwrap_or(0);
        let start = Instant::now();
        draw(&ctx, &mut panel, vec![key(false)]);
        let mut approved = false;
        loop {
            draw(&ctx, &mut panel, vec![]);
            let s = current(&panel).state().snapshot;
            let phase = &s["cue"]["state"];
            if reviewed && !approved && phase == "awaiting_review" {
                assert_eq!(
                    s["dictation_timing"]["generation"],
                    results.last().unwrap()["generation"]
                );
                let silenced = before["cue"]["silenced_sample_48k"].as_u64().unwrap();
                assert!(
                    silenced
                        > results.last().unwrap()["onset_sample_48k"]
                            .as_u64()
                            .unwrap()
                );
                review_pause = Some(silenced);
                thread::sleep(Duration::from_millis(500));
                dispatch(
                    &mut panel,
                    &s,
                    json!({"command":"review","generation":s["cue"]["generation"],
                    "text":"谢谢提问，我喜欢橙色。"}),
                );
                approved = true;
            }
            let stamp = &s["dictation_timing"];
            if stamp["generation"] == previous + 1 {
                assert_eq!(stamp["reviewed"], reviewed);
                assert_eq!(stamp["context_limit"], 2);
                if reviewed {
                    assert_eq!(stamp["context_turns"], 0);
                } else {
                    assert!(stamp["context_turns"].as_u64().is_some_and(|n| n <= 2));
                }
                assert_eq!(stamp["direct_turns"], (trial + 1).min(count) as u64);
                assert_eq!(approved, reviewed);
                assert!(stamp["transcription_ms"].as_u64().unwrap() > 0);
                assert!(
                    stamp["onset_ms"].as_u64().unwrap()
                        >= stamp["transcription_ms"].as_u64().unwrap()
                );
                assert!(
                    stamp["onset_ms"].as_u64().unwrap() <= start.elapsed().as_millis() as u64 + 30
                );
                if reviewed {
                    assert_eq!(stamp["p95_ms"], results.last().unwrap()["p95_ms"]);
                }
                let total: u64 = [
                    "transcription_ms",
                    "delivery_ms",
                    "first_clause_ms",
                    "synthesis_ms",
                    "playback_ms",
                ]
                .iter()
                .map(|key| stamp[key].as_u64().unwrap())
                .sum();
                assert_eq!(stamp["onset_ms"], total);
                let mut row = stamp.clone();
                row["hold_ms"] = json!(held_ms);
                row["protected_at_48k"] = at.into();
                row["ready_through_48k"] = mix["input_mute"]["through_48k"].clone();
                row["held_through_48k"] = before["mix"]["input_mute"]["through_48k"].clone();
                row["both_locked_at_start"] = true.into();
                row["unlock_refused"] = true.into();
                row["competing_gesture_refused"] = true.into();
                if trial > 0 && before["cue"]["silenced"] == true {
                    let prior = &before["cue"];
                    let sample = prior["silenced_sample_48k"].as_u64().unwrap();
                    assert!(
                        sample
                            > results.last().unwrap()["onset_sample_48k"]
                                .as_u64()
                                .unwrap()
                    );
                    row["interruption"] = json!({
                        "generation":prior["generation"],"silent_sample":sample,
                        "stop_us":prior["stop_us"],"release_samples":prior["release_samples"],
                        "had_audio":prior["had_audio"]
                    });
                }
                if sink.is_some() {
                    assert_eq!(s["destinations"][0]["state"], "sending");
                }
                results.push(row);
                fs::write(
                    dir.join("turns.json"),
                    serde_json::to_vec(&results).unwrap(),
                )
                .unwrap();
                break;
            }
            assert!(
                phase != "failed"
                    && phase != "expired"
                    && start.elapsed() < Duration::from_secs(80),
                "{actor}: no onset, phase {phase}, generation {}, expected {}",
                s["cue"]["generation"],
                previous + 1
            );
            thread::sleep(Duration::from_millis(25));
        }
        let after = wait(current(&panel), |s| {
            s["mix"]["question_input"]["ticket"] == 0
        });
        assert_eq!(
            after["mix"]["input_mute"]["last"]["locks"],
            json!({"microphone":true,"system":true})
        );
        assert_eq!(after["mix"]["input_mute"]["last"]["sample_48k"], at);
        thread::sleep(Duration::from_millis(if reviewed { 850 } else { 100 }));
    }
    stop(&mut panel);
    if let Some(receiver) = &mut sink {
        finish(receiver);
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let sound = decode.then(|| {
        let origin = s["destinations"][0]["source_origin_ms"].as_u64().unwrap() * 48;
        json!({"rtmp":verify_sound(&dir.join("f8.flv"),origin,&results),
               "mp4":verify_sound(&files[0],0,&results)})
    });
    let evidence = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"actor":actor,
        "model":model,"threads":(threads>0).then_some(threads),"loopback":sink.is_some(),"source":"synthetic Mandarin","decoded":sound,"one_time_mix_checked":decode,"rejected_stale":8,"review_pause":review_pause,"samples":results});
    eprintln!(
        "{actor}: {count} direct turns + reviewed response, P95 {} ms",
        results.last().unwrap()["p95_ms"]
    );
    eprintln!("Protected voice evidence {evidence}");
    fs::write(
        dir.join("timing.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "requires installed Mandarin recognition, voice, local model and workers. No hardware capture"]
fn release_dispatches_once_and_review_stays_mandatory() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    for actor in ["orange-duck", "studio-fox", "seed-san"] {
        exercise(actor, &model);
    }
}
