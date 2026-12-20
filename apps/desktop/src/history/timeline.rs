use eframe::egui;
use orange_sessions::{Stats, timeline::Outcome};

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
pub(super) fn show(ui: &mut egui::Ui, o: &Stats) {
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
            ui.strong(format!("最近 {} 次连接故障 · 其中播出中断 {interrupted} 次 · 已发送或恢复 {recovered} 次",o.interruptions.len()));
            egui::ScrollArea::vertical().id_salt("incidents").max_height(135.).show(ui,|ui|{
                for g in &o.interruptions{
                    let start=if g.was_sending{"发送中断"}else{"初次连接失败"};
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
