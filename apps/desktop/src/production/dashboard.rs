//! Live independent output data. Local transmission is not playback confirmation.
pub(crate) mod picture;
pub(crate) mod reconnect;
pub(crate) mod silence;
mod work;
use eframe::egui;
use serde_json::Value;

/// Keep the sender state separate from operator observations in the toolbar.
pub(super) fn headline(snapshot: &Value) -> (String, bool) {
    let mut parts = Vec::new();
    let mut warning = false;
    let rec = &snapshot["recording"];
    if let Some(state) = rec["state"].as_str() {
        match state {
            "recording" | "paused" => {
                let secs = rec["duration_ms"].as_u64().unwrap_or(0) / 1000;
                let label = if state == "paused" {
                    "录像暂停"
                } else {
                    "录像中"
                };
                parts.push(format!(
                    "{label} {:02}:{:02}:{:02}",
                    secs / 3600,
                    secs / 60 % 60,
                    secs % 60
                ));
            }
            "failed" => {
                parts.push("录像失败".to_owned());
                warning = true;
            }
            "pausing" => parts.push("正在暂停录像".to_owned()),
            "finishing" => parts.push("录像收尾".to_owned()),
            "waiting_keyframe" => parts.push("录像等待关键帧".to_owned()),
            _ => {}
        }
    }
    if let Some(destinations) = snapshot["destinations"]
        .as_array()
        .filter(|d| !d.is_empty())
    {
        let active = destinations
            .iter()
            .filter(|d| d["enabled"] != false)
            .count();
        let sending = destinations
            .iter()
            .filter(|d| super::watch::connection(d).is_some())
            .count();
        let stopped = destinations.len() - active;
        if active > 0 {
            parts.push(format!("发送 {sending}/{active} 路"));
            warning |= sending < active;
        }
        if active == 0 && snapshot["publication"]["revision"].is_u64() {
            parts.push(format!("未启用推流 · 预留 {stopped} 路"));
        } else if stopped > 0 {
            parts.push(format!("已停用 {stopped} 路"));
        }
        if snapshot["session_id"].is_string()
            && let Some((label, problem)) = super::watch::headline(&super::watch::routes(snapshot))
        {
            parts.push(label);
            warning |= problem;
        }
    }
    if let Some(label) = super::publication::summary(snapshot) {
        parts.push(label);
        warning = true;
    }
    if let Some(label) = silence::summary(&snapshot["mix"]) {
        parts.push(label);
        warning = true;
    }
    if let Some(label) = picture::summary(&snapshot["mix"]) {
        parts.push(label);
        warning = true;
    }
    if let Some(lanes) = snapshot["programme"]["encoder_health"].as_array() {
        for item in lanes {
            if item["recovering"] == true
                && let Some(label) = encoder_label(item)
            {
                parts.push(format!("{label}中断"));
                warning = true;
            }
        }
    }
    (parts.join(" · "), warning)
}

fn encoder_label(item: &Value) -> Option<String> {
    let canvas: orange_program::canvas::Canvas =
        serde_json::from_value(item["canvas"].clone()).ok()?;
    let route = match item["role"].as_str() {
        Some("clean") => "净版录像",
        Some("recording") => "录像",
        Some("programme") => "节目",
        _ => "硬件编码",
    };
    Some(format!("{} {route}", canvas.label()))
}

fn file_waits(item: &Value) -> Option<String> {
    if !matches!(item["role"].as_str(), Some("clean" | "recording")) {
        return None;
    }
    let waits = item["file_waits"].as_u64().filter(|&n| n > 0)?;
    let completed = item["file_completed"].as_u64().filter(|&n| n <= waits)?;
    let pending = if item["file_pending"] == true {
        " · 等待上一帧"
    } else {
        ""
    };
    Some(format!(
        "延迟编码 {waits} 帧 · 按原时间写回 {completed} 帧{pending}"
    ))
}

pub(crate) fn encoders(ui: &mut egui::Ui, programme: &Value) {
    work::show(ui, programme);
    let Some(items) = programme["encoder_health"].as_array() else {
        return;
    };
    for item in items {
        let Some(label) = encoder_label(item) else {
            continue;
        };
        if let Some(detail) = file_waits(item) {
            ui.weak(format!("{label} · {detail}")).on_hover_text(
                "录像使用下一帧的剩余时间等待编码，超过时限会分段。请核对实际文件。",
            );
        }
        let Some(gaps) = item["gaps"].as_u64().filter(|n| *n > 0) else {
            continue;
        };
        let skipped = item["skipped"].as_u64().unwrap_or(0);
        let ms = item["duration_ms"].as_u64().unwrap_or(0);
        let state = if item["closed"] == true {
            "编码线程已退出，请停播后重新检查设备".to_owned()
        } else if item["recovering"] == true {
            format!("已中断 {ms} ms，等待当前节目的关键帧")
        } else {
            format!("已恢复，上次中断 {ms} ms")
        };
        let text = format!("{label} · {state} · 本场中断 {gaps} 次，跳过 {skipped} 帧");
        if item["recovering"] == true {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        } else {
            ui.label(text);
        }
    }
}

fn rate(d: &Value) -> Option<String> {
    super::watch::connection(d)?;
    let q = &d["quality"];
    Some(format!(
        "{} kbps · {:.1} fps",
        q["media_kbps"].as_u64()?,
        q["video_fps"].as_f64()?
    ))
}
pub(crate) fn link(
    ui: &mut egui::Ui,
    state: &str,
    code: Option<&str>,
    link: Option<orange_program::viewing::Link>,
) {
    use orange_program::viewing::{LinkFault, PeerMode};
    if state == "retrying" {
        if let Some(code) = code {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                LinkFault::from_code(code).label(),
            );
        }
        return;
    }
    if state != "sending" {
        return;
    }
    let Some(link) = link else {
        return;
    };
    if let Some(path) = link.network.filter(|p| p.valid()) {
        ui.weak(path.summary())
            .on_hover_text("仅一次连接进入握手。地址切换不代表多次开播。");
    }
    if let Some(start) = link.relay_opening.filter(|s| s.valid()) {
        ui.weak(format!(
            "转推开头保留 {} 帧 · 首帧已等待 {} ms",
            start.frames, start.age_ms
        ))
        .on_hover_text("连接建立期间暂存的上游画面。仅表示本机发送状态，请另行核对平台播放。");
    }
    let info = format!(
        "建立连接 {} ms · 等待关键帧 {} ms",
        link.connect_ms, link.keyframe_wait_ms
    );
    let feedback = match link.peer_mode {
        PeerMode::Probing => "等待对端回复".into(),
        PeerMode::Passive => "对端未确认探测".into(),
        PeerMode::Ack => link.peer_age_ms.map_or_else(
            || "收到数据确认".into(),
            |ms| format!("最近数据确认 {:.1} 秒前", ms as f64 / 1000.),
        ),
        PeerMode::Ping if link.peer_age_ms.is_some_and(|v| v >= 4000) => {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "对端已 {:.1} 秒没有新反馈",
                    link.peer_age_ms.unwrap_or(0) as f64 / 1000.
                ),
            );
            return;
        }
        PeerMode::Ping => link
            .ping_rtt_ms
            .map_or_else(|| "已收到数据确认".into(), |v| format!("往返 {v} ms")),
    };
    ui.weak(format!("{feedback} · {info}"))
        .on_hover_text("往返时间只表示 RTMP 控制消息的响应时间，平台播放需独立核验。");
}
pub(crate) fn retry_button(
    ui: &mut egui::Ui,
    ticket: Option<u64>,
    remaining_ms: Option<u64>,
    available: bool,
) -> Option<u64> {
    let ticket = ticket.filter(|id| *id > 0)?;
    let remaining = remaining_ms.filter(|ms| *ms > 0)?;
    ui.weak(format!("{} 秒内自动重试", remaining.div_ceil(1000)));
    ui.push_id(("retry", ticket), |ui| {
        ui.add_enabled(available, egui::Button::new("立即重试"))
            .on_hover_text("跳过这一路的本次等待。不会断开已经恢复的连接。")
            .clicked()
            .then_some(ticket)
    })
    .inner
}

pub(crate) fn tracks(ui: &mut egui::Ui, t: orange_program::viewing::Tracks) {
    use orange_program::viewing::Gap;
    let age = |v: Option<u64>| {
        v.map(|ms| format!("{:.1} 秒前", ms as f64 / 1000.))
            .unwrap_or_else(|| "尚无数据".into())
    };
    ui.weak(format!(
        "最近发包 · 视频 {} · 音频 {}",
        age(t.video_age_ms),
        age(t.audio_age_ms)
    ));
    let warning = match t.gap() {
        Some(Gap::Audio) => "超过 3 秒没有发送音频。请检查音频来源和上游 AAC 音轨。",
        Some(Gap::Video) => "超过 3 秒没有发送视频。请检查视频来源和编码器。",
        _ => return,
    };
    ui.colored_label(ui.visuals().warn_fg_color, warning);
}
pub(super) fn target(ui: &mut egui::Ui, d: &Value, number: usize, orientation: &str) {
    let current = super::watch::connection(d).is_some();
    let label = match d["state"].as_str() {
        _ if d["enabled"] == false => "已停用",
        Some("sending") if !current => "发送进度待确认",
        Some("sending") => "正在发送",
        Some("connecting") => "正在连接",
        Some("retrying") => "正在重连",
        Some("stopped") => "已停止",
        Some("waiting_keyframe") => "等待关键帧",
        Some("failed") => "发送失败",
        _ => "等待画面",
    };
    ui.label(format!("目标 {number} · {orientation} · {label}"));
    if current
        && let Some(raw) = d.get("tracks")
        && let Ok(t) = serde_json::from_value(raw.clone())
    {
        tracks(ui, t);
        super::watch::continuity::lane(ui, d);
    }
    if let Some(rate) = rate(d) {
        ui.label(rate);
    } else if d["enabled"] != false && d["state"] == "sending" {
        if d["progress_age_ms"]
            .as_u64()
            .is_some_and(|ms| ms > orange_program::viewing::SEND_PROGRESS_MS)
        {
            ui.colored_label(ui.visuals().warn_fg_color, "超过 3 秒未收到发送进度");
        } else {
            ui.weak("等待速率统计");
        }
    }
    let q = &d["quality"];
    if d["enabled"] != false && (d["state"] != "sending" || current) {
        link(
            ui,
            d["state"].as_str().unwrap_or_default(),
            d["error_kind"].as_str(),
            serde_json::from_value(q.clone()).ok(),
        );
    }
    if let Some(retries) = q["retries"].as_u64() {
        let skipped = q["skipped_frames"].as_u64().unwrap_or(0);
        let lag = q["lagged_packets"].as_u64().unwrap_or(0);
        let details = format!("重试 {retries} · 漏帧 {skipped} · 滞后 {lag} 包");
        if skipped > 0 || lag > 0 || d["state"] == "retrying" {
            ui.colored_label(ui.visuals().warn_fg_color, details);
        } else {
            ui.weak(details);
        }
    }
}
pub(crate) fn input_health(ui: &mut egui::Ui, track: &Value) {
    let state = track["state"].as_str().unwrap_or("等待输入");
    let reconnects = track["reconnects"].as_u64().unwrap_or(0);
    let gaps = track["gaps"].as_u64().unwrap_or(0);
    let dropped = track["dropped"].as_u64().unwrap_or(0);
    let mut detail =
        format!("{state} · 恢复 {reconnects} 次 · 缺块 {gaps} 次 · 丢弃 {dropped} 个过期采样");
    if let Some(n) = track["recovery_dropped"].as_u64().filter(|&n| n > 0) {
        detail.push_str(&format!("（其中恢复时清理 {n} 点）"));
    }
    if let Some(n) = track["signal_breaks"].as_u64().filter(|&n| n > 0) {
        detail.push_str(&format!(" · 信号中断 {n} 次"));
    }
    if let (Some(ms), Some(ppm)) = (
        track["buffered_ms"].as_u64(),
        track["correction_ppm"].as_i64(),
    ) {
        detail.push_str(&format!(" · 缓冲 {ms} ms · 校正 {ppm:+} ppm"));
    }
    if let Some(waits) = track["space_waits"].as_u64().filter(|&n| n > 0) {
        let timeouts = track["space_timeouts"].as_u64().unwrap_or_default();
        detail.push_str(&format!(" · 等待缓冲空间 {waits} 次 · 超时 {timeouts} 次"));
        if let (Some(packets), Some(samples)) = (
            track["split_packets"].as_u64(),
            track["prefix_samples"].as_u64(),
        ) && packets > 0
            && packets <= waits
        {
            detail.push_str(&format!(" · 分批接收 {packets} 包 · 先入队 {samples} 点"));
        }
        if let (Some(us), Some(dropped)) = (
            track["max_space_wait_us"].as_u64(),
            track["timeout_dropped"].as_u64(),
        ) {
            detail.push_str(&format!(
                " · 最长 {:.2} ms · 超时丢弃 {dropped} 点",
                us as f64 / 1000.
            ));
        }
    }
    ui.weak(detail).on_hover_text("缓冲为本次读取后仍排队的音频。正值表示加快读取，负值表示减慢。校正量不是测得的声卡误差或音画偏差。");
}

pub(super) fn sound(ui: &mut egui::Ui, s: &Value) {
    for (key, title) in [("microphone", "麦克风"), ("system", "系统声音")] {
        let track = &s["mix"][key];
        if track.is_object() {
            ui.horizontal_wrapped(|ui| {
                ui.label(title);
                input_health(ui, track);
            });
        }
    }
    let outputs = &s["mix"]["outputs"];
    ui.horizontal_wrapped(|ui| {
        for (k, title) in [
            ("stream", "推流"),
            ("recording", "录制"),
            ("monitor", "监听"),
        ] {
            if let Some(n) = outputs[k]["output"].as_u64() {
                let db = 20. * (n.max(1) as f32 / 32768.).log10();
                let label = if n == 0 {
                    format!("{title} · 静音")
                } else {
                    format!("{title} · {db:.1} dBFS")
                };
                let color = if outputs[k]["clipped"] == true || db >= -0.1 {
                    egui::Color32::from_rgb(201, 68, 44)
                } else {
                    egui::Color32::from_rgb(24, 130, 99)
                };
                ui.add(
                    egui::ProgressBar::new(((db + 60.) / 60.).clamp(0., 1.))
                        .fill(color)
                        .desired_width(154.)
                        .text(label),
                )
                .on_hover_text(
                    "媒体进程最近一个混音块的峰值。推流、录制与监听列的电平不代表已连接输出。",
                );
                if let Ok(m) = serde_json::from_value(outputs[k].clone()) {
                    crate::ducking::meter(ui, m);
                    crate::compression::meter(ui, m);
                }
            }
        }
    });
    crate::loudness::live(ui, outputs);
    if s["history"]["online"] == false {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "本场历史记录写入中断，请核对录像文件。",
        );
    } else if let Some(lost) = s["history"]["lost"].as_u64()
        && lost > 0
    {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("本场有 {lost} 条历史观测未能保留。"),
        );
    }
}
pub(crate) fn storage(ui: &mut egui::Ui, r: &Value, state: &str) {
    let reserve = r["reserve_mib"].as_u64().unwrap_or(32);
    if let Some(bytes) = r["free_bytes"].as_u64() {
        let mut free = format!(
            "录像目录剩余 {:.2} GiB · 预留 {reserve} MiB",
            bytes as f64 / 1073741824.
        );
        let seconds = r["remaining_seconds"].as_u64();
        if let Some(n) = seconds
            && state == "recording"
            && r["keep_recent"].is_null()
        {
            free.push_str(&format!(
                " · 按当前平均写入量估计可录 {} 小时 {} 分钟",
                n / 3600,
                n / 60 % 60
            ));
        }
        if bytes.saturating_sub(reserve * 1024 * 1024) < 512 * 1024 * 1024
            || seconds.is_some_and(|n| n < 300)
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{free}，请留意剩余空间。"),
            );
        } else {
            ui.weak(free);
        }
    }
    if let Some(n) = r["keep_recent"].as_u64() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("滚动保留最近 {n} 段 · 已清理 {} 段", r["expired"]),
        );
    }
    if r["retention_failed"] == true {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "部分旧分段清理失败，已保留文件。请检查剩余空间。",
        );
    }
    if let Some(peak) = r["peak_queued_bytes"].as_u64() {
        let now = r["queued_bytes"].as_u64().unwrap_or(0);
        ui.weak(format!(
            "录像待写 {:.1} KiB · 峰值 {:.1} KiB",
            now as f64 / 1024.,
            peak as f64 / 1024.
        ));
        let packets = r["queued_packets"].as_u64().unwrap_or(0);
        let capacity = r["packet_limit"].as_u64().unwrap_or(192);
        let age = r["write_busy_ms"].as_u64().unwrap_or(0);
        if let Some(count) = r["peak_queued_packets"].as_u64() {
            ui.weak(format!(
                "待写 {packets}/{capacity} 包 · 峰值 {count} 包 · 最慢写入 {} ms",
                r["max_write_ms"]
            ));
        }
        if now >= 12 * 1024 * 1024 || packets * 4 >= capacity * 3 || age >= 750 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "录像写入积压，请检查磁盘速度与可用空间。",
            );
        }
    }
    if let Some(run) = r["draining_run"].as_u64() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("第 {run} 次录制仍在后台收尾，暂时无法使用该目录。"),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn deferred_counts_are_specific_to_private_recordings() {
        let mut item =
            json!({"role":"recording","file_waits":2,"file_completed":1,"file_pending":true});
        assert!(file_waits(&item).unwrap().contains("等待上一帧"));
        item["role"] = "programme".into();
        assert!(file_waits(&item).is_none());
        item["role"] = "clean".into();
        item["file_completed"] = 3.into();
        assert!(file_waits(&item).is_none());
    }
    #[test]
    fn recovery_warning_identifies_the_correct_picture_on_a_shared_canvas() {
        let mut s = json!({"programme":{"encoder_health":[
            {"canvas":"landscape","role":"clean","recovering":true},
            {"canvas":"landscape","role":"programme","recovering":false},
            {"canvas":"portrait","recovering":true}
        ]}});
        assert_eq!(
            headline(&s),
            (
                "横屏 16:9 净版录像中断 · 竖屏 9:16 硬件编码中断".into(),
                true
            )
        );
        s["programme"]["encoder_health"][0]["recovering"] = false.into();
        s["programme"]["encoder_health"][2]["recovering"] = false.into();
        assert_eq!(headline(&s), ("".into(), false));
    }
    #[test]
    fn toolbar_distinguishes_recording_progress_inactive_and_stalled_links() {
        let mut s =
            json!({"recording":{"state":"recording","duration_ms":90061000},"destinations":[]});
        assert_eq!(headline(&s), ("录像中 25:01:01".into(), false));
        s["destinations"] = json!([{"enabled":true,"state":"sending","connection":1,"progress_age_ms":3000},
            {"state":"sending","progress_age_ms":3001},{"state":"sending"},
            {"enabled":false,"state":"sending","progress_age_ms":2}]);
        assert_eq!(
            headline(&s),
            ("录像中 25:01:01 · 发送 1/3 路 · 已停用 1 路".into(), true)
        );
        s["recording"]["state"] = json!("failed");
        assert!(headline(&s).0.starts_with("录像失败"));
        s["destinations"] = json!([{"enabled":false}]);
        s["recording"] = Value::Null;
        assert_eq!(headline(&s), ("已停用 1 路".into(), false));
        assert_eq!(headline(&Value::Null), ("".into(), false));
    }
    #[test]
    fn disconnected_targets_never_show_the_previous_connections_rates() {
        let mut d = json!({"enabled":true,"state":"sending","connection":1,"progress_age_ms":50,"quality":{"video_fps":29.96,"media_kbps":3200}});
        assert_eq!(rate(&d).unwrap(), "3200 kbps · 30.0 fps");
        d["progress_age_ms"] = json!(3001);
        assert!(rate(&d).is_none());
        d["progress_age_ms"] = json!(120);
        for state in ["retrying", "stopped", "waiting_source", "connecting"] {
            d["state"] = json!(state);
            assert!(rate(&d).is_none());
        }
        d["state"] = json!("sending");
        d["enabled"] = json!(false);
        assert!(rate(&d).is_none());
    }
}
