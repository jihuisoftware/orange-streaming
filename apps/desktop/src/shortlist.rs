//! A shortlist changes review order only. Answer and on-air actions
//! always use the original, independently checked controls.
pub(crate) mod topics;
use eframe::egui;
use orange_program::team::shortlist::{Change, LIMIT};

pub(crate) fn filter(ui: &mut egui::Ui, only: &mut bool, count: usize, shared: bool) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        changed = ui.checkbox(only, "只看候选").changed();
        ui.strong(format!(
            "{}候选 {count}/{LIMIT}",
            if shared { "团队" } else { "本场" }
        ));
        ui.weak(if shared {
            "候选仍会过期。调整顺序不会发起回答。"
        } else {
            "候选仍会过期。选答和上屏需要另行确认。"
        });
    });
    changed
}

pub(crate) fn buttons(
    ui: &mut egui::Ui,
    index: Option<usize>,
    count: usize,
    filtered: bool,
) -> Option<Change> {
    let mut command = None;
    ui.horizontal_wrapped(|ui| {
        let mut button =
            |ui: &mut egui::Ui, kind: Change, label: &str, enabled: bool, tip: &str| {
                if ui
                    .push_id(kind.key(), |ui| {
                        ui.add_enabled(enabled, egui::Button::new(label).small())
                            .on_disabled_hover_text(tip)
                            .clicked()
                    })
                    .inner
                {
                    command = Some(kind);
                }
            };
        if let Some(i) = index {
            ui.strong(format!("候选第 {} 位", i + 1));
            let tip = if filtered {
                "退出多人同问并清除昵称、正文和目标筛选后，可调整全场顺序"
            } else {
                "已在队列边界"
            };
            button(ui, Change::First, "置顶", !filtered && i > 0, tip);
            button(ui, Change::Earlier, "前移", !filtered && i > 0, tip);
            button(ui, Change::Later, "后移", !filtered && i + 1 < count, tip);
            button(ui, Change::Remove, "移出候选", true, "");
        } else {
            button(
                ui,
                Change::Add,
                "加入候选",
                count < LIMIT,
                "候选已满，请先移出一条",
            );
        }
    });
    command
}
