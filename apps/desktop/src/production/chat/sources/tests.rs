use super::*;
use crate::production::{
    Destination, Platform,
    chat::{
        Update,
        collector::Feed,
        tests::{page, text},
    },
};
use orange_program::materials::Card;
use serde_json::json;
use tokio::sync::mpsc;

fn fixture() -> (Desk, Value, RowId, mpsc::Sender<Update>) {
    let mut desk = Desk::new(
        &[Destination {
            platform: Platform::Youtube,
            ..Default::default()
        }],
        8,
    );
    let (tx, rx) = mpsc::channel(8);
    let source = desk.sources.get_mut(&1).unwrap();
    source.video = "private-room".into();
    source.connect(Feed::new(rx).0);
    let cards = (0..5)
        .map(|n| Card {
            code: format!("code{n}"),
            title: format!("商品{n}"),
            facts: format!("事实{n}"),
            script: format!("private script{n}"),
            approved: n != 4,
            ..Default::default()
        })
        .collect::<Vec<_>>();
    desk.bind_materials(&cards);
    let status = json!({"session_id":"s","source":"publishing","manual_answer_version":1,"answer_sources_version":1,
        "handoff":{"human":false,"pending":false,"revision":3},"standby":{"active":false,"pending":false,"revision":2},
        "scene":{"host_present":true,"renderer_pid":20,"pending":false,"version":1},
        "destinations":[{"destination":"target-1","enabled":true,"state":"sending","connection":27,"progress_age_ms":30}]});
    tx.try_send(Update::Page(page(vec![text(
        "first",
        "private-viewer",
        "这个多少钱？",
    )])))
    .unwrap();
    desk.poll(&status, false, |_| panic!());
    let row = desk.rows()[0].0;
    desk.open_picker(row, &status).unwrap();
    (desk, status, row, tx)
}

#[test]
fn staged_choices_are_bound_to_the_same_room_comment_scene_and_presenter() {
    for change in 0..10 {
        let (mut desk, mut status, _, _tx) = fixture();
        desk.picking.as_mut().unwrap().choose(1);
        match change {
            0 => status["session_id"] = json!("next"),
            1 => status["destinations"][0]["connection"] = json!(41),
            2 => status["handoff"]["revision"] = json!(4),
            3 => status["handoff"]["human"] = json!(true),
            4 => status["standby"]["active"] = json!(true),
            5 => status["scene"]["version"] = json!(2),
            6 => status["scene"]["renderer_pid"] = json!(15),
            7 => desk.sources.get_mut(&1).unwrap().poll_epoch += 1,
            8 => status["answer_sources_version"] = Value::Null,
            _ => desk.sources.get_mut(&1).unwrap().stop("closed"),
        }
        assert!(
            desk.submit_picks(&status, 3, AnswerMode::Operator, |_| panic!())
                .is_err()
        );
        assert!(desk.picking.is_none() && desk.answer.is_none());
        assert_eq!(desk.number, 8);
    }
}

#[test]
fn deleted_questions_discard_the_picker_without_claiming_a_turn() {
    let (mut desk, status, _, tx) = fixture();
    desk.picking.as_mut().unwrap().choose(0);
    tx.try_send(Update::Page(page(vec![
        json!({"id":"first","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
    ])))
    .unwrap();
    desk.poll(&status, false, |_| panic!());
    assert!(desk.rows().is_empty() && desk.picking.is_none() && desk.answer.is_none());
    assert_eq!(desk.number, 8);
}

#[test]
fn only_the_live_owner_can_redirect_a_pending_selection() {
    let (mut desk, mut s, _, _tx) = fixture();
    desk.model = "local".into();
    desk.picking.as_mut().unwrap().choose(1);
    let mut cmd = Value::Null;
    desk.submit_picks(&s, 3, AnswerMode::Model, |v| {
        cmd = v;
        true
    })
    .unwrap();
    s["cue"] = json!({"state":"thinking","generation":19,"comment":cmd["comment"],"picked_slots":[1],"draft_control":true});
    assert!(desk.take_draft(&s).is_none());
    desk.poll(&s, false, |_| panic!());
    let redirect = desk.take_draft(&s).unwrap();
    assert_eq!(
        redirect,
        json!({"command":"take_draft","generation":19,"host_revision":3,"comment":cmd["comment"]})
    );
    for (key, value) in [
        ("/cue/draft_control", json!(false)),
        ("/cue/picked_slots", json!([0])),
        ("/cue/state", json!("awaiting_review")),
        ("/cue/comment/number", json!(4)),
        ("/destinations/0/connection", json!(30)),
        ("/handoff/human", json!(true)),
        ("/standby/pending", json!(true)),
        ("/source", json!("stale")),
    ] {
        let mut changed = s.clone();
        *changed.pointer_mut(key).unwrap() = value;
        assert!(desk.take_draft(&changed).is_none(), "{key}");
    }
}

#[test]
fn submission_is_atomic_and_specific_to_a_single_question() {
    for mode in [AnswerMode::Operator, AnswerMode::Model] {
        let (mut desk, mut status, _, tx) = fixture();
        desk.model = "local".into();
        assert!(desk.submit_picks(&status, 3, mode, |_| panic!()).is_err());
        let p = desk.picking.as_mut().unwrap();
        for i in [1, 2, 0, 3] {
            p.choose(i);
        }
        assert_eq!(p.slots, [1, 2, 0]);
        p.choose(2);
        assert_eq!(p.slots, [1, 0]);
        p.filter = "hidden".into();
        assert!(desk.submit_picks(&status, 3, mode, |_| false).is_err());
        assert_eq!(desk.number, 8);
        assert!(desk.picking.is_some() && desk.rows().len() == 1);
        let mut wire = Value::Null;
        desk.submit_picks(&status, 3, mode, |cmd| {
            wire = cmd;
            true
        })
        .unwrap();
        assert!(desk.picking.is_none() && desk.rows().is_empty());
        assert_eq!(wire["sources"]["slots"], json!([1, 0]));
        assert_eq!(wire["question"].is_string(), mode == AnswerMode::Model);
        for word in ["private", "事实", "商品", "code1", "hidden"] {
            assert!(!wire.to_string().contains(word));
        }
        status["cue"] = json!({"comment":wire["comment"],"generation":12,"manual":mode==AnswerMode::Operator,
            "state":"awaiting_review","picked_slots":[1,0],"material_refs":["code1","code0"]});
        desk.poll(&status, false, |_| panic!());
        let editor = |s: &Value| {
            let mut allowed = false;
            let _ = egui::Context::default().run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    allowed = desk.answer_editor(ui, s, &mut String::new());
                });
            });
            allowed
        };
        assert!(editor(&status));
        status["cue"]["picked_slots"] = json!([0, 1]);
        assert!(!editor(&status));
        status["cue"]["picked_slots"] = json!([1, 0]);
        if mode == AnswerMode::Model {
            status["cue"]["material_refs"] = json!(["other"]);
            assert!(!editor(&status));
        }
        status["cue"]["state"] = json!("rejected");
        tx.try_send(Update::Page(page(vec![text("second", "next", "还有呢？")])))
            .unwrap();
        desk.poll(&status, false, |_| panic!());
        assert!(desk.answer.is_none());
        let next = desk.rows()[0].0;
        let mut next_cmd = Value::Null;
        desk.select_answer(next, &status, 3, mode, |cmd| {
            next_cmd = cmd;
            true
        })
        .unwrap();
        assert!(next_cmd.get("sources").is_none());
    }
}
