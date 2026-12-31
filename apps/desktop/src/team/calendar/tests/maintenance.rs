//! Drive the calendar controls, including role and node-revision changes.
use super::*;
use orange_program::team::maintenance::Report;

fn selected() -> Room {
    serde_json::from_value(
        json!({"id":7,"revision":4,"draft":{"title":"Demo","opening":"","rundown":{}}}),
    )
    .unwrap()
}
fn calendar(rev: i64) -> Calendar {
    serde_json::from_value(json!({
        "room":7,"capacity":2,"routes":[],"shows":[],
        "nodes":[{"node":8,"name":"source","route":11,"revision":rev,"draining":false,
        "hardware":{"arch":"test"},"workers":["local"],"last_seen":1,"slot_available":true}]
    }))
    .unwrap()
}
fn report() -> Report {
    serde_json::from_value(json!({
        "room":7,"node":8,"revision":3,"draining":false,"checked_at":1000,
        "active_total":1,"queued_total":0,
        "entries":[{"show":93,"room":7,"route":11,"generation":2,"starts":1,"ends":1200,
          "state":"sending","alternatives":1,"with_model":0,
          "suggestion":{"node":12,"name":"green","with_model":false},
          "old_worker":false,"pending_target":false,"obstacles":[]}]
    }))
    .unwrap()
}

#[test]
fn maintenance_check_is_not_a_transfer_or_a_drain_and_clears_on_change() {
    let room = selected();
    let mut e = Editor::default();
    e.apply(calendar(3));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let labels = |e: &mut Editor, role| {
        frame(&ctx, e, &room, role, vec![])
            .0
            .into_iter()
            .map(|(s, _)| s)
            .collect::<Vec<_>>()
    };
    assert!(act_as(&ctx, &mut e, &room, Role::Viewer, "播出节点与维护").is_none());
    for role in [Role::Viewer, Role::Operator] {
        assert!(!labels(&mut e, role).iter().any(|s| s == "检查维护影响"));
    }
    let press = |e: &mut Editor, label: &str| act_as(&ctx, e, &room, Role::Admin, label);
    assert!(matches!(
        press(&mut e, "检查维护影响"),
        Some(Action::NodeImpact {
            room: 7,
            node: 8,
            revision: 3
        })
    ));
    let mut wrong = report();
    wrong.node += 1;
    assert!(!e.receive_impact(wrong));
    assert!(!e.receive_impact(report()));
    assert!(matches!(
        press(&mut e, "检查维护影响"),
        Some(Action::NodeImpact { .. })
    ));
    assert!(e.receive_impact(report()));
    let suggestion = |s: &String| s.contains("建议核对 green");
    assert!(labels(&mut e, Role::Admin).iter().any(suggestion));
    e.maintenance.expire();
    let expired = labels(&mut e, Role::Admin);
    assert!(expired.iter().any(|s| s.contains("快照已过期")));
    assert!(!expired.iter().any(suggestion));
    assert!(matches!(
        press(&mut e, "定位本场"),
        Some(Action::BrowseCalendar {
            room: 7,
            page: SchedulePage::Exact { id: 93 }
        })
    ));
    assert!(matches!(
        press(&mut e, "刷新维护检查"),
        Some(Action::NodeImpact { .. })
    ));
    assert!(e.receive_impact(report()));
    e.apply(calendar(4));
    assert!(!labels(&mut e, Role::Admin).iter().any(suggestion));
    e.apply(calendar(3));
    press(&mut e, "检查维护影响");
    assert!(e.receive_impact(report()));
    assert!(!labels(&mut e, Role::Operator).iter().any(suggestion));
    assert!(!labels(&mut e, Role::Admin).iter().any(suggestion));
}

#[test]
#[ignore = "temporary PostgreSQL service and an isolated team admin"]
fn native_operator_inspects_node_impact_without_changing_policy() {
    operator(false)
}

#[test]
#[ignore = "isolated PostgreSQL maintenance overlap fixture and packaged team service"]
fn native_operator_compares_maintenance_windows() {
    operator(true)
}

fn operator(overlap: bool) {
    let url =
        super::super::super::endpoint(&std::env::var("ORANGE_TEST_TEAM_BASE").unwrap()).unwrap();
    let key = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
    let id = std::env::var("ORANGE_TEST_NODE_ROOM")
        .unwrap()
        .parse::<i64>()
        .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let api = |op| {
        rt.block_on(super::super::super::call(url.clone(), key.clone(), op))
            .unwrap()
    };
    let Reply::Room(room) = api(Action::Room { id }) else {
        panic!("room")
    };
    let Reply::Calendar(cal) = api(Action::Calendar { room: id }) else {
        panic!("calendar")
    };
    let mut e = Editor::default();
    e.apply(cal);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let press = |e: &mut Editor, label: &str| act_as(&ctx, e, &room, Role::Admin, label);
    press(&mut e, "播出节点与维护");
    let action = press(&mut e, "检查维护影响").unwrap();
    assert!(matches!(action, Action::NodeImpact { .. }));
    let Reply::NodeImpact(data) = api(action) else {
        panic!("missing impact")
    };
    if overlap {
        assert_eq!((data.active_total, data.queued_total), (1, 3));
        assert!(!data.draining && e.receive_impact(data));
        let labels = |e: &mut Editor| {
            frame(&ctx, e, &room, Role::Admin, vec![])
                .0
                .into_iter()
                .map(|(s, _)| s)
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(labels(&mut e).contains("最多同时 4 场"));
        assert!(press(&mut e, "查看整场分配").is_none());
        assert!(press(&mut e, "冲突与未算定").is_none());
        let blocked = labels(&mut e);
        assert!(blocked.contains("整场冲突组 1") && !blocked.contains("D-overlap"));
        assert!(press(&mut e, "全部场次").is_none());
        assert!(press(&mut e, "查看整场分配").is_none());
        assert!(press(&mut e, "最大缺口").is_none());
        let worst = labels(&mut e);
        assert!(worst.contains("还缺 2 个独立节点") && worst.contains("最少还缺 1 个"));
        assert!(press(&mut e, "只看相关场次").is_none());
        assert_eq!(labels(&mut e).matches(" · 场次 #").count(), 3);
        assert!(press(&mut e, "下一时段").is_none());
        assert_eq!(labels(&mut e).matches(" · 场次 #").count(), 2);
        assert!(
            matches!(press(&mut e,"定位本场"),Some(Action::BrowseCalendar{room,..}) if room==id)
        );
        return;
    }
    assert_eq!(data.active_total, 2);
    assert_eq!(data.queued_total, 1);
    assert!(!data.draining && e.receive_impact(data));
    let (labels, op) = frame(&ctx, &mut e, &room, Role::Admin, vec![]);
    assert!(op.is_none());
    assert!(
        labels
            .iter()
            .any(|(s, _)| s.contains("独立备用节点建议 · 2/2"))
    );
    assert!(press(&mut e, "收起检查结果").is_none());
}

#[test]
fn whole_show_view_separates_changes_conflicts_and_unknowns_and_expires() {
    let room = selected();
    let mut e = Editor::default();
    e.apply(calendar(3));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let press = |e: &mut Editor, label: &str| act_as(&ctx, e, &room, Role::Admin, label);
    let labels = |e: &mut Editor| {
        frame(&ctx, e, &room, Role::Admin, vec![])
            .0
            .into_iter()
            .map(|(s, _)| s)
            .collect::<Vec<_>>()
            .join(" ")
    };
    press(&mut e, "播出节点与维护");
    press(&mut e, "检查维护影响");
    let mut data = report();
    data.entries[0].alternatives = 2;
    for show in [94, 95, 96, 97] {
        let mut entry = data.entries[0].clone();
        entry.show = show;
        entry.starts = 1050;
        entry.state = orange_program::team::maintenance::State::Upcoming;
        entry.suggestion = None;
        data.entries.push(entry);
    }
    data.queued_total = 4;
    data.coverage = Some(
        serde_json::from_value(json!({
            "peak_demand":5,"excluded":0,"gaps":[],
            "continuity":{"placements":[
                {"show":93,"target":{"node":13,"name":"amber","with_model":false}},
                {"show":94,"target":{"node":12,"name":"green","with_model":false}}],
                "conflicts":[[95,96]],"unresolved":[97]}
        }))
        .unwrap(),
    );
    assert!(e.receive_impact(data.clone()));
    assert!(labels(&mut e).contains("1 组冲突，涉及 2 场"));
    assert!(press(&mut e, "查看整场分配").is_none());
    let all = labels(&mut e);
    assert!(
        all.contains("整场建议 amber") && all.contains("原在播建议 green"),
        "{all}"
    );
    assert!(all.contains("此节点未确认优先模型"));
    assert!(press(&mut e, "只看在播差异").is_none());
    let changed = labels(&mut e);
    assert!(changed.contains("场次 #93") && !changed.contains("场次 #94"));
    assert!(press(&mut e, "冲突与未算定").is_none());
    let issues = labels(&mut e);
    assert!(
        issues.contains("场次 #95") && !issues.contains("场次 #93") && issues.contains("场次 #97")
    );
    assert!(press(&mut e, "全部场次").is_none());
    e.maintenance.expire();
    let old = labels(&mut e);
    assert!(
        old.contains("快照已过期") && !old.contains("整场建议") && !old.contains("查看整场分配")
    );
    press(&mut e, "刷新维护检查");
    data.queued_total = 129;
    assert!(e.receive_impact(data));
    assert!(!labels(&mut e).contains("整场分配"));
}

#[test]
fn maintenance_overlap_navigation_filters_the_right_shows_and_expires() {
    let room = selected();
    let mut e = Editor::default();
    e.apply(calendar(3));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let press = |e: &mut Editor, label: &str| act_as(&ctx, e, &room, Role::Admin, label);
    let labels = |e: &mut Editor| {
        frame(&ctx, e, &room, Role::Admin, vec![])
            .0
            .into_iter()
            .map(|(s, _)| s)
            .collect::<Vec<_>>()
            .join(" ")
    };
    press(&mut e, "播出节点与维护");
    press(&mut e, "检查维护影响");
    let mut r = report();
    assert!(r.coverage.is_none());
    for id in [94, 95] {
        let mut entry = r.entries[0].clone();
        entry.show = id;
        entry.state = orange_program::team::maintenance::State::Upcoming;
        entry.suggestion = None;
        entry.starts = if id == 94 { 1010 } else { 1060 };
        entry.ends = 1120;
        r.entries.push(entry);
    }
    r.queued_total = 2;
    r.coverage=Some(serde_json::from_value(json!({"peak_demand":3,"excluded":0,"gaps":[
        {"starts":1010,"ends":1060,"demand":2,"missing":1,"minimum_missing":0,"without_candidate":0,"involved":[93,94]},
        {"starts":1060,"ends":1120,"demand":3,"missing":2,"minimum_missing":1,"without_candidate":1,"involved":[93,94,95]}
    ]})).unwrap());
    assert!(e.receive_impact(r.clone()));
    let initial = labels(&mut e);
    assert!(initial.contains("最多同时 3 场") && initial.contains("本时段最少还缺 0 个"));
    assert!(press(&mut e, "只看相关场次").is_none());
    let first = labels(&mut e);
    assert!(first.contains("场次 #94") && !first.contains("场次 #95"));
    assert!(press(&mut e, "最大缺口").is_none());
    let worst = labels(&mut e);
    assert!(worst.contains("时段 2 / 2") && worst.contains("场次 #95"));
    press(&mut e, "上一时段");
    assert!(labels(&mut e).contains("时段 1 / 2"));
    press(&mut e, "下一时段");
    assert!(labels(&mut e).contains("时段 2 / 2"));
    press(&mut e, "上一时段");
    e.maintenance.expire();
    let expired = labels(&mut e);
    assert!(
        expired.contains("快照已过期")
            && !expired.contains("最大缺口")
            && expired.contains("场次 #95")
    );
    press(&mut e, "刷新维护检查");
    r.queued_total = 129;
    assert!(e.receive_impact(r));
    let partial = labels(&mut e);
    assert!(partial.contains("结果不完整") && !partial.contains("最多同时"));
}
