//! No provider or viewer. Use a recording and click the same operator
//! controls that a live presenter uses, then decode the resulting speech.
mod outputs;
use super::manual::click;
use super::*;
use crate::production::chat::draft_fixture;

#[test]
#[ignore = "packaged worker, Mandarin voice and FFmpeg"]
fn guided_manual_rejects_stale_approval_and_records_only_reviewed_words() {
    exercise(None);
}

#[test]
#[ignore = "local model fixture on an unused loopback port and packaged workers"]
fn guided_model_uses_only_explicit_facts_before_review() {
    exercise(Some("success"));
}

#[test]
#[ignore = "simulated local model failure and packaged workers"]
fn guided_model_failure_preserves_the_same_approved_sources() {
    exercise(Some("failure"));
}

#[test]
#[ignore = "delayed local model fixture and packaged workers"]
fn guided_operator_takes_over_the_pending_draft() {
    exercise(Some("take"));
}

fn exercise(model: Option<&str>) {
    let fixture = model.map(|case| {
        if case == "success" {
            draft_fixture::Server::guided()
        } else {
            draft_fixture::Server::start(case == "take")
        }
    });
    let line = "试播杯的售价是三十九元，欢迎到店自提。";
    let library = json!({"cards":[
        {"kind":"product","code":"DRAFT","title":"未审草稿","facts":"private-draft","approved":false},
        {"kind":"product","code":"OLD","title":"错误商品","aliases":"这个","facts":"青色外套","approved":true},
        {"kind":"product","code":"CUP-17","title":"试播杯","facts":"试播杯售价 39 元。","aliases":"private-alias","script":line,"approved":true},
        {"kind":"knowledge","code":"SHIP-24","title":"配送说明","facts":"提供自提服务。","approved":true}
    ]});
    let (dir, editor, mut panel, asset) =
        with_materials(&format!("guided-{}", model.unwrap_or("manual")), library);
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 800
    });
    let session = initial["session_id"].as_str().unwrap().to_string();
    take_scene(run, &initial, &asset);
    let ready = pump(&mut panel, |_, s| {
        s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
            && s["scene"]["host_present"] == true
    });
    assert_eq!(ready["material_qa"]["version"], 1);
    assert_eq!(
        ready["material_qa"]["catalog"],
        panel.chat.library.broadcast_digest()
    );
    assert_eq!(panel.chat.library.cards.len(), 3);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let select = |p: &mut Panel| {
        for label in [
            "指定资料问答",
            "商品 · CUP-17 · 试播杯",
            "知识 · SHIP-24 · 配送说明",
        ] {
            click(&ctx, p, label);
        }
    };
    let pending = |p: &mut Panel| {
        let deadline = Instant::now() + Duration::from_secs(10);
        pump(p, |_, s| {
            assert!(
                Instant::now() < deadline,
                "no guided review, state {}",
                s["cue"]["state"]
            );
            s["cue"]["state"] == "awaiting_review" && s["cue"]["guide"].is_object()
        })
    };
    select(&mut panel);
    if model.is_some() {
        for (hint, value) in [
            ("输入本次问题（人工拟答可留空）", "这个多少钱？"),
            ("本机模型名称（可选）", draft_fixture::MODEL),
        ] {
            click(&ctx, &mut panel, hint);
            manual::draw(&ctx, &mut panel, vec![egui::Event::Text(value.into())]);
        }
        click(&ctx, &mut panel, "按资料生成待审回答");
        fixture.as_ref().unwrap().wait();
        if model == Some("take") {
            pump(&mut panel, |_, s| s["cue"]["state"] == "thinking");
            click(&ctx, &mut panel, "停止生成，转人工拟答");
        }
    } else {
        click(&ctx, &mut panel, "按资料人工拟答");
        let old = pending(&mut panel);
        click(&ctx, &mut panel, "丢弃回答");
        pump(&mut panel, |_, s| s["cue"]["state"] == "rejected");
        assert!(panel.active.as_ref().unwrap().fixture_command(json!({"command":"review","text":"private-stale",
            "host_revision":old["handoff"]["revision"],"guide":old["cue"]["guide"],"generation":old["cue"]["generation"]})).is_err());
        select(&mut panel);
        click(&ctx, &mut panel, "按资料人工拟答");
    }
    let draft = pending(&mut panel);
    let cue = &draft["cue"];
    assert_eq!(cue["material_refs"], json!(["CUP-17", "SHIP-24"]));
    assert_eq!(cue["picked_slots"], json!([1, 2]));
    assert!(cue["comment"].is_null() && !cue.to_string().contains("private-"));
    assert_eq!(draft["dialogue_memory"]["turns"], 0);
    match model {
        Some("success") => assert_eq!(cue["draft"], "待审核样稿，试播杯售价 39 元。"),
        Some("failure") => assert_eq!(cue["draft_recovery"], "model_error"),
        Some("take") => assert_eq!(cue["draft_recovery"], "operator"),
        _ => assert_eq!(cue["manual"], true),
    }
    let run = panel.active.as_ref().unwrap();
    let review = json!({"command":"review","text":"private-invalid","generation":cue["generation"],"host_revision":draft["handoff"]["revision"]});
    assert!(run.fixture_command(review.clone()).is_err());
    let mut altered = review;
    altered["guide"] = cue["guide"].clone();
    altered["guide"]["sources"] = json!(panel.chat.library.pick(&[0]).unwrap());
    assert!(run.fixture_command(altered).is_err());
    thread::sleep(Duration::from_millis(450));
    assert_eq!(run.state().snapshot["cue"]["state"], "awaiting_review");
    click(
        &ctx,
        &mut panel,
        if model == Some("success") {
            "替换为话术"
        } else {
            "填入话术"
        },
    );
    click(&ctx, &mut panel, "批准资料答复并播报");
    let done = pump(&mut panel, |_, s| s["cue"]["state"] == "finished");
    assert_eq!(done["cue"]["utterance"], line);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(done["dialogue_memory"]["revision"], 0);
    let sample = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    thread::sleep(Duration::from_millis(600));
    stop(&mut panel);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let output = verify(&files[0], sample);
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let record = orange_sessions::record(&home, 1, &session).unwrap();
    assert!(record.answers.is_empty() && record.outputs.is_empty() && record.lost == 0);
    let events = record
        .events
        .iter()
        .filter(|e| e.2 == "material_question")
        .count();
    assert_eq!(events, if model.is_some() { 1 } else { 2 });
    let mut diag = vec![];
    orange_sessions::export(&home, 1, &session, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    for hidden in [
        line,
        "CUP-17",
        "SHIP-24",
        "这个多少钱",
        "待审核样稿",
        "private-",
        "试播杯",
        "青色外套",
    ] {
        assert!(!text.contains(hidden));
    }
    eprintln!(
        "Guided desk evidence {}",
        json!({"case":model.unwrap_or("manual"),"events":events,"memory_turns":0,"destinations":0,
        "picks":2,"review_binding_checked":true,"export_private":true,"approved_sample":sample,"output":output})
    );
}
