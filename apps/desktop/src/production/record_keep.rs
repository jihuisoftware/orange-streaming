//! Pin individual files while a recording is still using rolling retention.
use eframe::egui;
use orange_program::recording::retention::{Keep, Status};
use serde_json::Value;

pub(crate) fn show(
    ui: &mut egui::Ui,
    session: Option<&str>,
    rec: &Value,
    enabled: bool,
) -> Option<Keep> {
    let session = session?;
    let run = rec["run"].as_u64()?;
    let limit = u16::try_from(rec["keep_recent"].as_u64()?).ok()?;
    let status: Status = serde_json::from_value(rec.get("protection")?.clone()).ok()?;
    let active = matches!(
        rec["state"].as_str(),
        Some("recording" | "paused" | "pausing" | "waiting_keyframe")
    );
    if status.count == 0 && !active {
        return None;
    }
    let mut action = None;
    ui.push_id(("recording-retention", session, run), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "滚动保留最近 {limit} 段 · 额外保留 {} 段",
                status.count
            ));
            if let Some(last) = status.last {
                ui.label(format!("本次录制最近保留第 {last} 段"));
            }
            if status.pending > 0 {
                ui.spinner();
                ui.label("正在登记到场次记录");
            }
        });
        if status.unconfirmed > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{} 个分段已排除在滚动清理之外，但历史标记未确认，请核对录像目录。",
                    status.unconfirmed
                ),
            );
        }
        if !active {
            return;
        }
        ui.weak("选中的文件不再滚动清理，会额外占用磁盘空间。保留不会结束当前文件。");
        let mut rows = status.candidates.iter();
        let mut button =
            |ui: &mut egui::Ui, c: &orange_program::recording::retention::Candidate| {
                let current = !c.closed && rec["parts"] == c.part && rec["state"] == "recording";
                let label = if current {
                    format!("保留本段 · 第 {} 段", c.part)
                } else {
                    format!("保留第 {} 段", c.part)
                };
                ui.push_id(c.part, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let request = Keep {
                            run,
                            part: c.part,
                            limit,
                        };
                        if ui
                            .add_enabled(enabled && request.valid(), egui::Button::new(label))
                            .clicked()
                        {
                            action = Some(request);
                        }
                        ui.label(format!(
                            "{:.1} 秒 · {}",
                            c.duration_ms as f64 / 1000.,
                            if c.closed {
                                "已封存"
                            } else if current {
                                "录制中"
                            } else {
                                "收尾中"
                            }
                        ));
                    });
                });
            };
        for c in rows.by_ref().take(2) {
            button(ui, c);
        }
        if rows.len() > 0 {
            ui.collapsing(format!("其他可保留分段（{}）", rows.len()), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(160.)
                    .id_salt("keep-parts")
                    .show(ui, |ui| {
                        for c in rows {
                            button(ui, c);
                        }
                    });
            });
        }
    });
    action
}
