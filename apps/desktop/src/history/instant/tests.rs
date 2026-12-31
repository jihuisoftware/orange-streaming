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
fn postroll_controls_use_fresh_revisions_and_cannot_race_immediate_save() {
    let ctx = Context::default();
    let mut panel = Live::default();
    let mut s = status(10, 3);
    let has =
        |p: &mut Live, s: &Value, label: &str| {
            draw(&ctx, p, s, vec![], true).0.shapes.iter().any(
                |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.job.text==label),
            )
        };
    assert!(!has(&mut panel, &s, "再录 2 秒"));
    s["replay"]["postroll_version"] = 1.into();
    assert!(!has(&mut panel, &s, "再录 10 秒"));
    let arm = click(&ctx, &mut panel, &s, "再录 2 秒").unwrap();
    assert_eq!(arm.operation, Operation::SaveAfter { seconds: 2 });
    assert_eq!((arm.run, arm.revision), (4, 3));
    assert!(click(&ctx, &mut panel, &s, "再录 5 秒").is_none());
    s["replay"]["collecting"] = json!({"before_ms":710,"remaining_ms":1000});
    s["replay"]["saving"] = true.into();
    s["replay"]["revision"] = 4.into();
    assert!(
        draw(&ctx, &mut panel, &s, vec![key(Modifiers::NONE)], true)
            .1
            .is_none()
    );
    let cancel = click(&ctx, &mut panel, &s, "取消延后保存").unwrap();
    assert_eq!(cancel.operation, Operation::CancelAfter);
    assert_eq!(cancel.revision, 4);
    assert!(!has(&mut panel, &s, "再录 2 秒"));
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

fn saved_status(number: u32) -> Value {
    let path = std::env::temp_dir().join(format!("Orange-Replay-0-0-{number:04}-00.mp4"));
    let mut s = status(30, u64::from(number) + 1);
    s["replay"]["count"] = json!(number);
    s["replay"]["last"] = json!({"registered":true,"clip":{
        "run":4,"number":number,"path":path,"duration_ms":1210,"bytes":8000,
        "frames":30,"requested_seconds":30
    }});
    s
}

#[test]
fn only_completed_replays_from_the_current_run_are_offered() {
    let sample = saved_status(1);
    let cache = &sample["replay"];
    assert!(saved(cache, 4).is_some());
    assert!(saved(cache, 5).is_none());
    for (field, value) in [
        ("number", json!(0)),
        ("number", json!(2)),
        ("run", Value::Null),
        ("frames", json!(0)),
        ("bytes", json!(0)),
        ("requested_seconds", json!(7)),
        ("duration_ms", json!(30501)),
        ("path", json!("Orange-Replay-1.mp4")),
        ("path", json!(std::env::temp_dir().join("active.mp4"))),
        (
            "path",
            json!(std::env::temp_dir().join("Orange-Replay-0.tmp")),
        ),
    ] {
        let mut bad = cache.clone();
        bad["last"]["clip"][field] = value;
        assert!(saved(&bad, 4).is_none(), "{field}");
    }
    let mut active = cache.clone();
    active["saving"] = json!(true);
    assert!(saved(&active, 4).is_none());
    let mut failed = cache.clone();
    failed["last"]["error"] = json!("failed");
    assert!(saved(&failed, 4).is_none());
}

#[test]
fn preview_is_local_pinned_and_closed_on_scope_changes() {
    let ctx = Context::default();
    let mut panel = Live::default();
    let one = saved_status(1);
    let two = saved_status(2);
    let current = |p: &Live| p.preview.as_ref().map(|v| v.clip.number);
    assert!(click(&ctx, &mut panel, &one, "静音查看回放").is_none());
    assert_eq!(current(&panel), Some(1));
    assert!(panel.submitted.is_none());
    let mut paused = two.clone();
    paused["state"] = json!("paused");
    assert!(draw(&ctx, &mut panel, &paused, vec![], false).1.is_none());
    assert_eq!(current(&panel), Some(1));
    assert!(click(&ctx, &mut panel, &two, "查看最新回放").is_none());
    assert_eq!(current(&panel), Some(2));
    assert!(click(&ctx, &mut panel, &two, "关闭回放预览").is_none());
    assert_eq!(current(&panel), None);
    for (field, value) in [
        ("run", json!(5)),
        ("state", json!("stopped")),
        ("replay", Value::Null),
    ] {
        assert!(click(&ctx, &mut panel, &one, "静音查看回放").is_none());
        assert_eq!(current(&panel), Some(1));
        let mut next = one.clone();
        next[field] = value;
        draw(&ctx, &mut panel, &next, vec![], true);
        assert_eq!(current(&panel), None);
    }
    assert!(click(&ctx, &mut panel, &one, "静音查看回放").is_none());
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(panel.show(ui, Some("new session"), &one, true).is_none());
        });
    });
    assert_eq!(current(&panel), None);
}
