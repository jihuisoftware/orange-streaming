//! Each approval lives only on the active preview. A portable deck cannot
//! enable the microphone, presenter or narration on the receiving machine.
use super::*;

fn available(s: &Value) -> bool {
    s["card"]["narrator"] == "system" && s["card"]["read_aloud_version"] == 1
}

pub(super) fn choose(ui: &mut egui::Ui, s: &Value, selected: &mut bool) {
    if !available(s) {
        *selected = false;
        return;
    }
    ui.checkbox(selected, "同意用本机普通话公开朗读此卡正文");
    if *selected {
        ui.weak("只读正文，按角色语音声道输出。净版录像也可能包含声音。朗读需在卡片时长内完成，请留出语音延时。撤下即停止。");
    }
}

pub(super) fn attach(cmd: &mut Value, s: &Value, selected: &[bool]) -> Result<()> {
    let numbers = selected
        .iter()
        .enumerate()
        .filter_map(|(i, yes)| yes.then_some(i + 1))
        .collect::<Vec<_>>();
    if !numbers.is_empty() {
        if !available(s) {
            return Err("本场朗读条件已变化，请重新核对");
        }
        cmd["edit"]["read_aloud"] = json!(numbers);
    }
    Ok(())
}
