use super::*;
mod timer;
use serde_json::json;
fn feed() -> Value {
    json!({"version":7,"applied_version":7,"levels":Levels::default(),"switchable":true,
        "input_mute":{"last":{"revision":2,"sample_48k":1600,"input":"both","outcome":"muted",
            "locks":{"microphone":true,"system":true}},"pending":false,"through_48k":3200}})
}
#[test]
fn input_mute_confirmation_cannot_survive_changed_snapshot_or_cover() {
    let c = || Confirmation {
        capture: None,
        session: "fixture".into(),
        mix: 7,
        gate: 1,
        revision: 2,
        input: Input::System,
    };
    let mut panel = Panel::default();
    let ctx = egui::Context::default();
    let mut check = |id: &str, v: Value, gate, enabled, kept: bool| {
        panel.confirm = Some(c());
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(panel.show(ui, id, &v, gate, enabled, true).is_none());
            });
        });
        assert_eq!(panel.confirm.is_some(), kept);
    };
    check("fixture", feed(), Some(1), true, true);
    check("other", feed(), Some(1), true, false);
    check("fixture", feed(), Some(2), true, false);
    check("fixture", feed(), None, true, false);
    check("fixture", feed(), Some(1), false, false);
    for (key, value) in [
        ("switchable", json!(false)),
        ("input_mute", Value::Null),
        ("version", 8.into()),
        ("applied_version", 6.into()),
        ("input_change", json!({"state":"pending"})),
    ] {
        let mut m = feed();
        m[key] = value;
        check("fixture", m, Some(1), true, false);
    }
    let mut changed = feed();
    changed["input_mute"]["last"]["revision"] = 3.into();
    check("fixture", changed, Some(1), true, false);
}
#[test]
fn input_mute_shortcut_only_accepts_a_focused_unmodified_press() {
    use egui::{Key, Modifiers};
    for (focused, pressed, repeat, modifiers, want) in [
        (true, true, false, Modifiers::NONE, true),
        (true, true, true, Modifiers::NONE, false),
        (true, true, false, Modifiers::CTRL, false),
        (false, true, false, Modifiers::NONE, false),
        (true, false, false, Modifiers::NONE, false),
    ] {
        let ctx = egui::Context::default();
        if repeat {
            // egui derives repetition from the keys held on prior frames.
            let _ = ctx.run(
                egui::RawInput {
                    focused: true,
                    events: vec![egui::Event::Key {
                        key: Key::F3,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |_| {},
            );
        }
        let _ = ctx.run(
            egui::RawInput {
                focused,
                events: vec![egui::Event::Key {
                    key: Key::F3,
                    physical_key: None,
                    pressed,
                    repeat,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(
                        shortcut(ui),
                        want,
                        "focus={focused} pressed={pressed} repeat={repeat} modifiers={modifiers:?}"
                    )
                });
            },
        );
    }
}
