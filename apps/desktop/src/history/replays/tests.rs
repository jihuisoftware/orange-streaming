use super::*;
use orange_program::output::Platform;
use orange_sessions::{Journal, Launch, Target};
use serde_json::json;

#[test]
fn timecodes_round_trip_and_reject_invalid_fields() {
    assert_eq!(position(" "), Ok(None));
    for value in [0, 1, 120, 3_600_065, 999 * 3600000 + 3599999] {
        assert_eq!(position(&timestamp(value)), Ok(Some(value)));
    }
    assert_eq!(position("0:30:04.6"), Ok(Some(1804600)));
    assert_eq!(position("1:02:05.07"), Ok(Some(3725070)));
    for bad in [
        "1:00",
        "00:60:00",
        "0:0:02",
        "0:00:05.",
        "0:03:60",
        "1:02:03.0001",
        "-2:00:00",
        "0000:00:00",
        "１２:00:00",
    ] {
        assert_eq!(position(bad), Err(()));
    }
}

fn click(
    ctx: &egui::Context,
    panel: &mut Panel,
    record: &Record,
    id: &str,
    label: &str,
) -> Option<Request> {
    let mut saved = None;
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(740., 720.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(Action::Save(cmd)) = panel.list(ui, record, 1, id, true) {
                        saved = Some(cmd);
                    }
                });
            },
        )
    };
    draw(vec![]);
    let point = draw(vec![])
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == label
            {
                Some(t.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("Missing replay control {label}"));
    let event = |pressed| egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(vec![egui::Event::PointerMoved(point), event(true)]);
    draw(vec![event(false)]);
    saved
}

#[test]
fn draft_recovery_keeps_one_selection_and_ignores_late_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let spec = Launch {
        id: "c".repeat(32),
        room_id: 1,
        revision: 1,
        title: "test".into(),
        actor_key: "scene".into(),
    };
    let mut target = Target::new(
        "target-1".into(),
        "127.0.0.1".into(),
        "rtmp://127.0.0.1/live",
        "demo",
    );
    target.platform = Platform::Twitch;
    let mut log = Journal::begin_programme(
        dir.path(),
        &spec,
        "scene",
        "",
        &Default::default(),
        &[target],
    )
    .unwrap();
    let reporter = log.reporter();
    for generation in 1..=3 {
        reporter.observe(&json!({"cue":{"state":"thinking","generation":generation,
            "comment":{"target":1,"connection":3,"number":generation}}}));
        if generation < 3 {
            let reason = if generation == 1 {
                "operator"
            } else {
                "model_error"
            };
            reporter.observe(&json!({"cue":{"state":"awaiting_review","generation":generation,"draft_recovery":reason,"draft":"private"}}));
        }
        reporter.observe(&json!({"cue":{"state":"cancelled","generation":generation}}));
        reporter.observe(&json!({"cue":{"state":"awaiting_review","generation":generation,"draft_recovery":"operator"}}));
    }
    log.close("operator_stop").unwrap();
    let record = orange_sessions::record(dir.path(), 1, &spec.id).unwrap();
    assert_eq!(record.answers.len(), 3);
    assert!(
        record
            .answers
            .iter()
            .all(|a| a.state == "cancelled" && !a.manual && a.programme.is_none())
    );
    use orange_sessions::DraftRecovery;
    assert_eq!(record.answers[0].recovery, None);
    assert_eq!(record.answers[1].recovery, Some(DraftRecovery::ModelError));
    assert_eq!(record.answers[2].recovery, Some(DraftRecovery::Operator));
    let mut diag = vec![];
    orange_sessions::export(dir.path(), 1, &spec.id, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert!(
        text.contains("model_error_to_operator")
            && text.contains("model_to_operator")
            && !text.contains("private")
    );
}

#[test]
fn source_history_uses_the_frozen_notebook_and_keeps_the_first_binding() {
    use orange_program::{materials::Card, rundown::Rundown};
    let dir = tempfile::tempdir().unwrap();
    let spec = Launch {
        id: "b".repeat(32),
        room_id: 1,
        revision: 1,
        title: "test".into(),
        actor_key: "scene".into(),
    };
    let mut target = Target::new(
        "target-1".into(),
        "127.0.0.1".into(),
        "rtmp://127.0.0.1/live",
        "demo",
    );
    target.platform = Platform::Twitch;
    let mut sheet = Rundown::default();
    for id in 0..3 {
        sheet.materials.cards.push(Card {
            code: format!("item{id}"),
            title: format!("title{id}"),
            facts: format!("freeze-{id}"),
            approved: true,
            ..Default::default()
        });
    }
    let mut log =
        Journal::begin_programme(dir.path(), &spec, "scene", "", &sheet, &[target]).unwrap();
    sheet.materials.cards[2].facts = "changed".into();
    let reporter = log.reporter();
    for (generation, slots) in [
        (1, json!([1, 1])),
        (2, json!(null)),
        (3, json!([2, 0])),
        (3, json!([1])),
    ] {
        reporter.observe(
            &json!({"cue":{"state":"thinking","generation":generation,"picked_slots":slots,
            "comment":{"number":generation,"target":1,"connection":3}}}),
        );
    }
    log.close("operator_stop").unwrap();
    let record = orange_sessions::record(dir.path(), 1, &spec.id).unwrap();
    assert_eq!(record.answers.len(), 3);
    assert_eq!(record.answers[0].picked_slots, [2, 0]);
    assert!(
        record.answers[1..]
            .iter()
            .all(|a| a.picked_slots.is_empty())
    );
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel::default();
    click(
        &ctx,
        &mut panel,
        &record,
        &spec.id,
        "本条选答指定的资料 · 2 条",
    );
    let out = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            panel.list(ui, &record, 1, &spec.id, true);
        });
    });
    let lines = out
        .shapes
        .into_iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = s.shape {
                Some(t.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let facts = lines
        .iter()
        .filter(|s| s.starts_with("freeze-") || *s == "changed")
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(facts, ["freeze-2", "freeze-0"]);
    let mut bytes = vec![];
    orange_sessions::export(dir.path(), 1, &spec.id, &mut bytes).unwrap();
    let report = String::from_utf8(bytes).unwrap();
    assert!(!report.contains("freeze-") && !report.contains("picked_slots"));
}

#[test]
fn form_keeps_sources_separate_and_submits_the_displayed_answer() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let spec = Launch {
        id: "e".repeat(32),
        room_id: 1,
        revision: 1,
        title: "show".into(),
        actor_key: "scene".into(),
    };
    let mut target = Target::new(
        "target-1".into(),
        "127.0.0.1".into(),
        "rtmp://127.0.0.1/live",
        "demo",
    );
    target.platform = Platform::Youtube;
    let mut journal = Journal::begin(home, &spec, "scene", "", &[target]).unwrap();
    let writer = journal.reporter();
    for cue in [
        json!({"generation":7,"state":"thinking","comment":{"target":1,"number":5,"connection":3}}),
        json!({"generation":7,"state":"approved"}),
        json!({"generation":7,"state":"finished","start_sample_48k":48000,"samples":96000}),
    ] {
        writer.observe(&json!({"cue":cue}));
    }
    journal.close("operator_stop").unwrap();
    let record = orange_sessions::record(home, 1, &spec.id).unwrap();
    let ctx = egui::Context::default();
    let mut panel = Panel::default();
    let press = |p: &mut Panel, label| click(&ctx, p, &record, &spec.id, label);
    press(&mut panel, "登记回答回看");
    press(&mut panel, "平台回放");
    press(&mut panel, "看到画面");
    assert!(press(&mut panel, "保存回看结果").is_none());
    press(&mut panel, "只听到部分回答");
    let draft = panel.draft.as_mut().unwrap();
    draft.timecode = "1:00:01".into();
    draft.attachment.evidence = Some("ab".repeat(32));
    press(&mut panel, "受控收流录像");
    let draft = panel.draft.as_ref().unwrap();
    assert!(
        draft.picture.is_none()
            && draft.reply.is_none()
            && draft.attachment.evidence.is_none()
            && draft.timecode.is_empty()
    );
    press(&mut panel, "看到画面");
    press(&mut panel, "完整听到回答");
    panel.draft.as_mut().unwrap().timecode = "0:00:60".into();
    assert!(press(&mut panel, "保存回看结果").is_none());
    panel.draft.as_mut().unwrap().timecode = "0:00:02.05".into();
    let request = press(&mut panel, "保存回看结果").unwrap();
    assert_eq!(request.finding.position_ms, Some(2050));
    assert_eq!(request.finding.receiver, Receiver::ControlledReceiver);
    assert_eq!(request.finding.reply, Reply::Complete);
    assert_eq!(
        (
            request.key.number,
            request.key.generation,
            request.key.connection
        ),
        (5, 7, 3)
    );
    let receipt = orange_sessions::replay::save(home, &request).unwrap();
    let updated = orange_sessions::record(home, 1, &spec.id).unwrap();
    panel = Panel::default();
    for label in ["登记回答回看", "受控收流录像"] {
        click(&ctx, &mut panel, &updated, &spec.id, label);
    }
    assert_eq!(
        panel.draft.as_ref().unwrap().previous,
        Some(receipt.sequence)
    );
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            panel.list(ui, &updated, 1, "another-show", true);
        });
    });
    assert!(panel.draft.is_none());
}
