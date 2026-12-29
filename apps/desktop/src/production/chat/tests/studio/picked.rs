//! Real desktop and worker with simulated provider events. The automatic
//! alias deliberately points to a different product than the chosen one.
use super::*;

#[test]
#[ignore = "Packaged workers, synthetic chat, local speech and FFmpeg receivers"]
fn explicit_sources_to_operator_review_and_archive() {
    exercise_sources(false, false)
}
#[test]
#[ignore = "Packaged workers, synthetic chat, local Ollama, speech and FFmpeg receivers"]
fn explicit_sources_to_model_review_and_archive() {
    exercise_sources(true, false)
}

#[test]
#[ignore = "local draft fixture, packaged workers, synthetic comments and two receivers"]
fn failed_comment_model_keeps_question_for_manual_review() {
    exercise_sources(true, true)
}

fn exercise_sources(model: bool, recover: bool) {
    use crate::production::chat::draft_fixture;
    let server = recover.then(|| draft_fixture::Server::start(false));
    let library = json!({"cards":[
        {"kind":"product","code":"DRAFT","title":"未审核商品","facts":"内部草稿","approved":false},
        {"kind":"product","code":"OLD","title":"琥珀杯","facts":"琥珀杯售价 78 元。","aliases":"这个","approved":true},
        {"kind":"product","code":"CUP","title":"青竹杯","facts":"青竹杯单价 39 元。","script":"青竹杯的价格是三十九元。","aliases":"only-private-token","approved":true},
        {"kind":"knowledge","code":"SHIP","title":"配送说明","facts":"本店提供自提服务。","approved":true}
    ]});
    let (dir, editor, mut panel, asset) = with_materials(
        if recover {
            "chosen-recovery"
        } else if model {
            "chosen-model"
        } else {
            "chosen-manual"
        },
        library,
    );
    let mut wide = add_target(
        &dir,
        &mut panel,
        Platform::Youtube,
        Canvas::Landscape,
        "youtube",
    );
    let mut tall = add_target(
        &dir,
        &mut panel,
        Platform::Twitch,
        Canvas::Portrait,
        "twitch",
    );
    let local = if recover {
        draft_fixture::MODEL.into()
    } else if model {
        std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap()
    } else {
        String::new()
    };
    let warm = if model && !recover {
        panel.speaker.warm_test(&local).as_millis()
    } else {
        0
    };
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let live = wait(run, |s| {
        connection(s, 1).is_some() && connection(s, 2).is_some()
    });
    let session = live["session_id"].as_str().unwrap().to_owned();
    take_scene(run, &live, &asset);
    let target = if model { 2 } else { 1 };
    let (tx, rx) = mpsc::channel(8);
    let src = panel.chat.sources.get_mut(&target).unwrap();
    src.video = "private-video".into();
    src.login = "private-owner".into();
    src.connect(Feed::new(rx).0);
    let question = "这个多少钱？请只说商品名称和单价，价格用阿拉伯数字。";
    let event = text("private-source-id", "author-private", question);
    if model {
        tx.try_send(Update::Twitch(Notice::Ready)).unwrap();
        tx.try_send(Update::Twitch(Notice::Event(
            page(vec![event]).events.pop().unwrap(),
        )))
        .unwrap();
    } else {
        tx.try_send(Update::Page(page(vec![event]))).unwrap();
    }
    let state = pump(&mut panel, |d, s| {
        d.rows().len() == 1 && s["scene"]["host_present"] == true && s["scene"]["pending"] == false
    });
    assert_eq!(state["answer_sources_version"], 1);
    let link = connection(&state, target).unwrap();
    assert_eq!(panel.chat.library.cards.len(), 3);
    assert_eq!(panel.chat.library.lookup(question, None)[0].code, "OLD");
    panel.chat.model = local;
    let mut changed = panel.chat.library.clone();
    changed.cards[1].facts.push_str("modified");
    let invalid = changed.pick(&[1, 2]).unwrap();
    let host = state["handoff"]["revision"].clone();
    let wrong = json!({"command":"prepare_answer","request_id":nonce().unwrap(),"host_revision":host,
        "comment":{"number":1,"connection":link,"target":target},"sources":invalid});
    assert!(
        panel
            .active
            .as_ref()
            .unwrap()
            .fixture_command(wrong)
            .is_err()
    );
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    click(&ctx, &mut panel, "观众评论 · 1 条待选 · 1 路已连接或授权中");
    click(&ctx, &mut panel, "指定资料…");
    click(&ctx, &mut panel, "商品 · CUP · 青竹杯");
    click(&ctx, &mut panel, "知识 · SHIP · 配送说明");
    let start = Instant::now();
    click(
        &ctx,
        &mut panel,
        if model {
            "按指定资料生成待审回答"
        } else {
            "按指定资料人工拟答"
        },
    );
    let pending = pump(&mut panel, |d, s| {
        assert!(
            start.elapsed() < Duration::from_secs(55),
            "selection timeout {}",
            d.note
        );
        s["cue"]["state"] == "awaiting_review" && s["cue"]["comment"]["number"] == 1
    });
    let draft_ms = start.elapsed().as_millis();
    assert_eq!(pending["cue"]["picked_slots"], json!([1, 2]));
    assert_eq!(pending["cue"]["comment"]["target"], target);
    if let Some(server) = &server {
        server.wait();
        assert_eq!(pending["cue"]["draft_recovery"], "model_error");
        assert_eq!(pending["cue"]["draft"], "");
        assert_eq!(pending["cue"]["material_refs"], json!(["CUP", "SHIP"]));
        assert!(!pending["cue"].to_string().contains("private-fixture-error"));
        assert_eq!(pending["dialogue_memory"]["turns"], 0);
        let duplicate = json!({"command":"take_draft","generation":pending["cue"]["generation"],
            "host_revision":host,"comment":pending["cue"]["comment"]});
        assert!(
            panel
                .active
                .as_ref()
                .unwrap()
                .fixture_command(duplicate)
                .is_err()
        );
    } else if model {
        assert_eq!(pending["cue"]["material_refs"], json!(["CUP", "SHIP"]));
        let reply = pending["cue"]["draft"].as_str().unwrap();
        assert!(
            reply.contains("青竹杯") && (reply.contains("39") || reply.contains("三十九")),
            "unexpected synthetic product answer: {reply}"
        );
        assert!(!reply.contains("琥珀杯") && !reply.contains("78") && !reply.contains("七十八"));
    } else {
        assert_eq!(pending["cue"]["draft"], "");
        assert!(pending["cue"]["material_refs"].is_null());
    }
    let inspect = draw(&ctx, &mut panel, vec![]);
    let shown = inspect
        .shapes
        .into_iter()
        .filter_map(|shape| {
            if let egui::Shape::Text(line) = shape.shape {
                Some(line.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for line in [question, "青竹杯单价 39 元。", "本店提供自提服务。"] {
        assert!(shown.iter().any(|s| s == line), "review lacks {line}");
    }
    for excluded in ["未审核商品", "琥珀杯售价 78 元。", "only-private-token"] {
        assert!(!shown.iter().any(|s| s.contains(excluded)));
    }
    if !model || recover {
        if recover {
            assert!(shown.iter().any(|s| s.contains("模型未能生成回答")));
        }
        click(&ctx, &mut panel, "填入话术");
    }
    thread::sleep(Duration::from_millis(420));
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["cue"]["state"],
        "awaiting_review"
    );
    click(&ctx, &mut panel, "批准并播报");
    let done = pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "finished"
    });
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(connection(&done, target), Some(link));
    thread::sleep(Duration::from_millis(550));
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let outputs = [
        dual::output(&dir.join("youtube.flv"), at, false),
        dual::output(&dir.join("twitch.flv"), at, true),
        dual::output(&videos[0], at, false),
    ];
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &session).unwrap();
    assert_eq!(log.answers.len(), 1);
    let entry = &log.answers[0];
    assert_eq!(entry.manual, !model);
    assert_eq!(
        entry.recovery,
        recover.then_some(orange_sessions::DraftRecovery::ModelError)
    );
    assert_eq!(entry.picked_slots, [1, 2]);
    assert_eq!(log.rundown.materials.cards[1].code, "CUP");
    assert_eq!(entry.state, "finished");
    assert!(entry.approved_ms.is_some() && entry.programme.is_some());
    assert_eq!(log.lost, 0);
    let mut raw = vec![];
    orange_sessions::export(&root, 1, &session, &mut raw).unwrap();
    let diag = String::from_utf8(raw).unwrap();
    check_private(&diag);
    if let Some(server) = server {
        server.wait();
        assert!(diag.contains("model_error_to_operator"));
        assert!(!diag.contains("private-fixture-error"));
    }
    for word in [
        question,
        "CUP",
        "SHIP",
        "青竹杯",
        "only-private-token",
        "picked_slots",
    ] {
        assert!(!diag.contains(word));
    }
    println!(
        "Chosen answer evidence {}",
        json!({"method":if recover {"model_error_to_operator"}else if model{"model"}else{"operator"},"selected_count":entry.picked_slots.len(),
        "warm_ms":warm,"draft_ms":draft_ms,"target":target,"voice_at_48k":at,"outputs":outputs,
        "stale_material_denied":true,"conflicting_alias_excluded":true,"original_and_facts_displayed":true,"approval_required":true,"redaction_checked":true,"memory_turns":0})
    );
}
