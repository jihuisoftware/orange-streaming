use super::manual::{click, held};
use super::*;

#[test]
#[ignore = "packaged local recording, built-in avatar and Mandarin synthesis"]
fn local_rehearsal_withdraws_reviews_and_records_only_approved_speech() {
    speech(false)
}

#[test]
#[ignore = "isolated studio, generated comments and local Mandarin presenter"]
fn comment_hold_rehearsal_releases_only_one_approved_voice() {
    speech(true)
}

fn speech(held_review: bool) {
    let (dir, editor, mut panel, asset) = setup_offline(if held_review {
        "held-voice"
    } else {
        "practice-voice"
    });
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
            && s["card"]["practice"]["link"].is_i64()
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    take_scene(run, &initial, &asset);
    pump(&mut panel, |d, s| {
        d.sources.contains_key(&0)
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|st| st.animation_time = 0.);
    click(&ctx, &mut panel, "模拟评论排练 · 0 条待选");
    if held_review {
        click(&ctx, &mut panel, "评论暂存");
        click(&ctx, &mut panel, "评论包含的词，最多 32 字");
        super::manual::draw(&ctx, &mut panel, vec![egui::Event::Text("小猫".into())]);
        click(&ctx, &mut panel, "添加暂存词");
    }
    click(&ctx, &mut panel, "模拟提问 · 小猫");
    if held_review {
        assert!(panel.chat.rows().is_empty());
        assert!(panel.chat.shortlist().is_empty());
        assert_eq!(panel.chat.sources[&0].inbox.hold.rows.len(), 1);
        for label in ["移入待选…", "取消暂存操作", "略过暂存…", "确认略过暂存"]
        {
            click(&ctx, &mut panel, label);
        }
        assert!(panel.chat.sources[&0].inbox.hold.rows.is_empty());
        assert!(panel.chat.rows().is_empty());
        for label in ["模拟提问 · 小猫", "移入待选…", "确认移入待选", "评论暂存"]
        {
            click(&ctx, &mut panel, label);
        }
        assert_eq!(panel.chat.rows().len(), 1);
        assert_eq!(panel.chat.number, 0);
    }
    for label in ["加入候选", "人工拟答"] {
        click(&ctx, &mut panel, label);
    }
    let first = held(&mut panel, 1);
    assert_eq!(first["cue"]["comment"]["target"], 0);
    click(&ctx, &mut panel, "填入话术");
    click(&ctx, &mut panel, "撤回全部模拟评论");
    pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "cancelled"
    });
    assert!(
        panel
            .active
            .as_ref()
            .unwrap()
            .fixture_command(json!({
                "command":"review","host_revision":first["handoff"]["revision"],
                "generation":first["cue"]["generation"],"text":"stale private text"
            }))
            .is_err()
    );
    for label in ["2 号", "模拟提问 · 试播杯", "人工拟答"] {
        click(&ctx, &mut panel, label);
    }
    held(&mut panel, 2);
    click(&ctx, &mut panel, "填入话术");
    click(&ctx, &mut panel, "批准并播报");
    let done = pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "finished"
    });
    assert_eq!(done["cue"]["utterance"], manual::LINE);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    thread::sleep(Duration::from_millis(600));
    stop(&mut panel);
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let output = verify(&videos[0], at);
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&home, 1, &session).unwrap();
    assert_eq!(log.lost, 0);
    assert!(log.outputs.is_empty() && log.answers.is_empty());
    let mut diag = Vec::new();
    orange_sessions::export(&home, 1, &session, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    check_private(&diag);
    for marker in [
        "小猫",
        "practice-1",
        "practice-2",
        "comment_selected",
        manual::LINE,
    ] {
        assert!(!diag.contains(marker));
    }
    let count = log
        .events
        .iter()
        .filter(|e| e.2 == "practice_question")
        .count();
    assert_eq!(count, 2);
    eprintln!(
        "Rehearsal speech evidence {}",
        json!({"held_review":held_review,"output":output,"approved_start_sample":at,
        "questions":count,"withdrawn":1,"stale_review_rejected":true,
        "platform_answers":log.answers.len(),"destinations":log.outputs.len(),"lost":log.lost})
    );
}

#[test]
#[ignore = "packaged local scene with a reserved loopback address"]
fn deferred_publishing_refuses_rehearsal_before_connecting() {
    let (_dir, editor, mut panel, asset) = setup_offline("reserved-no-practice");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut dest = destination(
        &listener.local_addr().unwrap().to_string(),
        Canvas::Landscape,
    );
    dest.platform = Platform::Youtube;
    panel.destinations.push(dest);
    panel.defer_publish = true;
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
    });
    take_scene(run, &initial, &asset);
    let ready = wait(run, |s| {
        s["scene"]["renderer_pid"].is_number() && s["scene"]["pending"] == false
    });
    panel.chat.tick(&ready, run);
    assert_eq!(ready["destinations"].as_array().unwrap().len(), 1);
    assert!(ready["card"]["practice"].is_null() && !panel.chat.sources.contains_key(&0));
    let request = json!({"command":"prepare_answer","request_id":nonce().unwrap(),
        "host_revision":ready["handoff"]["revision"],
        "comment":{"number":1,"target":0,"connection":4294967297_i64}});
    assert!(run.fixture_command(request).is_err());
    let spec = orange_program::scene::card::Spec {
        title: orange_program::scene::card::PRACTICE_QUESTION.into(),
        text: "Local only".into(),
        ..Default::default()
    };
    let edit = json!({"command":"show_card","edit":{"id":nonce().unwrap(),
        "scene":ready["scene"]["version"],"gate":ready["standby"]["revision"],
        "expected":ready["card"]["revision"],"issued_ms":ready["card"]["now_ms"],
        "origin":{"target":0,"connection":4294967297_i64},"spec":spec}});
    assert!(run.fixture_command(edit).is_err());
    assert!(run.state().snapshot["card"]["id"].is_null());
    stop(&mut panel);
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    eprintln!(
        "Rehearsal reservation evidence {}",
        json!({"destinations":1,"connections":0,"forged_selection_rejected":true,"forged_card_rejected":true})
    );
}
