use super::*;
use crate::team::{call, endpoint};
use std::thread;

#[test]
#[ignore = "temporary PostgreSQL, local playout and operator credentials"]
fn native_team_alert_acknowledges_only_the_failed_target() {
    let base = std::env::var("ORANGE_TEST_TEAM_BASE").unwrap();
    let token = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Reply::Workspace(w) = rt
        .block_on(call(
            endpoint(&base).unwrap(),
            token.clone(),
            Action::Workspace,
        ))
        .unwrap()
    else {
        panic!("expected a workspace")
    };
    assert_eq!(w.member.role, Role::Operator);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel::default();
    let draw = |panel: &mut Panel, events: Vec<egui::Event>| {
        ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 800.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!panel.show(ui, &w, &base, &token));
                });
            },
        )
    };
    let click = |p: &mut Panel, label: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        let point = loop {
            draw(p, vec![]);
            let out = draw(p, vec![]);
            if p.pending.is_none()
                && let Some(pos) = out.shapes.iter().find_map(|item| {
                    if let egui::Shape::Text(text) = &item.shape
                        && text.galley.job.text.starts_with(label)
                    {
                        let rect = text.visual_bounding_rect().intersect(item.clip_rect);
                        if rect.is_positive() {
                            return Some(rect.center());
                        }
                    }
                    None
                })
            {
                break pos;
            }
            assert!(Instant::now() < deadline, "{label} {}", p.error);
            thread::sleep(Duration::from_millis(40));
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        draw(p, vec![egui::Event::PointerMoved(point), button(true)]);
        draw(p, vec![button(false)]);
    };
    click(&mut panel, "团队告警");
    let page = panel.page.as_ref().unwrap();
    assert_eq!((page.unread, page.active), (1, 1));
    let alert = &page.entries[0];
    assert_eq!(
        (alert.kind, alert.destination.as_str()),
        (Kind::Delivery, "out0")
    );
    let id = alert.id;
    let show = alert.show;
    click(&mut panel, "复盘本场");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("case.csv");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = draw(&mut panel, vec![]);
        if out.shapes.iter().any(
            |p| matches!(&p.shape,egui::Shape::Text(t) if t.galley.job.text.contains("合并重叠后")),
        ) {
            let snapshot = panel.review.check_copy(&file, id).unwrap();
            assert_eq!(snapshot.schedule, show);
            break;
        }
        assert!(Instant::now() < deadline, "show review did not load");
        thread::sleep(Duration::from_millis(35));
    }
    panel.review = Default::default();
    draw(&mut panel, vec![]);
    click(&mut panel, "确认知悉");
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        draw(&mut panel, vec![]);
        if panel
            .page
            .as_ref()
            .is_some_and(|p| p.unread == 0 && p.active == 1 && p.entries.is_empty())
        {
            break;
        }
        assert!(Instant::now() < until, "{}", panel.error);
        thread::sleep(Duration::from_millis(45));
    }
    click(&mut panel, "仍在发生");
    loop {
        draw(&mut panel, vec![]);
        if let Some(p) = &panel.page
            && p.filter == Filter::Active
            && !p.entries.is_empty()
        {
            let current = &p.entries[0];
            assert_eq!(current.id, id);
            assert_eq!(current.acknowledged_by, Some(w.member.id));
            assert!(current.resolution.is_none());
            break;
        }
        assert!(Instant::now() < until, "{}", panel.error);
        thread::sleep(Duration::from_millis(40));
    }
}

#[test]
fn alerts_preserve_scope_order_and_independent_states() {
    let entry = Entry {
        id: 9,
        room: 3,
        show: 7,
        generation: 1,
        kind: Kind::Delivery,
        destination: "out0".into(),
        opened_utc: "2026-12-28 01:00:00".into(),
        closed_utc: None,
        resolution: None,
        acknowledged_utc: None,
        acknowledged_by: None,
    };
    let mut page = Page {
        team: 4,
        member: 8,
        role: Role::Operator,
        filter: Filter::Unread,
        before: Some(10),
        active: 1,
        unread: 1,
        fresh: true,
        more: false,
        entries: vec![entry.clone()],
    };
    assert!(valid(&page, Filter::Unread, Some(10)));
    assert!(!valid(&page, Filter::Active, Some(10)));
    assert!(!valid(&page, Filter::Unread, None));
    page.entries.push(entry.clone());
    assert!(!valid(&page, Filter::Unread, Some(10)));
    page.entries.pop();
    let time = "2026-12-28 01:01:30".to_string();
    page.entries[0].closed_utc = Some(time.clone());
    assert!(!valid(&page, Filter::Unread, Some(10)));
    page.entries[0].resolution = Some(Resolution::Recovered);
    assert!(valid(&page, Filter::Unread, Some(10)));
    page.filter = Filter::Active;
    assert!(!valid(&page, Filter::Active, Some(10)));
    page.entries[0] = entry;
    page.entries[0].acknowledged_by = Some(8);
    page.entries[0].acknowledged_utc = Some(time);
    assert!(valid(&page, Filter::Active, Some(10)));
    page.filter = Filter::Unread;
    assert!(!valid(&page, Filter::Unread, Some(10)));
    page.filter = Filter::All;
    assert!(valid(&page, Filter::All, Some(10)));
    page.entries[0].kind = Kind::NoAudio;
    assert!(valid(&page, Filter::All, Some(10)));
    assert!(kind_label(page.entries[0].kind).contains("音频"));
    page.entries[0].destination = "rtmp://invalid".into();
    assert!(!valid(&page, Filter::All, Some(10)));
    page.entries[0].destination.clear();
    assert!(!valid(&page, Filter::All, Some(10)));
    assert_eq!(
        Action::Alerts {
            filter: Filter::All,
            before: None
        }
        .permission(),
        Role::Viewer
    );
    assert_eq!(
        Action::AcknowledgeAlert { id: 9 }.permission(),
        Role::Operator
    );
    assert!(Action::AcknowledgeAlert { id: 9 }.changes_data());
}
