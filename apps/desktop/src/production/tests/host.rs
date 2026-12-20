//! The independent desk controls a real local recorder with no device bindings.
use super::*;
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
    run.begin_question(
        s["handoff"]["revision"].as_u64().unwrap() + revision,
        s["scene"]["version"].as_u64().unwrap() + scene,
        s["cue"]["generation"].as_u64().unwrap_or(0) + generation,
    )
    .unwrap()
    .recv_timeout(Duration::from_secs(3))
    .unwrap()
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
    current(&panel).send(json!({"command":"take_scene","scene":scene,"expected":initial["scene"]["version"],"captures":{}}));
    let first = wait(current(&panel), |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > 72000
    });
    assert!(first["scene"]["renderer_pid"].is_number());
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
