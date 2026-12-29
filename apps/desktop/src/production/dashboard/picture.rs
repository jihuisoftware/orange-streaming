//! Display pre-encode picture observations separately from receiver health.
use eframe::egui;
use orange_program::video::watch::{Edit, Lane, Mode, Phase, Status, WINDOWS};
use serde_json::Value;

fn read(mix: &Value) -> Option<Status> {
    if mix["switchable"] != true {
        return None;
    }
    serde_json::from_value(mix["picture_watch"].clone()).ok()
}
pub(super) fn summary(mix: &Value) -> Option<String> {
    let status = read(mix)?;
    let alerts = status
        .lanes
        .iter()
        .filter(|l| l.phase == Phase::Alert)
        .map(|l| format!("{}{}", l.output.label(), l.issue()))
        .collect::<Vec<_>>();
    (!alerts.is_empty()).then(|| alerts.join(" · "))
}

fn state(lane: Lane) -> String {
    let elapsed = lane.elapsed_ms as f64 / 1000.;
    match lane.phase {
        Phase::Off => "未开启".into(),
        Phase::Inactive => "等待输出".into(),
        Phase::Covered => "备用中，检测暂停".into(),
        Phase::Clear => "检测中".into(),
        Phase::Watching => format!("{} {elapsed:.1} 秒", lane.issue()),
        Phase::Alert => format!(
            "提醒 #{} · {} {elapsed:.1} 秒",
            lane.incidents,
            lane.issue()
        ),
        Phase::Acknowledged => format!("已知晓 #{} · 等待画面变化", lane.incidents),
    }
}
pub(crate) fn controls(ui: &mut egui::Ui, mix: &Value, enabled: bool) -> Option<Edit> {
    let status = read(mix)?;
    let expected = status.revision;
    let mut edit = None;
    for lane in &status.lanes {
        if lane.phase != Phase::Alert {
            continue;
        }
        let output = lane.output;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{} · {}", output.label(), state(*lane)),
            );
            ui.push_id(("picture-ack", output.label(), lane.incidents), |ui| {
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(format!("已核对 · {}", output.label())),
                    )
                    .clicked()
                {
                    edit = Some(Edit::Acknowledge {
                        expected,
                        output,
                        incident: lane.incidents,
                    });
                }
            });
        });
    }
    ui.collapsing("画面提醒",|ui|{
        ui.weak("检测本场编码前画面。静止检测也检查黑屏，海报和停留的幻灯片可能触发提醒。请结合监看和平台播放器判断。");
        for lane in status.lanes{
            let output=lane.output;
            ui.push_id(("picture-watch",output.label()),|ui|{
                ui.horizontal_wrapped(|ui|{
                    ui.strong(output.label());
                    ui.label(state(lane));
                });
                ui.add_enabled_ui(enabled, |ui|{
                    ui.horizontal_wrapped(|ui|{
                        for (mode,label) in [(Mode::Off,"关闭"),(Mode::Black,"仅黑屏"),(Mode::Still,"黑屏或静止")]{
                            if ui.selectable_label(lane.mode==mode,label).clicked() && lane.mode!=mode{
                                edit=Some(Edit::Set{expected,output,mode,seconds:lane.seconds});
                            }
                        }
                    });
                    if lane.mode!=Mode::Off{
                        ui.horizontal_wrapped(|ui|{
                            ui.label("持续");
                            for seconds in WINDOWS{
                                if ui.selectable_label(lane.seconds==seconds,format!("{seconds} 秒")).clicked() && seconds!=lane.seconds{
                                    edit=Some(Edit::Set{expected,output,mode:lane.mode,seconds});
                                }
                            }
                        });
                    }
                });
            });
        }
    });
    edit
}

#[test]
fn headline_only_warns_for_unacknowledged_local_outputs() {
    use orange_program::video::watch::Output;
    let mut lane = Lane {
        phase: Phase::Alert,
        mode: Mode::Black,
        output: Output::Recording,
        seconds: 5,
        incidents: 1,
        elapsed_ms: 5400,
        black: true,
    };
    let mix = |lane| serde_json::json!({"switchable":true,"picture_watch":Status{revision:0,lanes:vec![lane]}});
    assert_eq!(summary(&mix(lane)).unwrap(), "录像疑似黑屏");
    lane.phase = Phase::Acknowledged;
    assert!(summary(&mix(lane)).is_none());
    assert!(summary(&Value::Null).is_none());
}
