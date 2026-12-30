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
        },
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
