use eframe::egui;
use orange_sessions::{
    Stats,
    connections::{Finding, Summary},
    timeline::Outcome,
};

fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}
fn latency(start: u64, end: Option<u64>) -> String {
    end.map_or("未确认".into(), |e| {
        format!("{:.2} 秒", e.saturating_sub(start) as f64 / 1000.)
    })
}
fn latest(ui: &mut egui::Ui, receiver: &str, outcome: Option<&Finding>) {
    let Some(check) = outcome else {
        ui.weak(format!("{receiver}待核验"));
        return;
    };
    let result = match (check.picture, check.sound) {
        (true, true) => "有画面、有声音",
        (true, false) => "有画面、无声音",
        (false, true) => "无画面、有声音",
        (false, false) => "无画面、无声音",
    };
    let text = format!("{receiver} · {result} · {} UTC", check.at_utc);
    if check.picture && check.sound {
        ui.label(text);
    } else {
        ui.colored_label(ui.visuals().warn_fg_color, text);
    }
}

fn connections(ui: &mut egui::Ui, summary: &Summary, has_media: bool) {
    if summary.total == 0 {
        if has_media {
            ui.weak("本场缺少逐次连接数据，请查看观看端人工记录。");
        }
        return;
    }
    ui.label(format!(
        "发送连接 {} 次 · 平台有声有画 {} 次 · 缺画面或声音 {} 次 · 待核验 {} 次",
        summary.total, summary.both, summary.partial_or_missing, summary.unchecked
    ));
    ui.collapsing("逐次连接核对观看结果", |ui| {
        ui.weak("每次连接按最新人工记录统计。受控接收端单独列出。单次观察只反映当时的播放情况。");
        if summary.total > summary.recent.len() as u64 {
            ui.weak("这里列出最近 200 次连接，可导出脱敏诊断查看全部。");
        }
        egui::ScrollArea::vertical()
            .id_salt("connection-checks")
            .max_height(240.)
            .show(ui, |ui| {
                for link in &summary.recent {
                    ui.separator();
                    let time = |v: Option<u64>| v.map_or_else(|| "未记录".to_owned(), clock);
                    ui.strong(format!(
                        "连接 #{} · 发送 {:.2} MiB",
                        link.connection,
                        link.media_bytes as f64 / 1_048_576.
                    ));
                    ui.weak(format!(
                        "首次上报 {} · 末次发送进度 {} · 关闭 {}（相对开播时间）",
                        time(link.first_report_ms),
                        time(link.last_progress_ms),
                        time(link.closed_ms)
                    ));
                    if let Some(network) = link.network {
                        ui.weak(network.summary());
                    }
                    latest(ui, "平台观看端", link.platform.as_ref());
                    if link.controlled.is_some() {
                        latest(ui, "受控接收端", link.controlled.as_ref());
                    }
                }
            });
    });
}

pub(super) fn show(ui: &mut egui::Ui, o: &Stats) {
    connections(ui, &o.connections, o.bytes > 0);
    if o.minutes.is_empty() && o.interruptions.is_empty() {
        return;
    }
    let recovered = o
        .interruptions
        .iter()
        .filter(|g| g.outcome == Outcome::Resumed)
        .count();
    let interrupted = o.interruptions.iter().filter(|g| g.was_sending).count();
    ui.collapsing("按分钟查看发送质量与断线",|ui|{
        ui.weak("时间从本场开始计。恢复以本机重新发出媒体数据为准，平台观看状态请另行核验。");
        if !o.interruptions.is_empty(){
            ui.strong(format!("最近 {} 次连接中断或重建 · 其中播出中断 {interrupted} 次 · 已发送或恢复 {recovered} 次",o.interruptions.len()));
            egui::ScrollArea::vertical().id_salt("incidents").max_height(135.).show(ui,|ui|{
                for g in &o.interruptions{
                    let start=match g.operator_connection {
                        Some(id)=>format!("手动重连 · 原连接 {id}"),
                        None if g.was_sending=>"发送中断".to_owned(),
                        None=>"初次连接失败".to_owned(),
                    };
                    let label=match g.outcome {
                        Outcome::Resumed=>"已开始发送",
                        Outcome::Disabled=>"已停用目标",
                        Outcome::SourceStopped=>"节目源停止",
                        Outcome::Unconfirmed=>"未确认恢复",
                    };
                    let mut line=format!("{}　{} · 重试 {} 次 · {} · {}",clock(g.start_ms),start,g.retries,label,latency(g.start_ms,g.end_ms));
                    if let Some(cause)=g.cause{line.push_str(&format!(" · {}",cause.label()));}
                    if let (Some(connect),Some(key))=(g.connect_ms,g.keyframe_wait_ms){
                        line.push_str(&format!(" · 末次连接 {connect} ms · 等待关键帧 {key} ms"));
                    }
                    if g.outcome==Outcome::Unconfirmed{ui.colored_label(ui.visuals().warn_fg_color,line);}
                    else{ui.label(line);}
                }
            });
        }
        if o.minutes.is_empty(){return;}
        ui.weak("展示最近 1440 个有上报的分钟。速率取上报样本均值，破折号表示缺少读数。完整记录见脱敏诊断。");
        let height=ui.text_style_height(&egui::TextStyle::Body)+6.;
        egui::ScrollArea::both().id_salt("minutes").max_height(210.).show_rows(ui,height,o.minutes.len(),|ui,rows|{
            for i in rows{
                let m=&o.minutes[o.minutes.len()-1-i];
                let fps=|v:Option<f64>|v.map_or("—".into(),|f|format!("{f:.1}"));
                let bitrate=m.mean_kbps.map_or("—".into(),|v|format!("{v:.0}"));
                let queue=m.queue_peak.map_or("—".into(),|v|v.to_string());
                let mut text=format!("{}   {} kbps   {} fps（最低 {}）   队列峰值 {}   漏帧 {}   积压丢包 {}   重试 {}   样本 {}",
                    clock(m.minute*60000),bitrate,fps(m.mean_fps),fps(m.min_fps),queue,m.skipped_frames,m.lagged_packets,m.retries,m.samples);
                if let Some(ms)=m.max_ping_rtt_ms{text.push_str(&format!(" · 最长往返 {ms} ms"));}
                if let Some(ms)=m.max_peer_age_ms{text.push_str(&format!(" · 距上次反馈最长 {ms} ms"));}
                let warning=m.skipped_frames+m.lagged_packets+m.retries>0||m.max_peer_age_ms.is_some_and(|ms|ms>=4000);
                let colour=if warning{ui.visuals().warn_fg_color}else{ui.visuals().text_color()};
                ui.add_sized([ui.available_width(),height],egui::Label::new(egui::RichText::new(text).color(colour)).extend()).on_hover_text(
                    format!("本分钟上报 {:.2} MiB · 首末上报 {} 至 {}",m.media_bytes as f64/1048576.,clock(m.first_ms),clock(m.last_ms)));
            }
        });
    });
}
