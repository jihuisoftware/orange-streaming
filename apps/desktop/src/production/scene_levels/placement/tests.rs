use super::*;
use orange_program::scene::live_layers::Source;
use serde_json::json;

fn status() -> Status {
    let views = CANVASES
        .into_iter()
        .map(|canvas| View {
            layer: 1,
            canvas,
            source: Source::Camera,
            overlay: false,
            animated: false,
            authored: Rect::FULL,
            current: Rect::FULL,
            target: Goal::Authored {},
            remaining_ms: 0,
        })
        .collect();
    Status {
        views,
        revision: 3,
        mix_revision: 4,
        ..Default::default()
    }
}
fn draft() -> Draft {
    Draft {
        target: Target {
            session: "studio".into(),
            version: 7,
            gate: 5,
            revision: 3,
        },
        mix_revision: 4,
        selected: (1, Canvas::Landscape),
        goals: Default::default(),
        levels: Default::default(),
        diagram: Default::default(),
        duration: 600,
        review: None,
        memory: None,
    }
}

#[test]
fn placement_review_keeps_the_two_canvases_independent_and_omits_unchanged_views() {
    let mut d = draft();
    let s = status();
    assert!(d.changes(&s).is_empty());
    let goal = Goal::Fixed {
        bounds: Rect {
            x: 650,
            y: 50,
            w: 300,
            h: 300,
        },
    };
    d.goals.insert(d.selected, goal);
    d.goals.insert((1, Canvas::Portrait), Goal::Authored {});
    let e = d.prepare(&s);
    assert_eq!(
        e.changes,
        [Change {
            layer: 1,
            canvas: Canvas::Landscape,
            goal
        }]
    );
    assert_eq!(
        (e.version, e.revision, e.mix_revision, e.gate, e.duration_ms),
        (7, 3, 4, 5, 600)
    );
}

#[test]
fn linked_placement_groups_two_sides_and_discards_stale_undo_levels() {
    let mut d = draft();
    let mut status = status();
    d.goals
        .insert(d.selected, Goal::Fixed { bounds: Rect::FULL });
    d.levels.insert(d.selected, 50);
    d.levels.insert((1, Canvas::Portrait), 0);
    let combined = d.prepare(&status);
    assert_eq!(combined.levels.len(), 1);
    let level = combined.levels[0];
    assert_eq!((level.landscape, level.portrait), (Some(50), Some(0)));
    assert_eq!(combined.changes.len(), 1);
    let wire = json!(combined);
    assert_eq!(wire["levels"][0]["portrait"], 0);
    status.previous = combined.changes.clone();
    d.undo(&status, &[level]);
    assert_eq!(d.prepare(&status), combined);
    d.undo(&status, &[]);
    let plain = d.prepare(&status);
    assert!(plain.levels.is_empty());
    assert!(json!(plain).get("levels").is_none());
    assert_eq!(serde_json::from_value::<Edit>(json!(plain)).unwrap(), plain);
    let mut unknown = json!(combined);
    unknown["levels"][0]["text"] = "private".into();
    assert!(serde_json::from_value::<Edit>(unknown).is_err());
}

#[test]
fn linked_placement_does_not_downgrade_a_review_when_support_disappears() {
    let mut d = draft();
    d.goals
        .insert(d.selected, Goal::Fixed { bounds: Rect::FULL });
    d.levels.insert(d.selected, 50);
    d.review = Some(d.prepare(&status()));
    let mut panel = Panel {
        open: true,
        draft: Some(d),
    };
    let scene = json!({"version":7,"pending":false,"placement":status()});
    let _ = egui::Context::default().run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(
                panel
                    .show(ui, Some("studio"), &scene, Some(5), true)
                    .is_none()
            );
        });
    });
    let draft = panel.draft.unwrap();
    assert!(draft.review.is_none() && draft.levels.is_empty() && draft.goals.is_empty());
}

#[test]
fn live_placement_confirmation_expires_on_output_or_visit_changes() {
    let ctx = egui::Context::default();
    let valid = json!({"version":7,"pending":false,"placement":status()});
    let mut d = draft();
    d.goals
        .insert(d.selected, Goal::Fixed { bounds: Rect::FULL });
    d.review = Some(d.prepare(&status()));
    let mut panel = Panel {
        open: true,
        draft: Some(d),
    };
    let mut show = |s: &Value, session: &str, gate, enabled| {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(panel.show(ui, Some(session), s, gate, enabled).is_none());
            });
        });
        panel.draft.as_ref().is_some_and(|d| d.review.is_some())
    };
    assert!(show(&valid, "studio", Some(5), true));
    assert!(!show(&valid, "studio", Some(6), true));
    for change in [
        "revision",
        "mix_revision",
        "pending",
        "version",
        "session",
        "standby",
        "disabled",
        "old_worker",
    ] {
        let mut d = draft();
        d.review = Some(d.prepare(&status()));
        panel.draft = Some(d);
        let mut s = valid.clone();
        match change {
            "version" => s["version"] = 8.into(),
            "revision" | "mix_revision" => s["placement"][change] = 8.into(),
            "pending" => s["placement"]["pending"] = true.into(),
            "old_worker" => s["placement"] = Value::Null,
            _ => {}
        }
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = if change == "session" {
                    "different"
                } else {
                    "studio"
                };
                assert!(
                    panel
                        .show(
                            ui,
                            Some(id),
                            &s,
                            (change != "standby").then_some(5),
                            change != "disabled"
                        )
                        .is_none()
                );
            });
        });
        assert!(
            panel.draft.as_ref().is_none_or(|d| d.review.is_none()),
            "{change}"
        );
    }
}

#[test]
fn placement_rejects_invalid_coordinates_before_painting_the_sketch() {
    let mut s = status();
    assert!(s.valid());
    s.views[0].current.x = u16::MAX;
    assert!(!s.valid());
    let mut s = status();
    s.views.push(s.views[0]);
    assert!(!s.valid());
}

#[test]
fn placement_drag_stages_only_on_release_and_escape_aborts() {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    let ctx = egui::Context::default();
    let mut diagram = Diagram::default();
    let original = Rect {
        x: 200,
        y: 200,
        w: 400,
        h: 400,
    };
    let mut frame = |events: Vec<Event>| {
        let mut result = None;
        let mut top = Pos2::ZERO;
        let _ = ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(600., 500.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    top = ui.cursor().min;
                    result = diagram.show(ui, false, original, original, &[]);
                });
            },
        );
        (result, top)
    };
    let (_, top) = frame(vec![]);
    let pos = |x: f32, y: f32| top + egui::vec2(368. * x, 207. * y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    let a = pos(0.4, 0.4);
    let b = pos(0.55, 0.57);
    let esc = Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::default(),
    };
    assert!(
        frame(vec![Event::PointerMoved(a), button(a, true)])
            .0
            .is_none()
    );
    assert!(frame(vec![Event::PointerMoved(b)]).0.is_none());
    assert!(frame(vec![esc]).0.is_none());
    assert!(frame(vec![button(b, false)]).0.is_none());
    for (start, end, expected) in [
        (
            a,
            b,
            Rect {
                x: 350,
                y: 370,
                ..original
            },
        ),
        (
            pos(0.6, 0.6),
            pos(0.8, 0.76),
            Rect {
                w: 600,
                h: 560,
                ..original
            },
        ),
    ] {
        assert!(
            frame(vec![Event::PointerMoved(start), button(start, true)])
                .0
                .is_none()
        );
        assert!(frame(vec![Event::PointerMoved(end)]).0.is_none());
        assert_eq!(frame(vec![button(end, false)]).0, Some(expected));
    }
}

#[test]
fn layout_memory_confirmation_expires_on_slot_replacement_or_lost_capability() {
    use orange_program::scene::live_layers::{
        Level, Row,
        placement::memory::{Action, Bank, Request, Shot},
    };
    let level = Level {
        original: 80,
        current: 7500,
        target: 50,
        remaining_ms: 100,
    };
    let mix = super::super::Status {
        revision: 4,
        rows: vec![Row {
            layer: 1,
            source: Source::Camera,
            overlay: false,
            landscape: Some(level),
            portrait: Some(level),
        }],
        ..Default::default()
    };
    let mut bank = Bank::default();
    let current = Shot::capture(&status(), &mix).unwrap();
    let mut moved = status();
    moved.views[0].target = Goal::Fixed {
        bounds: Rect {
            x: 20,
            y: 0,
            w: 980,
            h: 1000,
        },
    };
    bank.slots[0] = Shot::capture(&moved, &mix);
    let req = Request {
        version: 7,
        gate: 5,
        revision: 3,
        mix_revision: 4,
        memory_revision: 0,
        slot: 0,
        operation: Action::Recall { duration_ms: 600 },
    };
    let diff = bank.slots[0]
        .as_ref()
        .unwrap()
        .recall(&current, req)
        .unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert!(diff.levels.is_empty());
    let scene = json!({"version":7,"pending":false,"placement":status(),"layer_mix":mix,"placement_levels":{"version":1},"layout_memory":bank});
    let ctx = egui::Context::default();
    let reviewed = |scene: &Value| {
        let mut d = draft();
        d.memory = Some(req);
        let mut panel = Panel {
            open: true,
            draft: Some(d),
        };
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(
                    panel
                        .show(ui, Some("studio"), scene, Some(5), true)
                        .is_none()
                )
            });
        });
        panel.draft.and_then(|d| d.memory)
    };
    assert_eq!(reviewed(&scene), Some(req));
    let mut changed = scene.clone();
    changed["layout_memory"]["revision"] = 1.into();
    assert!(reviewed(&changed).is_none());
    for key in ["layout_memory", "placement_levels", "layer_mix"] {
        let mut old = scene.clone();
        old[key] = Value::Null;
        assert!(reviewed(&old).is_none());
    }
    let mut mismatched = status();
    mismatched.views.pop();
    let partial = Shot::capture(&mismatched, &mix).unwrap();
    assert!(partial.recall(&current, req).is_none());
}
