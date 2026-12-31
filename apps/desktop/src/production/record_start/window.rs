use super::{Value, Window, Windows, duration, egui};
use crate::production::automation::clock::{Picker, label as local};
use orange_program::end_timer::start::Skip;

#[derive(Default)]
pub(super) struct Panel {
    selected: bool,
    initialized: bool,
    start: Picker,
    end: Picker,
}

pub(super) fn label(w: Window) -> String {
    format!("{} 开录 → {} 停录", local(w.start), local(w.end))
}

impl Panel {
    #[cfg(test)]
    pub(super) fn set(&mut self, start: chrono::NaiveDateTime, end: chrono::NaiveDateTime) {
        self.initialized = true;
        self.start.set(start);
        self.end.set(end);
    }
    pub(super) fn select(&mut self, ui: &mut egui::Ui, available: bool) -> bool {
        if available || self.selected {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.selected, false, "倒计时");
                ui.add_enabled_ui(available, |ui| {
                    ui.selectable_value(&mut self.selected, true, "指定录制时段")
                });
            });
        }
        self.selected
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, available: bool) -> Option<Window> {
        if !available {
            ui.weak("当前媒体进程无法确认录制时段。");
            return None;
        }
        if !self.initialized {
            self.end
                .set(chrono::Local::now().naive_local() + chrono::Duration::minutes(31));
            self.initialized = true;
        }
        ui.push_id("record-begin", |ui| {
            ui.strong("开录时刻");
            self.start.show(ui);
        });
        ui.push_id("record-end", |ui| {
            ui.strong("停录时刻");
            self.end.show(ui);
        });
        ui.weak("后台继续执行。暂停或等待信号都不顺延停录。错过开始超过 2 秒不会补录，时钟异常时取消安排或提前停录。");
        let window = Window {
            start: self.start.trigger().ok()?,
            end: self.end.trigger().ok()?,
        };
        if !window.valid() {
            ui.colored_label(ui.visuals().warn_fg_color, "停录时刻必须晚于开录时刻。");
            return None;
        }
        Some(window)
    }
}

pub(super) fn display(ui: &mut egui::Ui, windows: Option<Windows>, r: &Value) {
    if let Some(s) = windows {
        if let Some(window) = s.pending {
            ui.strong(label(window));
        }
        if let Some(reason) = s.skipped {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                match reason {
                    Skip::ClockChanged => "系统时钟已变化，已取消录制时段。",
                    Skip::Missed => "已错过录制时段，未开录。",
                },
            );
        }
    }
    if r["window_closed"] == "clock_guard" {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "系统时钟异常，已提前结束本次录制。",
        );
    }
    let stop = &r["window_stop"];
    if let Some(ms) = stop["remaining_ms"].as_u64()
        && let Ok(end) = serde_json::from_value(stop["end"].clone())
    {
        ui.strong(format!(
            "{} 停录 · 剩余 {}",
            local(end),
            duration(ms.div_ceil(1000).min(86400) as u32)
        ));
        ui.weak("本次录制可提前停止，暂停不顺延。");
    }
}
