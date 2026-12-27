use super::*;
use egui::{Context, Event, Key, Modifiers, RawInput};
use serde_json::json;

fn status(seconds: u32, revision: u64) -> Value {
    json!({"state":"recording","run":4,"segment_video_ms":801,"replay":{
        "revision":revision,"seen_ms":9100,"seconds":seconds,"count":0,"bytes":500000,
        "ready":seconds>0,"available_ms":710,"saving":false
    }})
}
fn key(modifiers: Modifiers) -> Event {
    Event::Key {
        key: Key::F4,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
fn draw(
    ctx: &Context,
    panel: &mut Live,
    s: &Value,
    events: Vec<Event>,
    enabled: bool,
) -> (egui::FullOutput, Option<Request>) {
    let mut cmd = None;
    let out = ctx.run(
        RawInput {
            events,
            focused: true,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(edit) = panel.show(ui, Some("session"), s, enabled) {
                    cmd = Some(edit);
                }
            });
        },
    );
    (out, cmd)
}
fn click(ctx: &Context, panel: &mut Live, s: &Value, label: &str) -> Option<Request> {
    draw(ctx, panel, s, vec![], true);
    let pos = draw(ctx, panel, s, vec![], true)
        .0
        .shapes
        .into_iter()
        .find_map(|it| {
            if let egui::Shape::Text(text) = it.shape
                && text.galley.job.text == label
            {
                Some(text.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    let event = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let down = draw(
        ctx,
        panel,
        s,
        vec![Event::PointerMoved(pos), event(true)],
        true,
    )
    .1;
    draw(ctx, panel, s, vec![event(false)], true).1.or(down)
}

#[test]
fn explicit_enable_save_once_and_disable_follow_worker_revisions() {
    let ctx = Context::default();
    let mut panel = Live::default();
    assert!(
        draw(&ctx, &mut panel, &status(0, 0), vec![], true)
            .1
            .is_none()
    );
    let arm = click(&ctx, &mut panel, &status(0, 0), "开启缓存").unwrap();
    assert_eq!(arm.operation, Operation::Enable { seconds: 30 });
    assert_eq!((arm.run, arm.revision, arm.seen_ms), (4, 0, 9100));
    let active = status(30, 1);
    let save = click(&ctx, &mut panel, &active, "保存回放  F4").unwrap();
    assert_eq!(save.operation, Operation::Save);
    assert_eq!(save.revision, 1);
    assert!(click(&ctx, &mut panel, &active, "保存回放  F4").is_none());
    let off = click(&ctx, &mut panel, &status(30, 2), "关闭并清空").unwrap();
    assert_eq!(off.operation, Operation::Disable);
    assert_eq!(off.revision, 2);
}

#[test]
fn shortcut_requires_ready_current_recording_and_rejects_modifiers_and_held_keys() {
    let mut samples = vec![Value::Null, status(0, 0)];
    for state in [
        "paused",
        "waiting_keyframe",
        "finishing",
        "failed",
        "stopped",
    ] {
        let mut s = status(10, 1);
        s["state"] = json!(state);
        samples.push(s);
    }
    let mut saving = status(10, 1);
    saving["replay"]["saving"] = json!(true);
    samples.push(saving);
    let mut old = status(10, 1);
    old["replay"] = Value::Null;
    samples.push(old);
    for s in samples {
        assert!(
            draw(
                &Context::default(),
                &mut Live::default(),
                &s,
                vec![key(Modifiers::NONE)],
                true
            )
            .1
            .is_none()
        );
    }
    let mut panel = Live::default();
    let s = status(10, 1);
    assert!(
        draw(
            &Context::default(),
            &mut panel,
            &s,
            vec![key(Modifiers::ALT)],
            true
        )
        .1
        .is_none()
    );
    assert!(
        draw(
            &Context::default(),
            &mut panel,
            &s,
            vec![key(Modifiers::NONE)],
            false
        )
        .1
        .is_none()
    );
    let ctx = Context::default();
    assert_eq!(
        draw(&ctx, &mut panel, &s, vec![key(Modifiers::NONE)], true)
            .1
            .unwrap()
            .operation,
        Operation::Save
    );
    assert!(
        draw(
            &ctx,
            &mut panel,
            &status(10, 2),
            vec![key(Modifiers::NONE)],
            true
        )
        .1
        .is_none()
    );
}
