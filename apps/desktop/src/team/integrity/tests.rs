use super::*;
use crate::team::{Action, Reply, call};
use orange_program::team::{Member, RoomSummary, SceneVersion};
use serde_json::json;

fn fixture() -> (Workspace, Room) {
    let mut room: Room = serde_json::from_value(json!({"id":1,"revision":3,
        "draft":{"title":"test","opening":"","rundown":{}}}))
    .unwrap();
    room.scene = Some(SceneVersion {
        digest: "c".repeat(64),
        name: "fixture".into(),
        bytes: 1024,
        layers: 1,
        media_files: 0,
        host: None,
        needs_capture: false,
    });
    let workspace = Workspace {
        id: 2,
        name: "fixture".into(),
        member: Member {
            id: 5,
            name: "operator".into(),
            role: Role::Operator,
            active: true,
        },
        rooms: vec![RoomSummary {
            id: 1,
            title: "fixture".into(),
            revision: 3,
        }],
    };
    (workspace, room)
}

fn report() -> Report {
    Report {
        selection: Selection {
            team: 2,
            room: 1,
            revision: 3,
            booking: None,
        },
        readiness: None,
        checked_at: 1000,
        primary: Some(Outcome::Verified),
        backup: None,
        actor: None,
    }
}

#[test]
fn package_check_drops_old_responses_on_revision_member_and_permission_changes() {
    let (mut s, r) = fixture();
    let mut panel = Panel::default();
    assert!(panel.bind(&s, &r));
    let (tx, rx) = oneshot::channel();
    panel.running = Some((Instant::now(), rx));
    s.rooms[0].revision += 1;
    assert!(!panel.bind(&s, &r));
    assert!(tx.is_closed());
    s.rooms[0].revision = 3;
    assert!(panel.bind(&s, &r));
    panel.result = Some(report());
    s.member.id += 1;
    assert!(panel.bind(&s, &r));
    assert!(panel.result.is_none());
    panel.result = Some(report());
    s.member.role = Role::Viewer;
    assert!(!panel.bind(&s, &r));
    assert!(panel.result.is_none());
}

#[test]
fn package_check_rejects_wrong_or_partial_results() {
    let (s, r) = fixture();
    let mut panel = Panel::default();
    assert!(panel.bind(&s, &r));
    for bad in [
        Report {
            primary: None,
            ..report()
        },
        Report {
            selection: Selection {
                team: 8,
                ..report().selection
            },
            ..report()
        },
        Report {
            selection: Selection {
                revision: 4,
                ..report().selection
            },
            ..report()
        },
        Report {
            actor: Some(Outcome::Verified),
            ..report()
        },
    ] {
        let (tx, rx) = oneshot::channel();
        panel.running = Some((Instant::now(), rx));
        tx.send(Ok(bad)).unwrap();
        assert!(!panel.poll(&r));
        assert!(panel.result.is_none() && !panel.note.is_empty());
    }
    let mut raw = json!(report());
    raw["path"] = "private".into();
    assert!(serde_json::from_value::<Report>(raw).is_err());
}

#[test]
fn queued_check_is_cleared_by_retime_claim_and_role_loss_but_not_draft_edits() {
    use orange_program::team::package_check::Readiness;
    let (mut ws, _) = fixture();
    let mut cal: Calendar = serde_json::from_value(json!({"room":1,"routes":[],"capacity":2,
        "shows":[{"id":91,"room":1,"route":11,"runner":"","revision":2,"title":"Frozen",
            "starts":1500,"ends":2700,"starts_utc":"","ends_utc":"","state":"queued",
            "attempts":0,"sent":false,"time_revision":0}]}))
    .unwrap();
    let key = Selection::queued(ws.id, &cal.shows[0]).unwrap();
    let mut panel = Booked::default();
    panel.reconcile(&ws, Some(&cal));
    let mut report = Report {
        selection: key,
        primary: None,
        checked_at: 1100,
        readiness: Some(Readiness {
            checked_at: 1102,
            ready_nodes: 1,
            ready_workers: 2,
            with_model: None,
            obstacles: vec![],
        }),
        actor: None,
        backup: None,
    };
    assert!(report.matches_show(ws.id, &cal.shows[0]));
    assert!(!report.matches(ws.id, &fixture().1));
    report.readiness.as_mut().unwrap().ready_nodes = 3;
    assert!(!report.matches_show(ws.id, &cal.shows[0]));
    report.readiness.as_mut().unwrap().ready_nodes = 1;
    panel.panel.scope = Some((key, ws.member.id));
    panel.panel.result = Some(report);
    ws.rooms[0].revision += 1;
    assert!(!panel.reconcile(&ws, Some(&cal)));
    assert!(panel.panel.result.is_some());
    cal.shows[0].time_revision = Some(2);
    panel.reconcile(&ws, Some(&cal));
    assert!(panel.panel.result.is_none());
    let (tx, rx) = oneshot::channel();
    panel.panel.scope = Some((
        Selection::queued(ws.id, &cal.shows[0]).unwrap(),
        ws.member.id,
    ));
    panel.panel.running = Some((Instant::now(), rx));
    cal.shows[0].attempts = 1;
    panel.reconcile(&ws, Some(&cal));
    assert!(tx.is_closed());
    assert!(Selection::queued(ws.id, &cal.shows[0]).is_none());
    cal.shows[0].attempts = 0;
    cal.shows[0].time_revision = None;
    assert!(Selection::queued(ws.id, &cal.shows[0]).is_none());
    ws.member.role = Role::Viewer;
    panel.reconcile(&ws, Some(&cal));
    assert!(panel.operator.is_none());
}

#[test]
#[ignore = "matching packaged service with a disposable queued booking"]
fn native_operator_rechecks_the_frozen_show() {
    let base = std::env::var("ORANGE_TEST_TEAM_BASE").unwrap();
    let url = endpoint(&base).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    let token = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
    let id = std::env::var("ORANGE_TEST_PACKAGE_ROOM")
        .unwrap()
        .parse()
        .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let api = |op| rt.block_on(call(url.clone(), token.clone(), op)).unwrap();
    let Reply::Workspace(ws) = api(Action::Workspace) else {
        panic!("workspace")
    };
    let Reply::Room(room) = api(Action::Room { id }) else {
        panic!("room")
    };
    let Reply::Calendar(cal) = api(Action::Calendar { room: id }) else {
        panic!("calendar")
    };
    assert_eq!((cal.shows[0].revision, room.revision), (3, 5));
    let label = format!("复查待播场次 #{}", cal.shows[0].id);
    let mut editor = crate::team::calendar::Editor::default();
    editor.apply(cal);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut draw = |events| {
        let output = ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(980., 1700.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!editor.check_access(&ws));
                    assert!(
                        editor
                            .show(ui, &room, ws.member.role, &mut String::new(), &base, &token)
                            .is_none()
                    );
                });
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    draw(vec![]);
    let pos = draw(vec![])
        .into_iter()
        .find(|(s, _)| *s == label)
        .unwrap()
        .1;
    for pressed in [true, false] {
        draw(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let labels = draw(vec![]);
        if labels
            .iter()
            .any(|(s, _)| s.contains("空闲匹配 2 个进程 / 1 个节点"))
        {
            for text in [
                "主场景 · 内容校验通过",
                "备用场景 · 内容校验通过",
                "团队角色 · 内容校验通过",
                "版本 3 · 存储快照",
                "其中已报告优先模型的进程 1 个",
            ] {
                assert!(
                    labels.iter().any(|(s, _)| s.contains(text)),
                    "missing {text}"
                );
            }
            break;
        }
        assert!(Instant::now() < until, "no frozen worker result");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "disposable PostgreSQL and team service provided by the tenancy fixture"]
fn native_operator_verifies_saved_packages() {
    let base = std::env::var("ORANGE_TEST_TEAM_BASE").unwrap();
    let url = endpoint(&base).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    let token = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
    let id = std::env::var("ORANGE_TEST_PACKAGE_ROOM")
        .unwrap()
        .parse()
        .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let api = |op| rt.block_on(call(url.clone(), token.clone(), op)).unwrap();
    let Reply::Workspace(workspace) = api(Action::Workspace) else {
        panic!("workspace")
    };
    let Reply::Room(room) = api(Action::Room { id }) else {
        panic!("room")
    };
    let mut panel = Panel::default();
    let ctx = egui::Context::default();
    let draw = |panel: &mut Panel, events| {
        let output = ctx.run(
            egui::RawInput {
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!panel.show(ui, &workspace, &room, &base, &token));
                });
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let pos = draw(&mut panel, vec![])
        .into_iter()
        .find(|(s, _)| s == "校验已保存素材包")
        .unwrap()
        .1;
    for pressed in [true, false] {
        draw(
            &mut panel,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let labels = draw(&mut panel, vec![]);
        if panel.result.is_some() {
            for name in ["主场景", "备用场景", "团队角色"] {
                assert!(
                    labels
                        .iter()
                        .any(|(s, _)| *s == format!("{name} · 内容校验通过"))
                );
            }
            break;
        }
        assert!(
            Instant::now() < until && panel.note.is_empty(),
            "{}",
            panel.note
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}
