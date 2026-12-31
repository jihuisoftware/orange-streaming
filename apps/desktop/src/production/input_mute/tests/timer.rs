use super::super::timer as controls;
use super::*;
use orange_program::mix::input_mute::{Capture, TimedMicrophone};

fn mic() -> Value {
    let mut mix = feed();
    mix["microphone_timer"] = json!({"version":1,"remaining_ms":null});
    mix["microphone"] = json!({"active":true,"instance":101,"reconnects":2});
    mix
}

#[test]
fn offer_timed_microphone_only_on_a_matching_live_route() {
    let mut mix = mic();
    let mut levels = Levels::default();
    levels.microphone.muted = false;
    levels.microphone.percent = 80;
    levels.routes.stream.microphone = true;
    let c = Capture {
        instance: 101,
        reconnects: 2,
        signal_breaks: 0,
    };
    assert_eq!(controls::eligible(&mix, &levels), Some(c));
    assert!(controls::eligible(&feed(), &levels).is_none());
    levels.mute_all = true;
    assert!(controls::eligible(&mix, &levels).is_none());
    levels.mute_all = false;
    levels.routes.recording.microphone = false;
    levels.routes.monitor.microphone = false;
    levels.routes.stream.microphone = false;
    assert!(controls::eligible(&mix, &levels).is_none());
    levels.routes.monitor.microphone = true;
    mix["microphone"]["active"] = false.into();
    assert!(controls::eligible(&mix, &levels).is_none());
}

fn frame(
    ctx: &egui::Context,
    panel: &mut Panel,
    studio: bool,
    mix: &Value,
    events: Vec<egui::Event>,
) -> (egui::FullOutput, Option<Edit>) {
    let mut action = None;
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 720.),
            )),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                action = panel.show(ui, "room", mix, Some(1), true, studio);
            });
        },
    );
    (output, action)
}
fn click(
    ctx: &egui::Context,
    panel: &mut Panel,
    studio: bool,
    mix: &Value,
    label: &str,
) -> Option<Edit> {
    for _ in 0..2 {
        assert!(frame(ctx, panel, studio, mix, vec![]).1.is_none());
    }
    let out = frame(ctx, panel, studio, mix, vec![]).0;
    let pos = out
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == label
            {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then(|| r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    frame(
        ctx,
        panel,
        studio,
        mix,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frame(ctx, panel, studio, mix, vec![button(false)]).1
}
#[test]
fn desk_clicks_bind_the_selected_duration_and_cancel_after_reconnect() {
    for studio in [true, false] {
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let mut mix = mic();
        let mut levels = Levels::default();
        levels.microphone.muted = false;
        levels.microphone.percent = 80;
        levels.routes.stream.microphone = true;
        mix["levels"] = json!(levels);
        for seconds in [5, 15, 30, 60] {
            assert!(click(&ctx, &mut panel, studio, &mix, "解除麦克风静音锁…").is_none());
            let edit = click(
                &ctx,
                &mut panel,
                studio,
                &mix,
                &format!("仅解锁 {seconds} 秒"),
            )
            .unwrap();
            assert_eq!(
                edit,
                Edit::TimedMicrophone(TimedMicrophone {
                    capture: Capture {
                        instance: 101,
                        reconnects: 2,
                        signal_breaks: 0,
                    },
                    seconds,
                    revision: 2,
                    mix: 7,
                    gate: 1,
                    through_48k: 3200
                })
            );
            assert!(panel.confirm.is_none());
        }
        click(&ctx, &mut panel, studio, &mix, "解除麦克风静音锁…");
        assert!(panel.confirm.is_some());
        mix["microphone"]["signal_breaks"] = 1.into();
        assert!(frame(&ctx, &mut panel, studio, &mix, vec![]).1.is_none());
        assert!(panel.confirm.is_none());
        click(&ctx, &mut panel, studio, &mix, "解除麦克风静音锁…");
        assert_eq!(
            panel
                .confirm
                .as_ref()
                .unwrap()
                .capture
                .unwrap()
                .signal_breaks,
            1
        );
        mix["microphone"]["reconnects"] = 3.into();
        assert!(frame(&ctx, &mut panel, studio, &mix, vec![]).1.is_none());
        assert!(panel.confirm.is_none());
        mix["input_mute"]["last"]["locks"]["microphone"] = false.into();
        mix["input_mute"]["last"]["outcome"] = json!({"timed":{"seconds":5}});
        mix["input_mute"]["last"]["input"] = "microphone".into();
        mix["microphone_timer"]["remaining_ms"] = 2500.into();
        let (output, _) = frame(&ctx, &mut panel, studio, &mix, vec![]);
        assert!(output.shapes.iter().any(|s|matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("最多剩余 3 秒"))));
        assert_eq!(
            click(&ctx, &mut panel, studio, &mix, "锁定麦克风静音"),
            Some(Edit::Mute {
                input: Input::Microphone
            })
        );
    }
}
