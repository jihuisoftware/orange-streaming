//! Meters report local programme audio, never a platform playback receipt.
use eframe::egui;
use orange_program::mix::silence::{Bus, Edit, Lane, Phase, Status, WINDOWS};
use serde_json::Value;

fn read(mix: &Value) -> Option<Status> {
    if mix["switchable"] != true {
        return None;
    }
    serde_json::from_value(mix["silence_watch"].clone()).ok()
}

pub(super) fn summary(mix: &Value) -> Option<String> {
    let status = read(mix)?;
    let label = match (
        status.stream.phase == Phase::Alert,
        status.recording.phase == Phase::Alert,
    ) {
        (true, true) => "推流与录制无声",
        (true, false) => "推流混音无声",
        (false, true) => "录制混音无声",
        _ => return None,
    };
    Some(label.into())
}

fn state(lane: Lane) -> String {
    match lane.phase {
        Phase::Off => "未开启".into(),
        Phase::Inactive => "等待输出".into(),
        Phase::Muted => "全场静音或备用中".into(),
        Phase::Audible => "有声音".into(),
        Phase::Quiet => format!("低电平 {:.1} 秒", lane.elapsed_ms as f64 / 1000.),
        Phase::Alert => format!("提醒 #{} · 低电平", lane.incidents),
        Phase::Acknowledged => format!("已知晓 #{} · 等待声音恢复", lane.incidents),
    }
}

pub(crate) fn controls(ui: &mut egui::Ui, mix: &Value, enabled: bool) -> Option<Edit> {
    let s = read(mix)?;
    let lanes = [(Bus::Stream, s.stream), (Bus::Recording, s.recording)];
    let mut edit = None;
    let expected = s.revision;
    for (bus, lane) in lanes {
        if lane.phase == Phase::Alert {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .push_id(("audio-alert", bus.label(), lane.incidents), |ui| {
                        ui.add_enabled(
                            enabled,
                            egui::Button::new(format!("知道了 · {}", bus.label())),
                        )
                        .clicked()
                    })
                    .inner
                {
                    edit = Some(Edit::Acknowledge {
                        expected,
                        bus,
                        incident: lane.incidents,
                    });
                }
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{}混音持续低电平 {:.1} 秒，请检查音源和发送开关",
                        bus.label(),
                        lane.elapsed_ms as f64 / 1000.
                    ),
                );
            });
        }
    }
    ui.collapsing("无声提醒", |ui| {
        ui.weak(
            "仅本场有效。检测本机混音峰值是否持续低于约 −60 dBFS。不会改变声音或确认平台播放。",
        );
        for (bus, lane) in lanes {
            ui.push_id(bus.label(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{}混音", bus.label()));
                    for seconds in WINDOWS {
                        let text = if seconds == 0 {
                            "关闭".to_owned()
                        } else {
                            format!("{seconds} 秒")
                        };
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::selectable(lane.seconds == seconds, text),
                            )
                            .clicked()
                            && lane.seconds != seconds
                        {
                            edit = Some(Edit::Set {
                                expected,
                                bus,
                                seconds,
                            });
                        }
                    }
                });
                ui.weak(format!("{} · 本场提醒 {} 次", state(lane), lane.incidents));
            });
        }
        ui.weak("全场静音或备用时暂停计时。点「知道了」只收起本次提醒，声音恢复后会重新检测。");
    });
    edit
}

#[test]
fn summary_only_flags_active_unacknowledged_mixes() {
    let mut s = Status::default();
    let expected =
        |status: Status| summary(&serde_json::json!({"switchable":true,"silence_watch":status}));
    assert!(expected(s).is_none());
    s.recording.phase = Phase::Alert;
    assert_eq!(expected(s).as_deref(), Some("录制混音无声"));
    s.stream.phase = Phase::Alert;
    assert_eq!(expected(s).as_deref(), Some("推流与录制无声"));
    s.recording.phase = Phase::Acknowledged;
    assert_eq!(expected(s).as_deref(), Some("推流混音无声"));
    assert!(summary(&serde_json::json!({"switchable":false,"silence_watch":s})).is_none());
    assert!(summary(&serde_json::json!({"switchable":true})).is_none());
    s.stream.phase = Phase::Muted;
    assert!(expected(s).is_none());
}
