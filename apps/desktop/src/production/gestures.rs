//! Identical, picture-only actions for both local desks and the team console.
use eframe::egui;
use orange_program::gesture::{Action, Edit, Phase, Status};

pub(crate) fn script(ui: &mut egui::Ui, receipt: Option<orange_program::gesture::script::Receipt>) {
    if let Some(cue) = receipt.filter(|r| r.valid()) {
        ui.weak(format!("最近编排动作 · {}", cue.description()));
    }
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    scope: impl std::hash::Hash,
    s: Status,
    enabled: bool,
) -> Option<Edit> {
    let mut send = None;
    ui.push_id(("presenter-gesture", scope, s.revision), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong("形象动作");
            for action in [Action::Greet, Action::Blink, Action::Stop] {
                let edit = Edit {
                    revision: s.revision,
                    action,
                };
                let supported = match action {
                    Action::Greet => s.greet_ms > 0,
                    Action::Blink => s.blink,
                    Action::Stop => s.last.is_some_and(|e| e.phase == Phase::Running),
                };
                if !supported {
                    continue;
                }
                let help = match action {
                    Action::Greet => format!(
                        "立即播放角色包中的问候动作，约 {:.2} 秒",
                        s.greet_ms as f32 / 1000.
                    ),
                    Action::Blink => "立即眨眼 0.2 秒".into(),
                    Action::Stop => "结束当前动作，继续语音和自然眨眼".into(),
                };
                if ui
                    .add_enabled(enabled && s.allows(edit), egui::Button::new(action.label()))
                    .on_hover_text(help)
                    .clicked()
                {
                    send = Some(edit);
                }
            }
            if s.pending {
                ui.spinner();
                ui.label("动作等待播出");
            }
        });
        if let Some(event) = s.last.filter(|e| e.valid()) {
            ui.weak(event.description())
                .on_hover_text("记录节目端提交的动作画面。形象被遮挡或隐藏时，观众可能看不到。");
        }
    });
    send
}
