use super::*;
use egui::{Context, Event, PointerButton, RawInput};

fn status() -> Value {
    let mut levels = Levels::default();
    levels.programme.percent = 81;
    levels.system.muted = true;
    levels.effects.mic_ms = 180;
    levels.routes.monitor.microphone = false;
    levels.routes.recording.presenter = false;
    json!({"session_id":"show","mix":{"custom_ducking":true,"version":4,"applied_version":4,"levels":levels}})
}
fn draw(
    panel: &mut Live,
    ctx: &Context,
    s: &Value,
    events: Vec<Event>,
) -> (egui::FullOutput, Option<Value>) {
    let mut command = None;
    let out = ctx.run(
        RawInput {
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(edit) = panel.show(ui, s, true) {
                    command = Some(edit);
                }
            });
        },
    );
    (out, command)
}
fn click(panel: &mut Live, ctx: &Context, s: &Value, label: &str) -> Option<Value> {
    draw(panel, ctx, s, vec![]);
    let pos = draw(panel, ctx, s, vec![])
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
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let (_, down) = draw(panel, ctx, s, vec![Event::PointerMoved(pos), event(true)]);
    draw(panel, ctx, s, vec![event(false)]).1.or(down)
}

#[test]
fn on_air_edit_only_changes_the_effect_and_requires_an_applied_revision() {
    let mut panel = Live::default();
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut s = status();
    for label in [
        "本场讲话压低",
        "讲话时自动压低背景音",
        "仅麦克风",
        "素材和系统声音",
        "轻柔伴奏",
    ] {
        assert!(click(&mut panel, &ctx, &s, label).is_none());
    }
    s["mix"]["applied_version"] = json!(3);
    assert!(click(&mut panel, &ctx, &s, "应用本场压低").is_none());
    s["mix"]["applied_version"] = json!(4);
    s["mix"]["input_change"] = json!({"state":"pending"});
    assert!(click(&mut panel, &ctx, &s, "应用本场压低").is_none());
    s["mix"]["input_change"] = Value::Null;
    let cmd = click(&mut panel, &ctx, &s, "应用本场压低").unwrap();
    let expected = Levels {
        duck_background: true,
        ducking: Ducking {
            floor_percent: 55,
            trigger: DuckTrigger::Microphone,
            target: DuckTarget::Both,
            attack_ms: 100,
            hold_ms: 350,
            release_ms: 850,
            ..Default::default()
        },
        ..serde_json::from_value(s["mix"]["levels"].clone()).unwrap()
    };
    assert_eq!(
        cmd,
        json!({"command":"set_levels","expected":4,"levels":expected})
    );
    click(&mut panel, &ctx, &s, "恢复压低默认值");
    assert_eq!(panel.draft.as_ref().unwrap().2.ducking, Ducking::default());
    click(&mut panel, &ctx, &s, "放弃压低调整");
    assert!(!panel.draft.as_ref().unwrap().2.duck_background);
}

#[test]
fn edits_never_carry_across_a_new_mix_session_or_an_old_worker() {
    let ctx = Context::default();
    let mut panel = Live::default();
    let mut s = status();
    draw(&mut panel, &ctx, &s, vec![]);
    for changed in ["version", "session_id", "capability"] {
        panel.draft.as_mut().unwrap().2.duck_background = true;
        match changed {
            "version" => s["mix"]["version"] = json!(5),
            "session_id" => s["session_id"] = json!("other"),
            _ => s["mix"]["custom_ducking"] = Value::Null,
        }
        assert!(draw(&mut panel, &ctx, &s, vec![]).1.is_none());
        assert!(
            panel
                .draft
                .as_ref()
                .is_none_or(|(_, _, levels)| !levels.duck_background)
        );
    }
    assert!(panel.draft.is_none());
}
