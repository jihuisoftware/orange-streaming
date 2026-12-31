//! The independent desk controls a real local recorder with no device bindings.
use super::*;
#[cfg(windows)]
mod backup_voice;
mod captions;
mod gestures;
mod handback;
#[cfg(windows)]
mod push_to_talk;
mod typed;
use orange_program::scene::{Input, Scene};

fn current(panel: &Panel) -> &worker::Run {
    panel.active.as_ref().unwrap()
}
fn cursor(s: &Value) -> u64 {
    s["rundown"]["cursor_samples"].as_u64().unwrap()
}
fn held(panel: &Panel, human: bool) -> Value {
    wait(current(panel), |s| {
        s["handoff"]["human"] == human
            && s["handoff"]["pending"] == false
            && s["handoff"]["sample_48k"].is_number()
    })
}
fn dispatch(panel: &mut Panel, status: &Value, cmd: Value) {
    panel
        .speaker
        .dispatch(panel.active.as_ref().unwrap(), status, cmd);
}
fn release(panel: &mut Panel, editor: &mut Editor, s: &Value) -> Value {
    // Repeated F7 is never a return instruction. Rendering this frame
    // also consumes the takeover receipt returned by the programme.
    press(panel, editor, egui::Key::F7, true);
    thread::sleep(Duration::from_millis(380));
    assert_eq!(current(panel).state().snapshot["handoff"]["human"], true);
    panel
        .speaker
        .change(panel.active.as_ref().unwrap(), s, false);
    let back = held(panel, false);
    press(panel, editor, egui::Key::F5, true);
    back
}
fn stamp(s: &Value) -> u64 {
    s["handoff"]["sample_48k"].as_u64().unwrap()
}
fn press_question(
    run: &worker::Run,
    s: &Value,
    revision: u64,
    scene: u64,
    generation: u64,
) -> std::result::Result<u64, &'static str> {
    worker::QuestionChannel::Studio(run)
        .begin_question(
            s["handoff"]["revision"].as_u64().unwrap() + revision,
            s["scene"]["version"].as_u64().unwrap() + scene,
            s["cue"]["generation"].as_u64().unwrap_or(0) + generation,
            None,
            None,
        )
        .unwrap()
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .map(|v| v.generation)
}
fn interrupt(run: &worker::Run, active: &Value) -> Value {
    for (rev, scene, generation) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)] {
        assert!(press_question(run, active, rev, scene, generation).is_err());
    }
    let started = Instant::now();
    let id = press_question(run, active, 0, 0, 0).unwrap();
    let stopped = wait(run, |s| {
        s["cue"]["generation"] == id
            && s["cue"]["state"] == "cancelled"
            && s["cue"]["silenced"] == true
            && s["rundown"]["state"] == "held"
    });
    let elapsed = started.elapsed().as_millis();
    assert!(elapsed < 3000);
    assert!(press_question(run, active, 0, 0, 0).is_err());
    let sample = stopped["rundown"]["sample_48k"].as_u64().unwrap();
    let after = wait(run, |s| {
        s["rundown"]["sample_48k"].as_u64().unwrap_or(0) > sample + 38400
    });
    assert_eq!(cursor(&after), cursor(&stopped));
    assert_eq!(after["cue"]["generation"], id);
    assert_eq!(after["rundown"]["state"], "held");
    json!({"sample":sample,"observed_ms":elapsed})
}
#[test]
fn thread_budget_is_frozen_and_never_enters_an_ordinary_programme() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor =
        Editor::with_assets(Deck::default(), Ok(ImageStore::new(tmp.path()))).independent();
    editor.select_actor(
        &orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        },
        "小橘",
    );
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.recording = Some(default_recording(tmp.path().into()));
    panel.speaker.set_test_threads(1);
    assert!(panel.config(&editor, &nonce().unwrap()).unwrap()["scene_host"].is_null());
    let digest = editor
        .programme_host()
        .unwrap()
        .content_digest()
        .unwrap()
        .to_owned();
    let visual = panel.host.freeze(&editor, Some(&digest)).unwrap().unwrap();
    assert_eq!(visual["visual_only"], true);
    assert!(visual["model_threads"].is_null());
    panel.host.enabled = true;
    let frozen = panel.config(&editor, &nonce().unwrap()).unwrap();
    assert_eq!(frozen["scene_host"]["model_threads"], 1);
    let (_, rx) = mpsc::channel();
    let mut report = Report::default();
    report.add("编码器", Status::Pass, "测试");
    panel.review = Some(Review {
        rx,
        frozen,
        report: Some(report),
    });
    panel.speaker.set_test_threads(0);
    assert!(panel.confirm(&editor, &Default::default()).is_err());
    assert!(!panel.busy());
    assert_eq!(
        panel.config(&editor, &nonce().unwrap()).unwrap()["scene_host"]["model_threads"],
        0
    );
}
fn exercise(actor: &str, model: Option<&str>) {
    let (dir, _, mut panel) = prepare(&format!(
        "host-{}-{}",
        if model.is_some() { "ai" } else { "script" },
        actor
    ));
    let asset = orange_avatar::Asset::Builtin {
        id: actor.to_owned(),
    };
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "主持人");
    let sheet = json!({"version":1,"name":"橙子","opening":"","sheet":{
        "show_captions":true,"review_answers":true,"insert_wait_secs":180,
        "items":[{"title":"产品讲解","kind":"product","text":"欢迎来到橙子直播间。现在我们来看看今天的试播商品。请大家注意杯子上的图案和封签。接下来我们将介绍杯子的颜色、容量、材质以及使用方法。"}],
        "materials":{"cards":[{"code":"cup","title":"试播杯","facts":"试播杯的杯身是橙色的，容量三百毫升。","kind":"product","approved":true}]}
    }});
    fs::write(dir.join("presenter.json"), sheet.to_string()).unwrap();
    panel.host_profile(&dir);
    panel.host.enabled = true;
    if let Some(model) = model {
        let warmed = panel.speaker.warm_test(model);
        eprintln!("Studio model warm-up {} ms", warmed.as_millis());
    }
    begin(&mut panel, &editor);
    let initial = wait(current(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
    });
    assert_eq!(cursor(&initial), 0);
    assert_eq!(initial["scene"]["host_present"], false);
    let mut scene = Scene::new(3, "透明形象".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut take = json!({"command":"take_scene","scene":scene,"expected":initial["scene"]["version"],"captures":{}});
    if model.is_none() {
        let id = nonce().unwrap();
        let started = Instant::now();
        let result = current(&panel)
            .fixture_command(
                json!({"command":"preload_scene","expected":initial["scene"]["version"],
            "gate":initial["standby"]["revision"],"slot":id,"scene":scene,"captures":{}}),
            )
            .unwrap();
        assert_eq!(result["preloaded"], id);
        println!("{} preload {} ms", actor, started.elapsed().as_millis());
        preload::ready(current(&panel));
        thread::sleep(Duration::from_millis(700));
        let held = current(&panel).state().snapshot;
        assert_eq!(cursor(&held), 0);
        assert_eq!(held["scene"]["host_present"], false);
        take["preload"] = json!(id);
    }
    current(&panel).send(take);
    let first = wait(current(&panel), |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > 72000
    });
    assert!(first["scene"]["renderer_pid"].is_number());
    let _cleanup = background::Cleanup;
    if model.is_none() {
        background::detach(&mut panel);
        drop(panel);
        thread::sleep(Duration::from_millis(650));
        panel = background::reopen(&mut editor);
        assert!(panel.host.enabled && panel.background.review == Some(true));
        let after = wait(current(&panel), |s| cursor(s) > cursor(&first) + 18000);
        assert_eq!(
            after["scene"]["renderer_pid"],
            first["scene"]["renderer_pid"]
        );
        assert_eq!(after["session_id"], first["session_id"]);
        assert_eq!(after["recording"]["run"], first["recording"]["run"]);
    }
    panel.open = false;
    press(&mut panel, &mut editor, egui::Key::F7, true);
    assert!(panel.open);
    let a = held(&panel, true);
    let pos = cursor(&a);
    assert!(pos >= cursor(&first));
    thread::sleep(Duration::from_millis(820));
    assert_eq!(cursor(&current(&panel).state().snapshot), pos);
    let b = release(&mut panel, &mut editor, &a);
    let resumed = wait(current(&panel), |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > pos + 48000
    });
    assert!(cursor(&b) >= pos && cursor(&b) < pos + 48000);
    dispatch(
        &mut panel,
        &resumed,
        json!({"command":"script","revision":resumed["rundown"]["revision"],"operation":{"action":"pause"}}),
    );
    let paused = wait(current(&panel), |s| s["rundown"]["state"] == "paused");
    let line =
        "这是一段人工确认的现场解说。我们现在正在演示真人接管功能。接管后本轮台词不会重新播放。";
    let mut reviewed = false;
    let dictated =
        cfg!(windows) && model.is_some() && std::env::var_os("ORANGE_TEST_DICTATION").is_some();
    if let Some(model) = model {
        let keyboard = String::from("试播杯是什么颜色？请用一句中文回答。");
        #[cfg(windows)]
        let question = if dictated {
            panel.speaker.synthetic_question()
        } else {
            keyboard
        };
        #[cfg(not(windows))]
        let question = keyboard;
        let requested = Instant::now();
        dispatch(
            &mut panel,
            &paused,
            json!({"command":"ask","model":model,"question":question}),
        );
        let until = Instant::now() + Duration::from_secs(185);
        let draft = loop {
            let s = current(&panel).state().snapshot;
            if s["cue"]["state"] == "awaiting_review" {
                break s;
            }
            assert!(
                Instant::now() < until
                    && s["cue"]["state"] != "failed"
                    && s["cue"]["state"] != "expired",
                "model status {}",
                s["cue"]["state"]
            );
            thread::sleep(Duration::from_millis(60));
        };
        eprintln!("Warm draft in {} ms", requested.elapsed().as_millis());
        assert!(draft["cue"]["draft"].as_str().unwrap().contains('橙'));
        assert!(!draft["cue"]["material_refs"].as_array().unwrap().is_empty());
        assert!(press_question(current(&panel), &draft, 0, 0, 0).is_err());
        let held = cursor(&draft);
        thread::sleep(Duration::from_millis(600));
        assert_eq!(cursor(&current(&panel).state().snapshot), held);
        dispatch(
            &mut panel,
            &draft,
            json!({"command":"review","generation":draft["cue"]["generation"],"text":line}),
        );
        reviewed = true;
    } else {
        dispatch(&mut panel, &paused, json!({"command":"speak","text":line}));
    }
    let speaking = wait(current(&panel), |s| {
        s["cue"]["state"] == "speaking"
            && s["rundown"]["sample_48k"].as_u64().unwrap_or(0)
                > s["cue"]["start_sample_48k"].as_u64().unwrap_or(0) + 48000
    });
    press(&mut panel, &mut editor, egui::Key::F7, true);
    let c = held(&panel, true);
    assert_eq!(c["cue"]["state"], "cancelled");
    thread::sleep(Duration::from_millis(800));
    let d = release(&mut panel, &mut editor, &c);
    assert_eq!(d["rundown"]["state"], "paused");
    let last = wait(current(&panel), |s| {
        s["rundown"]["sample_48k"].as_u64().unwrap_or(0) > stamp(&d) + 38400
    });
    assert_eq!(last["cue"]["state"], "cancelled");
    assert_eq!(last["cue"]["generation"], c["cue"]["generation"]);
    assert_eq!(cursor(&last), cursor(&paused));
    assert_eq!(last["handoff"]["revision"], 4);
    dispatch(
        &mut panel,
        &last,
        json!({"command":"script","revision":last["rundown"]["revision"],"operation":{"action":"resume"}}),
    );
    let active = wait(current(&panel), |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > cursor(&last) + 57600
    });
    let script_stop = interrupt(current(&panel), &active);
    let frozen = current(&panel).state().snapshot;
    dispatch(&mut panel, &frozen, json!({"command":"speak","text":line}));
    let insert = wait(current(&panel), |s| {
        s["cue"]["state"] == "speaking"
            && s["rundown"]["sample_48k"].as_u64().unwrap_or(0)
                > s["cue"]["start_sample_48k"].as_u64().unwrap_or(0) + 57600
    });
    let insert_stop = interrupt(current(&panel), &insert);
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
    let evidence = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"actor":actor,
        "script_stop":script_stop,"insert_stop":insert_stop,"cursor":pos,"script_takeover":stamp(&a),"script_return":stamp(&b),"script_paused":cursor(&paused),
        "insert":speaking["cue"]["start_sample_48k"],"insert_takeover":stamp(&c),"insert_return":stamp(&d),
        "first_ack_ms":a["handoff"]["elapsed_ms"],"second_ack_ms":c["handoff"]["elapsed_ms"],"reviewed":reviewed,"dictated":dictated});
    println!("{evidence}");
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}
#[test]
#[ignore = "requires an installed Mandarin voice and release workers"]
fn studio_script_handoff() {
    for id in ["orange-duck", "studio-fox", "seed-san"] {
        exercise(id, None);
    }
}
#[test]
#[ignore = "requires a running local Ollama model, Mandarin speech and release workers"]
fn studio_review_handoff() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    exercise("orange-duck", Some(&model));
}

#[test]
#[ignore = "requires local Ollama, Mandarin speech and release workers"]
fn studio_isolates_viewer_questions_and_clears_operator_memory() {
    let (dir, _, mut panel) = prepare("conversation");
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "主持人");
    let sheet = json!({"version":1,"name":"讲解员","opening":"","sheet":{
        "review_answers":false,"insert_wait_secs":180,
        "materials":{"cards":[{"code":"cup","title":"试播杯","kind":"product","facts":"试播杯的封签词是蓝桃七号。","approved":true}]}
    }});
    fs::write(dir.join("presenter.json"), sheet.to_string()).unwrap();
    panel.host_profile(&dir);
    panel.host.enabled = true;
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    panel.speaker.warm_test(&model);
    begin(&mut panel, &editor);
    let run = current(&panel);
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
    });
    let mut scene = Scene::new(3, "透明形象".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    run.send(json!({"command":"take_scene","scene":scene,"expected":initial["scene"]["version"],"captures":{}}));
    let ready = wait(run, |s| {
        s["scene"]["host_present"] == true && s["scene"]["renderer_pid"].is_number()
    });
    let revision = ready["handoff"]["revision"].clone();
    let ask = |id: &str, text: &str, audience: bool| {
        json!({"command":"ask","request_id":id,
        "question":text,"model":model,"audience":audience,"host_revision":revision})
    };
    let finished = |generation: u64, turns: u64| {
        wait(run, |s| {
            s["cue"]["generation"] == generation
                && s["cue"]["state"] == "finished"
                && s["dialogue_memory"]["turns"] == turns
        })
    };
    let first = ask(
        "operator-first",
        "试播杯的封签词是什么？请只说封签词。",
        false,
    );
    run.send(first.clone());
    let a = finished(1, 1);
    assert_eq!(a["cue"]["material_refs"], json!(["cup"]));
    assert!(a["cue"]["utterance"].as_str().unwrap().contains("蓝桃七号"));
    let limit = |expected: u64, n: u64| json!({"command":"set_dialogue_context","expected":expected,"limit":n,"host_revision":revision});
    run.fixture_command(limit(1, 1)).unwrap();
    let narrow = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    assert_eq!(narrow["dialogue_memory"]["included_turns"], 1);
    let query = "它的封签词是什么？只说封签词，资料不足请说需要核实。";
    run.send(ask("isolated", query, true));
    let b = wait(run, |s| s["cue"]["state"] == "awaiting_review");
    assert_eq!(b["cue"]["generation"], 2);
    assert_eq!(b["cue"]["material_refs"], json!([]));
    assert!(!b["cue"]["draft"].as_str().unwrap().contains("蓝桃七号"));
    assert_eq!(b["dialogue_memory"]["turns"], 1);
    let clear = |expected: u64| json!({"command":"clear_dialogue","expected":expected,"host_revision":revision});
    // This clear must be rejected while approval is pending.
    run.send(clear(2));
    assert!(run.fixture_command(limit(2, 6)).is_err());
    run.send(json!({"command":"review","generation":2,"host_revision":revision,"text":"请提供具体商品名称。"}));
    let c = finished(2, 1);
    assert_eq!(c["dialogue_memory"], narrow["dialogue_memory"]);
    run.send(ask("operator-followup", query, false));
    let d = finished(3, 2);
    assert_eq!(d["cue"]["material_refs"], json!(["cup"]));
    assert!(d["cue"]["utterance"].as_str().unwrap().contains("蓝桃七号"));
    run.send(clear(1));
    let wait_until = Instant::now() + Duration::from_secs(4);
    while run.state().note.is_none() {
        assert!(Instant::now() < wait_until);
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(run.state().snapshot["dialogue_memory"]["turns"], 2);
    run.send(clear(3));
    let reset = wait(run, |s| s["dialogue_memory"]["turns"] == 0);
    assert_eq!(reset["dialogue_memory"]["revision"], 4);
    assert_eq!(reset["dialogue_memory"]["context_limit"], 1);
    run.send(first);
    // A duplicate request remains idempotent after the clear.
    thread::sleep(Duration::from_millis(500));
    assert_eq!(run.state().snapshot["cue"]["generation"], 3);
    run.send(ask("fresh", query, false));
    let e = finished(4, 1);
    assert_eq!(e["cue"]["material_refs"], json!([]));
    assert!(!e["cue"]["utterance"].as_str().unwrap().contains("蓝桃七号"));
    let memory = [a, b, c, d, reset, e].map(|s| s["dialogue_memory"].clone());
    let proof = json!({"version":env!("CARGO_PKG_VERSION"),"memory":memory,
        "isolated_review":true,"prior_fact_recalled":true,"fact_absent_after_clear":true});
    eprintln!("{proof}");
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "requires ORANGE_ROOM_IN from native_room_handoff and local Mandarin speech, no capture devices"]
fn migrated_room_plays_only_after_explicit_binding() {
    let (dir, _, mut panel) = prepare("transferred");
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let deck = crate::scene_studio::transfer::tests::install_playback_fixture(&root);
    let mut scene = deck.current().clone();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&root))).independent();
    panel.bind_room(2, &root.join("rooms/2"));
    assert_eq!(panel.profile.bitrate_kbps, 5400);
    assert!(panel.profile.encoder.is_none());
    assert!(scene.bindings().is_empty() && scene.layers.iter().any(|l| l.needs_capture()));
    assert!(editor.ready().is_none() && !panel.host.enabled && !panel.busy());
    panel.host.enabled = true;
    let key = scene.host().unwrap().to_owned();
    assert!(panel.host.freeze(&editor, Some(&key)).is_err());
    let actor = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    assert_eq!(actor.content_digest().unwrap(), key);
    // The operator explicitly removes the unbound camera for this recording.
    // Start on test bars, then cut to the imported actor scene.
    scene
        .layers
        .retain(|l| !matches!(l.input, Input::Capture { .. }));
    editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&root))).independent();
    editor.select_actor(&actor, "小橘");
    assert!(
        panel
            .host
            .freeze(&editor, Some(&key))
            .unwrap_err()
            .contains("音色")
    );
    let ctx = egui::Context::default();
    panel.host.visible = true;
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 1500.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.host.show(ui, &editor));
            },
        )
    };
    frame(vec![]);
    let pos = frame(vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "确认使用本机默认音色" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("local voice requires confirmation");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![egui::Event::PointerMoved(pos), click(true)]);
    frame(vec![click(false)]);
    let config = panel.config(&editor, &nonce().unwrap()).unwrap();
    assert_eq!(config["standby"]["message"], "马上回来");
    assert_eq!(
        config["scene_host"]["rundown"]["materials"]["cards"][0]["code"],
        "cup"
    );
    assert_eq!(
        config["scene_host"]["rundown"]["presenters"][&key]["voice"]["rate_percent"],
        105
    );
    begin(&mut panel, &editor);
    let run = current(&panel);
    let before = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 850
    });
    assert_eq!(cursor(&before), 0);
    run.send(json!({"command":"take_scene","scene":scene,"expected":before["scene"]["version"],"captures":{}}));
    let played = wait(run, |s| {
        s["scene"]["host_present"] == true
            && s["rundown"]["state"] == "playing"
            && cursor(s) > 57600
    });
    assert!(played["scene"]["renderer_pid"].is_number());
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
    println!(
        "Imported studio room: voice confirmed, {} script samples, no capture bindings",
        cursor(&played)
    );
}
