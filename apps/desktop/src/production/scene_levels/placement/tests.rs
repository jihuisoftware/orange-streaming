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
        diagram: Default::default(),
        duration: 600,
        review: None,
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
