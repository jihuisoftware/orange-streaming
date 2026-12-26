//! Operational samples for one media process, independent of billing.
use eframe::egui;
use orange_program::resources::Minute;

fn memory(value: Option<u64>) -> String {
    value.map_or_else(
        || "未测得".into(),
        |n| format!("{:.1} MiB", n as f64 / 1048576.),
    )
}

fn cpu(value: Option<f64>) -> String {
    value.map_or_else(|| "未测得".into(), |n| format!("{n:.1}%"))
}

const SCOPE: &str = "只统计媒体进程。CPU 为该分钟已采样区间的平均值，100% 相当于一个逻辑核心。内存按驻留集或工作集采样。专用显存仅在系统提供本进程计数时显示。不含独立角色、模型或桌面进程。";

fn current(row: &Minute, now: u64) -> Option<String> {
    if !row.fresh(now) || row.rss_bytes.is_none() {
        return None;
    }
    let mut line = format!(
        "媒体进程 · 内存 {} · 分钟平均 CPU {}",
        memory(row.rss_bytes),
        cpu(row.cpu_percent())
    );
    if row.dedicated_bytes.is_some() {
        line.push_str(&format!(" · 专用显存 {}", memory(row.dedicated_bytes)));
    }
    Some(line)
}

pub(crate) fn live(ui: &mut egui::Ui, row: Option<&Minute>) {
    let Some(row) = row else { return };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    if let Some(text) = current(row, now) {
        ui.weak(text).on_hover_text(SCOPE);
    } else {
        ui.weak("媒体进程 · 暂无新资源读数")
            .on_hover_text("请核对连接和节点时钟。超过 15 秒或时间在未来的读数会暂时隐藏。");
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn history(ui: &mut egui::Ui, rows: &[Minute]) {
    let Some(last) = rows.last() else {
        return;
    };
    let peak = rows.iter().filter_map(|r| r.peak_rss_bytes).max();
    let title = format!(
        "媒体进程资源 · {} 条分钟记录 · 内存峰值 {}",
        rows.len(),
        memory(peak)
    );
    egui::CollapsingHeader::new(title)
        .id_salt("process-summary")
        .show(ui, |ui| {
            ui.weak(SCOPE);
            let (used, time) = rows.iter().fold((0u128,0u128), |(u,t),r| {
                (u+u128::from(r.cpu_us), t+u128::from(r.measured_ms))
            });
            let mean = (time>0).then(|| used as f64/(10.*time as f64));
            let gpu_peak = rows.iter().filter_map(|r|r.peak_dedicated_bytes).max();
            ui.label(format!(
                "已测 {:.1} 秒 · 平均 CPU {} · 最近内存 {} · 专用显存峰值 {}",
                time as f64/1000., cpu(mean), memory(last.rss_bytes), memory(gpu_peak)
            ));
            if rows.iter().any(|m|m.missing>0 || m.longest_gap_ms>10_000)
                || rows.windows(2).any(|p|p[0].minute+1!=p[1].minute)
            {
                ui.colored_label(ui.visuals().warn_fg_color,
                    "采样有缺失或间隔超过 10 秒，请核对下方记录。");
            }
            if rows.len()>1 {
                chart(ui,rows,peak.unwrap_or(0));
            }
            ui.weak("最新分钟在前。缺少读数时不补零。");
            let height = ui.text_style_height(&egui::TextStyle::Body);
            egui::ScrollArea::both().id_salt("process-minutes").max_height(180.)
                .show_rows(ui,height,rows.len(),|ui,range|{
                    for i in range {
                        let r=&rows[rows.len()-1-i];
                        let line = format!(
                            "第 {} 分钟 · CPU {} · 内存 {} · 峰值 {} · 显存峰值 {} · 采样 {} 次 · 缺失 {} 次 · 最长间隔 {:.1} 秒",
                            r.minute+1, cpu(r.cpu_percent()), memory(r.rss_bytes),
                            memory(r.peak_rss_bytes), memory(r.peak_dedicated_bytes),
                            r.samples, r.missing, r.longest_gap_ms as f64/1000.
                        );
                        ui.add(egui::Label::new(line).extend());
                    }
                });
        });
}

#[cfg(any(windows, target_os = "macos"))]
fn chart(ui: &mut egui::Ui, rows: &[Minute], peak: u64) {
    if peak == 0 {
        return;
    }
    let first = rows[0].minute;
    let span = rows.last().unwrap().minute.saturating_sub(first).max(1);
    let (rect, hover) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().clamp(1., 680.), 90.),
        egui::Sense::hover(),
    );
    let p = ui.painter_at(rect);
    p.rect_filled(
        rect,
        egui::CornerRadius::same(4),
        ui.visuals().extreme_bg_color,
    );
    let area = rect.shrink(5.);
    let mut previous = None;
    let color = ui.visuals().hyperlink_color;
    for row in rows {
        let Some(rss) = row.rss_bytes else {
            previous = None;
            continue;
        };
        let at = egui::pos2(
            area.left() + area.width() * row.minute.saturating_sub(first) as f32 / span as f32,
            area.bottom() - area.height() * rss as f32 / peak as f32,
        );
        if let Some((minute, point)) = previous
            && minute + 1 == row.minute
            && row.longest_gap_ms <= 10_000
            && row.missing == 0
        {
            p.line_segment([point, at], egui::Stroke::new(1.5_f32, color));
        }
        p.circle_filled(at, 1.7, color);
        previous = Some((row.minute, at));
    }
    if let Some(pointer) = hover.hover_pos() {
        let minute = first
            + (((pointer.x - area.left()) / area.width().max(1.)).clamp(0., 1.) * span as f32)
                .round() as u64;
        let label = rows
            .iter()
            .find(|r| r.minute == minute)
            .map_or_else(|| "无记录".into(), |r| memory(r.rss_bytes));
        hover.on_hover_text(format!("第 {} 分钟 · 末次内存 {label}", minute + 1));
    }
    ui.weak(format!(
        "每分钟末次内存 · 第 {} 到 {} 分钟 · 纵轴 0 到 {}",
        first + 1,
        first + span + 1,
        memory(Some(peak))
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stale_or_unavailable_sample_is_not_zero() {
        let mut m = Minute {
            samples: 1,
            observed_at_ms: 100,
            rss_bytes: Some(1 << 20),
            peak_rss_bytes: Some(1 << 20),
            ..Default::default()
        };
        let text = current(&m, 120).unwrap();
        assert!(text.contains("1.0 MiB") && text.contains("CPU 未测得") && !text.contains("显存"));
        assert!(current(&m, 99).is_none() && current(&m, 15101).is_none());
        m.rss_bytes = None;
        assert!(current(&m, 120).is_none());
        assert_ne!(memory(None), memory(Some(0)));
    }
}
