use super::*;
use egui::{Context, Event, Key, Modifiers, RawInput};
use serde_json::json;

fn key(repeat: bool, shift: bool) -> Event {
    Event::Key {
        key: Key::F5,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: Modifiers {
            shift,
            ..Default::default()
        },
    }
}
fn draw(
    ui: &mut Live,
    session: &str,
    rec: &Value,
    event: Option<Event>,
    enabled: bool,
) -> Option<Request> {
    let ctx = Context::default();
    // egui derives repeat from the previous frame's held keys.
    if matches!(&event, Some(Event::Key { repeat: true, .. })) {
        let _ = ctx.run(
            RawInput {
                events: vec![key(false, false)],
                focused: true,
                ..Default::default()
            },
            |_| {},
        );
    }
    let mut mark = None;
    let _ = ctx.run(
        RawInput {
            events: event.into_iter().collect(),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |panel| {
                if let Some(edit) = ui.show(panel, Some(session), rec, enabled) {
                    mark = Some(edit);
                }
            });
        },
    );
    mark
}
fn current() -> Value {
    json!({"state":"recording","run":5,"parts":2,"segment_video_ms":1956,
        "bookmarks":{"version":13,"ready":true,"last":null}})
}
#[test]
fn f5_uses_a_single_fresh_snapshot_and_waits_for_commit() {
    let mut ui = Live {
        session: "show".into(),
        category: Category::Product,
        note: "local".into(),
        ..Default::default()
    };
    let mut rec = current();
    for event in [key(true, false), key(false, true)] {
        assert!(draw(&mut ui, "show", &rec, Some(event), true).is_none());
    }
    let mark = draw(&mut ui, "show", &rec, Some(key(false, false)), true).unwrap();
    assert_eq!(
        (mark.version, mark.run, mark.part, mark.seen_ms),
        (13, 5, 2, 1956)
    );
    assert_eq!(mark.category, Category::Product);
    assert_eq!(mark.note, "local");
    assert!(draw(&mut ui, "show", &rec, Some(key(false, false)), true).is_none());
    rec["bookmarks"] = json!({"version":14,"ready":false,"last":{"run":5,"part":2,"category":"product","at_ms":1980,"state":"saving"}});
    assert!(draw(&mut ui, "show", &rec, Some(key(false, false)), true).is_none());
    assert_eq!(ui.note, "local");
    rec["bookmarks"]["ready"] = json!(true);
    rec["bookmarks"]["last"]["state"] = json!("saved");
    draw(&mut ui, "show", &rec, None, true);
    assert!(ui.sent.is_none() && ui.note.is_empty());
    ui.note = "do not carry".into();
    let mark = draw(&mut ui, "other", &current(), Some(key(false, false)), true).unwrap();
    assert_eq!(mark.note, "");
    assert_eq!(mark.category, Category::Highlight);
}
#[test]
fn neither_keys_nor_a_stale_panel_can_mark_an_inactive_file() {
    for state in [
        "waiting_keyframe",
        "pausing",
        "paused",
        "finishing",
        "failed",
        "stopped",
    ] {
        let mut rec = current();
        rec["state"] = json!(state);
        assert!(
            draw(
                &mut Live::default(),
                "s",
                &rec,
                Some(key(false, false)),
                true
            )
            .is_none()
        );
    }
    for key_name in ["bookmarks", "segment_video_ms", "parts", "run"] {
        let mut rec = current();
        rec[key_name] = Value::Null;
        assert!(
            draw(
                &mut Live::default(),
                "s",
                &rec,
                Some(key(false, false)),
                true
            )
            .is_none()
        );
    }
    assert!(
        draw(
            &mut Live::default(),
            "s",
            &current(),
            Some(key(false, false)),
            false
        )
        .is_none()
    );
}
#[test]
fn ranges_clip_to_the_current_part_and_never_seek_past_a_recovered_tail() {
    let focus = Focus {
        number: 1,
        at_ms: 19230,
        before: 15,
        after: 5,
        bytes: 1100,
    };
    assert_eq!(focus.range(30000), Some(4230..24230));
    assert_eq!(focus.range(19700), Some(4230..19700));
    assert_eq!(focus.range(19000), None);
    assert_eq!(Focus { at_ms: 0, ..focus }.range(20000), Some(0..5000));
}
