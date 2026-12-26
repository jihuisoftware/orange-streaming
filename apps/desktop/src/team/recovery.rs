//! The sender, independent receiver and platform can recover at different times.
use eframe::egui;
use orange_program::team::recovery::{Confirmation, Origin, Summary};

fn timing(ms: Option<i64>) -> String {
    ms.map(|v| format!("+{:.3} 秒", v as f64 / 1000.))
        .unwrap_or_else(|| "时间差未知".into())
}
fn observation(value: Option<&Confirmation>) -> String {
    match value {
        None => "未确认".into(),
        Some(v) => format!(
            "{} {} · {} · {} UTC · 连接 #{} · 观察 #{}",
            v.recognized.picture.label(),
            timing(v.elapsed_ms),
            if v.sound { "有声音" } else { "无声音" },
            v.at_utc,
            v.connection,
            v.sequence
        ),
    }
}

pub(super) fn show(ui: &mut egui::Ui, generation: i32, recovery: &Summary) {
    let origin = match recovery.origin {
        Origin::Transfer => "上一节点释放推流权",
        Origin::LeaseExpired => "服务确认上一节点失联",
        Origin::Stopped => "上一代停止",
        Origin::Unknown => "起点未知",
    };
    ui.group(|ui| {
        ui.strong(format!("第 {generation} 代接管核验 · {origin}"));
        ui.weak("分别计至服务收到视频发送报告和首次人工确认，包含上报或操作耗时。");
        for lane in &recovery.targets {
            let sent = if lane.video_reported {
                format!("首次视频报告 {}", timing(lane.first_video_report_ms))
            } else {
                "暂无视频报告".into()
            };
            ui.label(format!(
                "{} · {} · {sent}",
                lane.destination,
                lane.canvas.label()
            ));
            ui.label(format!(
                "受控接收端 · {}",
                observation(lane.controlled.as_ref())
            ));
            if lane.loopback {
                ui.weak("本机回环 · 不计平台确认");
            } else {
                ui.label(format!(
                    "平台观看端 · {}",
                    observation(lane.platform.as_ref())
                ));
            }
        }
    });
}
