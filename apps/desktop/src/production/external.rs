//! Independent, loopback-only RTMP passthrough. No scene or device bindings.
use super::*;
pub(super) fn status(s: &Value) -> &'static str {
    let stats = &s["ingest"];
    if s["source"] != "publishing" {
        return match stats["end"].as_str() {
            Some("publisher") => "上游已结束推流，等待重新接入",
            Some("error") => "上游连接异常中断，等待重新接入",
            Some("eof") => "上游连接关闭，未收到结束指令",
            _ if stats["connections"].as_u64().unwrap_or(0) > 0 => "上游已断开，等待重新接入",
            _ => "等待本机 RTMP 输入",
        };
    }
    if stats["video_ready"] == false && stats["keyframes"].as_u64().is_some_and(|n| n > 0) {
        return "正在等待新的 H.264 关键帧";
    }
    if stats["keyframes"] == 0 {
        return "上游已连接，等待视频关键帧";
    }
    if stats["video_age_ms"].as_u64().is_some_and(|ms| ms > 3000) {
        return "视频输入已停顿";
    }
    "正在接收外部节目"
}

pub(crate) fn integrity(ui: &mut egui::Ui, input: &Value, publishing: bool) {
    let corrected = input["video_tag_corrections"].as_u64().unwrap_or(0);
    let skipped = input["discarded_video_packets"].as_u64().unwrap_or(0);
    let malformed = input["malformed_video_packets"].as_u64().unwrap_or(0);
    if corrected + skipped > 0 {
        ui.label(format!(
            "上游视频 · 已修正 {corrected} 个标签 · 跳过 {skipped} 包 · 其中格式异常 {malformed} 包"
        ));
    }
    if publishing && input["video_ready"] == false {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "等待包含 IDR 的视频帧。若长时间没有画面，请检查上游 H.264 配置和关键帧间隔。",
        );
    }
}
pub(super) fn show(ui: &mut egui::Ui, s: &Value, run: &worker::Run) {
    let Some((addr, key)) = run.input() else {
        ui.label("正在启动本机接收器…");
        return;
    };
    let url = format!("rtmp://{addr}/live");
    ui.horizontal_wrapped(|ui| {
        ui.strong(status(s));
        ui.monospace(&url);
        if ui.button("复制接流地址").clicked() {
            ui.ctx().copy_text(url);
        }
        if ui.button("复制本场接流码").clicked() {
            ui.ctx().copy_text(key.to_owned());
        }
    });
    let input = &s["ingest"];
    integrity(ui, input, s["source"] == "publishing");
    if s["source"] == "publishing" {
        ui.weak(format!(
            "第 {} 次接入 · 视频 {} 包 · 音频 {} 包 · 关键帧 {} · 已收 {:.2} MiB",
            input["connections"].as_u64().unwrap_or(0),
            input["video_packets"].as_u64().unwrap_or(0),
            input["audio_packets"].as_u64().unwrap_or(0),
            input["keyframes"].as_u64().unwrap_or(0),
            input["bytes"].as_u64().unwrap_or(0) as f64 / 1048576.
        ));
        if input["elapsed_ms"].as_u64().is_some_and(|ms| ms > 3000)
            && input["audio_age_ms"].as_u64().is_none_or(|ms| ms > 3000)
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "超过 3 秒没有收到 AAC 音频，请检查上游音轨。",
            );
        }
    } else if let Some(reason) = input["error"].as_str() {
        let label = match reason {
            "rejected" => "上游连接被拒绝，请检查接流地址和本场接流码。",
            "unsupported" => "不支持上游音视频格式，请使用 H.264 和 AAC。",
            _ => "上游数据超时，请检查本机编码器。",
        };
        ui.colored_label(ui.visuals().warn_fg_color, label);
    }
    ui.label("在同一台电脑的编码器中分别填写接流地址和接流码，或用斜杠连接。接流码只用于本场，切勿发给观众。");
    ui.colored_label(
        ui.visuals().warn_fg_color,
        "外部节目保持原始画幅和音轨。切场、遮挡和静音请在上游操作，F6 不控制外部输入。",
    );
}
