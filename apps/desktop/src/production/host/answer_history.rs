//! Render only acknowledged limits. Switching the next prompt's context
//! never deletes the six-turn conversation or changes independent answers.
use eframe::egui;
use orange_program::presenter::{FOLLOWUP_DELAYS_MS, HISTORY_LIMIT};
use serde_json::{Value, json};

fn settings(memory: &Value) -> Option<(usize, usize, u64)> {
    let limit = usize::try_from(memory["context_limit"].as_u64()?).ok()?;
    let retained = usize::try_from(memory["turns"].as_u64()?).ok()?;
    if !(1..=HISTORY_LIMIT).contains(&limit)
        || retained > HISTORY_LIMIT
        || memory["included_turns"] != limit.min(retained)
    {
        return None;
    }
    Some((limit, retained, memory["revision"].as_u64()?))
}

fn counts(state: &Value) -> Option<String> {
    let skipped = state["skipped"].as_u64()?;
    let completed = state["completed"].as_u64()?;
    let cancelled = state["cancelled"].as_u64()?;
    let attempts = state["attempts"].as_u64()?;
    (completed.checked_add(cancelled)?<=attempts).then(||format!("本场预备 · 调用前跳过 {skipped} 次 · 已发起 {attempts} 次 · 完成 {completed} 次 · 中途取消 {cancelled} 次"))
}
pub(crate) fn show(ui: &mut egui::Ui, memory: &Value, enabled: bool) -> Option<Value> {
    let (limit, retained, expected) = settings(memory)?;
    let allowed = enabled && memory["can_change"] == true && memory["busy"] == false;
    let mut command = None;
    ui.horizontal_wrapped(|ui| {
        ui.label("连续问答 · 最多参考");
        ui.add_enabled_ui(allowed, |ui| {
            for n in 1..=HISTORY_LIMIT {
                if ui.selectable_label(n == limit, n.to_string()).clicked() && n != limit {
                    command = Some(
                        json!({"command":"set_dialogue_context","expected":expected,"limit":n}),
                    );
                }
            }
        });
        ui.label("轮");
    });
    ui.weak(format!("下次参考最近 {} 轮 · 本场保留 {retained}/{HISTORY_LIMIT} 轮",limit.min(retained)))
        .on_hover_text("只影响连续文字和语音问答及其商品追问。缩短范围可减少模型输入，可能遗漏较早的信息。调大后可再次引用仍保留的对话。更改后重新统计首音耗时。");
    let state = &memory["preparation"];
    if let Some(on) = state["enabled"].as_bool() {
        let mut next = on;
        if ui.add_enabled(allowed,egui::Checkbox::new(&mut next,"本场记忆滚动后自动预备追问（每次额外调用一次本机模型）"))
            .on_hover_text("仅在直接回答播完、旧对话移出参考范围后处理。使用同一模型和保留范围内的对话，预备结果不播出。可能增加 CPU 或显存负载。新问题优先。更改参考轮数或清空记忆会关闭此选项。")
            .changed(){
            command=Some(json!({"command":"prepare_followups","expected":expected,"enabled":next}));
        }
        if on {
            if let Some(ms) = state["delay_ms"]
                .as_u64()
                .filter(|v| FOLLOWUP_DELAYS_MS.contains(v))
            {
                ui.horizontal_wrapped(|ui|{
                    ui.label("回答后等待");
                    ui.add_enabled_ui(allowed,|ui|{
                        for (value,label) in FOLLOWUP_DELAYS_MS.into_iter().zip(["立即","1.5 秒","3 秒","5 秒"]){
                            if ui.selectable_label(value==ms,label).clicked() && ms!=value{
                                command=Some(json!({"command":"prepare_followups","expected":expected,
                                    "enabled":true,"delay_ms":value}));
                            }
                        }
                    });
                }).response.on_hover_text("在等待结束前提交新问题，或启动受保护的语音提问，本次不调用模型。改变等待时间会重置首音统计。");
                if let Some(ticket) = state["ticket"].as_u64() {
                    let label = if state["phase"] == "waiting" {
                        "跳过本次预备"
                    } else {
                        "停止本次预备"
                    };
                    if ui.add_enabled(allowed, egui::Button::new(label)).clicked() {
                        command = Some(json!({"command":"skip_followup","ticket":ticket}));
                    }
                }
                if let Some(text) = counts(state) {
                    ui.weak(text);
                }
            }
            match state["phase"].as_str() {
                Some("waiting") => {
                    if let Some(ms) = state["remaining_ms"].as_u64() {
                        ui.weak(format!("等待提问 · {:.1} 秒后开始预备", ms as f64 / 1000.));
                    }
                }
                Some("working") => {
                    ui.weak("正在预备 · 可直接提问，无需等待");
                }
                Some("ready") => {
                    if let Some(ms) = state["elapsed_ms"].as_u64() {
                        ui.weak(format!("追问预备完成 · {ms} ms · 实际复用取决于本机模型"));
                    }
                }
                Some("failed") => {
                    ui.weak("未完成预备，下一问按正常流程处理");
                }
                _ => {
                    ui.weak("直接问答超出参考轮数后开始预备");
                }
            }
        }
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counters_distinguish_skips_and_cancellations() {
        assert!(counts(&Value::Null).is_none());
        let mut state = json!({"attempts":4,"completed":2,"cancelled":1,"skipped":9});
        assert!(counts(&state).unwrap().contains("调用前跳过 9 次"));
        state["completed"] = 4.into();
        assert!(counts(&state).is_none());
    }
    #[test]
    fn desk_requires_supported_and_consistent_memory() {
        assert!(settings(&json!({"turns":4,"revision":4})).is_none());
        let mut state = json!({"turns":4,"included_turns":2,"context_limit":2,"revision":5});
        assert_eq!(settings(&state), Some((2, 4, 5)));
        for n in [0, 3, 7] {
            state["context_limit"] = n.into();
            assert!(settings(&state).is_none());
        }
    }
}
