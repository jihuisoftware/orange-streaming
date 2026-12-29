//! Exercise the actual calendar buttons. An inspection cannot create a
//! booking nonce, even when the service reports a clear window.
use super::*;
mod maintenance;
use serde_json::json;

fn frame(
    ctx: &egui::Context,
    editor: &mut Editor,
    room: &Room,
    role: Role,
    events: Vec<egui::Event>,
) -> (Vec<(String, egui::Pos2)>, Option<Action>) {
    let mut op = None;
    let output = ctx.run(
        egui::RawInput {
            focused: true,
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(980., 1370.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                op = editor.show(ui, room, role, &mut String::new(), "", "");
            });
        },
    );
    let labels = output
        .shapes
        .into_iter()
        .filter_map(|shape| {
            if let egui::Shape::Text(label) = shape.shape {
                let rect = label.visual_bounding_rect().intersect(shape.clip_rect);
                if rect.is_positive() {
                    return Some((label.galley.job.text.clone(), rect.center()));
                }
            }
            None
        })
        .collect();
    (labels, op)
}

fn act_as(
    ctx: &egui::Context,
    editor: &mut Editor,
    room: &Room,
    role: Role,
    label: &str,
) -> Option<Action> {
    let (labels, none) = frame(ctx, editor, room, role, vec![]);
    assert!(none.is_none());
    let pos = labels.into_iter().find(|v| v.0 == label).unwrap().1;
    let press = |pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    assert!(frame(ctx, editor, room, role, press(true)).1.is_none());
    frame(ctx, editor, room, role, press(false)).1
}
fn act(ctx: &egui::Context, editor: &mut Editor, room: &Room, label: &str) -> Option<Action> {
    act_as(ctx, editor, room, Role::Operator, label)
}
fn click(ctx: &egui::Context, editor: &mut Editor, room: &Room, label: &str) -> Action {
    act(ctx, editor, room, label).unwrap()
}

#[test]
fn preference_is_explicit_and_scoped_to_the_current_booking() {
    let room: Room = serde_json::from_value(
        json!({"id":7,"revision":4,"draft":{"title":"Test","opening":"","rundown":{}}}),
    )
    .unwrap();
    let mut editor = Editor {
        immediate: true,
        ..Default::default()
    };
    editor.apply(serde_json::from_value(json!({"room":7,"capacity":2,"routes":[{"id":11,"name":"Test route","online":true}],"shows":[]})).unwrap());
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let toggle = "本次优先由已安装该模型的执行端开播";
    let submit = "提交已保存版本 4 的播出排期";
    editor.draft_changed(true);
    let (unsaved, action) = frame(&ctx, &mut editor, &room, Role::Operator, vec![]);
    assert!(action.is_none());
    assert!(
        !unsaved
            .iter()
            .any(|(label, _)| label == submit || label == "检查排期条件")
    );
    assert!(
        unsaved
            .iter()
            .any(|(label, _)| label.contains("未提交的团队草稿"))
    );
    editor.draft_changed(false);
    let (empty, _) = frame(&ctx, &mut editor, &room, Role::Operator, vec![]);
    assert!(!empty.iter().any(|(label, _)| label == toggle));
    assert!(act(&ctx, &mut editor, &room, "完整本地标签，例如 demo:3b").is_none());
    frame(
        &ctx,
        &mut editor,
        &room,
        Role::Operator,
        vec![egui::Event::Text("fixture:3b".into())],
    );
    let Action::CheckBooking { check } = click(&ctx, &mut editor, &room, "检查排期条件")
    else {
        panic!()
    };
    assert_eq!(check.model, "fixture:3b");
    let Action::Book { booking: original } = click(&ctx, &mut editor, &room, submit) else {
        panic!()
    };
    assert!(original.preferred_model.is_none());
    assert!(
        serde_json::to_value(&original)
            .unwrap()
            .get("preferred_model")
            .is_none()
    );
    assert!(act(&ctx, &mut editor, &room, toggle).is_none());
    let Action::Book { booking: preferred } = click(&ctx, &mut editor, &room, submit) else {
        panic!()
    };
    assert_ne!(original.request_id, preferred.request_id);
    assert_eq!(preferred.preferred_model.as_deref(), Some("fixture:3b"));
    editor.invalidate_check();
    assert_eq!(
        editor.check.preferred_model().as_deref(),
        Some("fixture:3b")
    );
    let Action::Book { booking: repeat } = click(&ctx, &mut editor, &room, submit) else {
        panic!()
    };
    assert_eq!(repeat.request_id, preferred.request_id);
    editor.minutes += 1;
    let Action::Book { booking: changed } = click(&ctx, &mut editor, &room, submit) else {
        panic!()
    };
    assert!(changed.preferred_model.is_none());
    assert!(act(&ctx, &mut editor, &room, toggle).is_none());
    editor.ack();
    assert!(editor.check.preferred_model().is_none());
}

#[test]
fn calendar_checks_are_optional_and_never_submit_or_replace_a_pending_booking() {
    let room: Room = serde_json::from_value(json!({"id":7,"revision":4,
        "draft":{"title":"Test","opening":"","rundown":{}}}))
    .unwrap();
    let mut editor = Editor {
        immediate: true,
        ..Default::default()
    };
    editor.apply(serde_json::from_value(json!({"room":7,"capacity":2,"routes":[{"id":11,"name":"Test route","online":true}],"shows":[]})).unwrap());
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let (labels, _) = frame(&ctx, &mut editor, &room, Role::Viewer, vec![]);
    assert!(!labels.iter().any(|(label, _)| label == "检查排期条件"));
    let Action::CheckBooking { check } = click(&ctx, &mut editor, &room, "检查排期条件")
    else {
        panic!("unexpected booking")
    };
    assert!(editor.request.is_none());
    assert_eq!(check.room, 7);
    assert_eq!(check.route, 11);
    assert_eq!(check.start, 0);
    let report:preflight::Report=serde_json::from_value(json!({"request":check,"checked_at":1,
        "starts":1,"ends":1801,"outputs":2,"capacity":2,"peak":1,"issues":[],
        "estimate":{"month":"1970-01","committed_fen":55,"additional_fen":33,"budget_fen":200,"deny_over_budget":true},
        "workers":[{"node":1,"name":"A","obstacles":[],"model":null}],
        "primary_complete":true,"backup_complete":null,"actor_complete":null,
        "needs_capture":false,"presenter":true,"named_voice":false})).unwrap();
    assert!(editor.receive_check(report.clone()));
    let (labels, op) = frame(&ctx, &mut editor, &room, Role::Operator, vec![]);
    assert!(op.is_none() && editor.request.is_none());
    assert!(labels.iter().any(|(s, _)| s.contains("预计增加 33 分")));
    let Action::Book { booking } = click(&ctx, &mut editor, &room, "提交已保存版本 4 的播出排期")
    else {
        panic!()
    };
    assert!(check.matches(&booking));
    assert_eq!(booking.request_id.len(), 32);
    let _ = click(&ctx, &mut editor, &room, "检查排期条件");
    editor.minutes += 1;
    let (labels, _) = frame(&ctx, &mut editor, &room, Role::Operator, vec![]);
    assert!(!labels.iter().any(|(s, _)| s.contains("预计增加")));
    assert!(!editor.receive_check(report));
    assert_eq!(editor.request.unwrap().request_id, booking.request_id);
}

#[test]
fn administrator_must_select_then_confirm_a_different_node_for_this_generation() {
    let room: Room = serde_json::from_value(
        json!({"id":7,"revision":4,"draft":{"title":"Demo","opening":"","rundown":{}}}),
    )
    .unwrap();
    let current = |generation: i32, receipt: serde_json::Value| {
        serde_json::from_value::<Calendar>(json!({
        "room":7,"capacity":2,"routes":[],"shows":[{"id":91,"runner":"fixture","room":7,"route":11,"revision":3,
            "title":"Frozen","starts":1,"ends":3600,"starts_utc":"","ends_utc":"","state":"sending",
            "attempts":generation,"sent":true,"transfer":receipt}]
    })).unwrap()
    };
    let mut editor = Editor::default();
    editor.apply(current(2, serde_json::Value::Null));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for role in [Role::Viewer, Role::Operator] {
        let (labels, action) = frame(&ctx, &mut editor, &room, role, vec![]);
        assert!(action.is_none());
        assert!(labels.iter().all(|(s, _)| s != "检查可迁移节点"));
    }
    let press = |e: &mut Editor, label: &str| act_as(&ctx, e, &room, Role::Admin, label);
    assert!(matches!(
        press(&mut editor, "检查可迁移节点"),
        Some(Action::TransferOptions {
            id: 91,
            generation: 2
        })
    ));
    let options = transfer::Options {
        show: 91,
        generation: 2,
        source: "north".into(),
        targets: vec![transfer::Target {
            node: 41,
            name: "south".into(),
            eligible: 1,
            with_model: 0,
        }],
    };
    editor.transfer_options(options.clone());
    assert!(press(&mut editor, "迁移到 south…").is_none());
    let confirm = "确认迁移并重连输出";
    let Some(Action::TransferShow { request: first }) = press(&mut editor, confirm) else {
        panic!()
    };
    let Some(Action::TransferShow { request: retry }) = press(&mut editor, confirm) else {
        panic!()
    };
    assert_eq!(first, retry);
    assert_eq!((first.show, first.generation, first.target), (91, 2, 41));
    let pending = json!({"id":17,"show":91,"room":7,"generation":2,"source":"north","target":"south","target_node":41,"phase":"waiting","requested_ms":1000});
    editor.apply(current(2, pending.clone()));
    assert!(matches!(
        press(&mut editor, "取消本次节点迁移"),
        Some(Action::CancelTransfer {
            id: 91,
            generation: 2,
            transfer: 17
        })
    ));
    let mut finishing = pending;
    finishing["phase"] = "releasing".into();
    editor.apply(current(2, finishing));
    let (labels, _) = frame(&ctx, &mut editor, &room, Role::Admin, vec![]);
    assert!(
        labels
            .iter()
            .all(|(s, _)| s != "取消本次节点迁移" && s != confirm)
    );
    editor.apply(current(3, serde_json::Value::Null));
    editor.transfer_options(options);
    let (labels, _) = frame(&ctx, &mut editor, &room, Role::Admin, vec![]);
    assert!(
        !labels
            .iter()
            .any(|(s, _)| s.contains("south") || s == confirm)
    );
}

fn checked_series(plan: &series::Plan, blocked: bool) -> series::Report {
    let price = json!({"month":"2032-05","committed_fen":0,"additional_fen":37,"budget_fen":500,"deny_over_budget":true});
    let later = plan
        .following
        .iter()
        .enumerate()
        .map(|(i, start)| {
            let issues = if blocked && i == 1 {
                vec!["target_conflict"]
            } else {
                vec![]
            };
            json!({"starts":start,"peak":0,"issues":issues,"estimate":price})
        })
        .collect::<Vec<_>>();
    serde_json::from_value(json!({"plan":plan,"first":{
        "request":plan.first,"checked_at":plan.first.start-1000,"starts":plan.first.start,
        "ends":plan.first.start+plan.first.duration_secs,"outputs":2,"capacity":2,"peak":0,
        "issues":[],"estimate":price,"workers":[],"needs_capture":false,"presenter":true,"named_voice":false
    },"later":later})).unwrap()
}

#[test]
fn calendar_checks_every_start_and_retries_the_same_confirmed_series() {
    let room: Room = serde_json::from_value(
        json!({"id":7,"revision":4,"draft":{"title":"Series","opening":"","rundown":{}}}),
    )
    .unwrap();
    let mut e = Editor {
        start: "2032-05-10 13:15:00".to_owned(),
        ..Default::default()
    };
    e.apply(serde_json::from_value(json!({"room":7,"capacity":2,"routes":[{"id":11,"name":"Route","online":true}],"shows":[]})).unwrap());
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let labels = |e: &mut Editor, role| {
        frame(&ctx, e, &room, role, vec![])
            .0
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    assert!(!labels(&mut e, Role::Viewer).iter().any(|t| t == "重复排期"));
    assert!(act(&ctx, &mut e, &room, "重复排期").is_none());
    let submit = "确认提交全部 3 场";
    let visible = labels(&mut e, Role::Operator);
    assert!(
        !visible
            .iter()
            .any(|t| t == submit || t.contains("提交已保存版本"))
    );
    let check = |e: &mut Editor| {
        let Action::CheckSeries { plan } = click(&ctx, e, &room, "检查全部场次") else {
            panic!()
        };
        plan
    };
    let daily = check(&mut e);
    assert_eq!(daily.following.len(), 2);
    assert!(local_time(daily.following[1]).starts_with("2032-05-12 13:15:00"));
    assert!(e.receive_series(checked_series(&daily, true)));
    assert!(!labels(&mut e, Role::Operator).iter().any(|t| t == submit));
    assert!(act(&ctx, &mut e, &room, "每周").is_none());
    let weekly = check(&mut e);
    assert!(local_time(weekly.following[1]).starts_with("2032-05-24 13:15:00"));
    assert!(!e.receive_series(checked_series(&daily, false)));
    let request = check(&mut e);
    assert!(e.receive_series(checked_series(&request, false)));
    assert!(e.request.is_none());
    let Action::BookSeries { plan, request_id } = click(&ctx, &mut e, &room, submit) else {
        panic!()
    };
    assert_eq!(plan, weekly);
    e.invalidate_check();
    let Action::BookSeries {
        plan: again,
        request_id: key,
    } = click(&ctx, &mut e, &room, "重试原批次")
    else {
        panic!()
    };
    assert_eq!(key, request_id);
    assert_eq!(again, plan);
    e.minutes += 1;
    assert!(
        !labels(&mut e, Role::Operator)
            .iter()
            .any(|t| t == submit || t == "重试原批次")
    );
    let edited = check(&mut e);
    assert!(e.receive_series(checked_series(&edited, false)));
    e.draft_changed(true);
    assert!(!labels(&mut e, Role::Operator).iter().any(|t| t == submit));
    e.draft_changed(false);
    assert!(!labels(&mut e, Role::Operator).iter().any(|t| t == submit));
    e.immediate = true;
    assert!(
        !labels(&mut e, Role::Operator)
            .iter()
            .any(|t| t == "重复排期" || t == "检查全部场次")
    );
}

#[test]
fn calendar_finds_old_shows_and_fences_retime_and_cancel_buttons() {
    let room: Room = serde_json::from_value(
        json!({"id":7,"revision":9,"draft":{"title":"Latest","opening":"","rundown":{}}}),
    )
    .unwrap();
    let date = Local::now()
        .date_naive()
        .succ_opt()
        .unwrap()
        .and_hms_opt(12, 30, 0)
        .unwrap();
    let start = Local
        .from_local_datetime(&date)
        .single()
        .unwrap()
        .timestamp();
    let shown = |revision: i64, attempts: i32| {
        serde_json::from_value::<Calendar>(json!({
            "room":7,"page":{"kind":"recent","before":140},"more":true,"capacity":2,"routes":[],
            "shows":[{"id":91,"room":7,"route":11,"runner":"","revision":3,"title":"Frozen",
                "starts":start,"ends":start+3600,"starts_utc":"","ends_utc":"","state":"queued",
                "attempts":attempts,"sent":false,"time_revision":revision,"series_number":2}]
        }))
        .unwrap()
    };
    let mut e = Editor::default();
    e.apply(shown(2, 0));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let label = "调整开播时间…";
    let visible = |e: &mut Editor, role: Role, target: &str| {
        frame(&ctx, e, &room, role, vec![])
            .0
            .iter()
            .any(|(s, _)| s == target)
    };
    assert!(!visible(&mut e, Role::Viewer, label));
    assert!(matches!(
        act_as(&ctx, &mut e, &room, Role::Viewer, "查看同批次"),
        Some(Action::BrowseCalendar {
            room: 7,
            page: SchedulePage::Series { id: 91 }
        })
    ));
    assert!(matches!(
        click(&ctx, &mut e, &room, "更早 50 场"),
        Action::BrowseCalendar {
            page: SchedulePage::Recent { before: Some(91) },
            ..
        }
    ));
    assert!(act(&ctx, &mut e, &room, "场次编号").is_none());
    frame(
        &ctx,
        &mut e,
        &room,
        Role::Operator,
        vec![egui::Event::Text("91".into())],
    );
    assert!(matches!(
        click(&ctx, &mut e, &room, "查找场次"),
        Action::BrowseCalendar {
            page: SchedulePage::Exact { id: 91 },
            ..
        }
    ));
    assert!(act(&ctx, &mut e, &room, label).is_none());
    assert!(!visible(&mut e, Role::Operator, "确认本场改期"));
    let original = date.format("%Y-%m-%d %H:%M:%S").to_string();
    assert!(act(&ctx, &mut e, &room, &original).is_none());
    let selected = date + chrono::Duration::minutes(10);
    let text = selected.format("%Y-%m-%d %H:%M:%S").to_string();
    frame(
        &ctx,
        &mut e,
        &room,
        Role::Operator,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Paste(text),
        ],
    );
    let Action::Reschedule {
        id,
        expected,
        start: new,
    } = click(&ctx, &mut e, &room, "确认本场改期")
    else {
        panic!()
    };
    assert_eq!((id, expected, new), (91, 2, start + 600));
    e.apply(shown(3, 0));
    assert!(!visible(&mut e, Role::Operator, "确认本场改期"));
    assert!(act(&ctx, &mut e, &room, "取消排期").is_none());
    assert!(matches!(
        click(&ctx, &mut e, &room, "确认取消排期或停止播出"),
        Action::StopBooking {
            id: 91,
            expected: Some(3)
        }
    ));
    e.apply(shown(3, 1));
    assert!(!visible(&mut e, Role::Operator, label));
    assert!(!visible(&mut e, Role::Operator, "确认取消排期或停止播出"));
    assert!(matches!(
        e.refresh(7),
        Action::BrowseCalendar {
            page: SchedulePage::Recent { before: Some(140) },
            ..
        }
    ));
}
