//! Delayed clipping is separate from the immediate F4 operation. The worker
//! selects the recording timeline and owns the pending cut after handoff.
use super::{Operation, Value, egui};
use orange_sessions::clips::POST_ROLL;

pub(super) fn controls(
    ui: &mut egui::Ui,
    cache: &Value,
    seconds: u64,
    allowed: bool,
    ready: bool,
) -> Option<Operation> {
    if cache["postroll_version"] != 1 {
        return None;
    }
    let mut action = None;
    let plan = &cache["collecting"];
    if plan.is_object() {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            let before = plan["before_ms"].as_u64().unwrap_or(0) as f64 / 1000.;
            if plan["waiting_audio"] == true {
                ui.label("延后保存 · 等待录制音频对齐");
            } else {
                let remaining = plan["remaining_ms"].as_u64().unwrap_or(0);
                ui.strong(format!(
                    "延后保存 · 已保留前 {before:.1} 秒 · 后续还需 {} 秒",
                    remaining.div_ceil(1000)
                ));
            }
            if ui
                .add_enabled(allowed, egui::Button::new("取消延后保存"))
                .clicked()
            {
                action = Some(Operation::CancelAfter);
            }
        });
    } else if cache["saving"] != true {
        ui.horizontal_wrapped(|ui|{
            ui.label("含后续画面");
            for n in POST_ROLL.into_iter().filter(|&n|u64::from(n)<seconds) {
                let lead=seconds-u64::from(n);
                if ui.add_enabled(ready,egui::Button::new(format!("再录 {n} 秒")))
                    .on_hover_text(format!("自动另存触发前最多 {lead} 秒和之后 {n} 秒，合计约 {seconds} 秒。前段从可用关键帧开始。后台也会执行。"))
                    .clicked(){
                    action=Some(Operation::SaveAfter{seconds:n});
                }
            }
        });
        ui.weak(format!(
            "后续时间计入 {seconds} 秒上限。F4 仍立即保存当前缓存。"
        ));
    }
    action
}
