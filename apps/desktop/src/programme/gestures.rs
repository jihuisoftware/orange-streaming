//! The action marks are part of the segment. Dragging an offset never
//! moves it outside its neighbours or modifies the current programme.
use eframe::egui;
use orange_program::gesture::{
    Action,
    script::{LIMIT, MAX_MS, MIN_GAP_MS, Mark},
};

fn range(marks: &[Mark], index: usize) -> std::ops::RangeInclusive<u32> {
    let start = if index == 0 {
        0
    } else {
        marks[index - 1].at_ms.saturating_add(MIN_GAP_MS)
    };
    let end = marks
        .get(index + 1)
        .map_or(MAX_MS, |v| v.at_ms.saturating_sub(MIN_GAP_MS));
    start..=end.max(start)
}
fn append(marks: &[Mark]) -> Option<u32> {
    if marks.len() >= LIMIT {
        return None;
    }
    match marks.last() {
        None => Some(0),
        Some(last) if last.at_ms <= MAX_MS - MIN_GAP_MS => Some((last.at_ms + 1500).min(MAX_MS)),
        _ => None,
    }
}

pub(crate) fn summary(ui: &mut egui::Ui, marks: &[Mark]) {
    if !marks.is_empty() {
        ui.weak(
            marks
                .iter()
                .map(|m| format!("{:.3} 秒 {}", m.at_ms as f64 / 1000., m.action.label()))
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
}
pub(super) fn edit(ui: &mut egui::Ui, segment: Option<usize>, marks: &mut Vec<Mark>) -> bool {
    let label = if segment.is_some() {
        "本段形象动作"
    } else {
        "开场词形象动作"
    };
    let changed = egui::CollapsingHeader::new(label)
        .id_salt(("programme-gestures", segment))
        .show(ui, |ui| controls(ui, segment.is_none(), marks))
        .body_returned
        .unwrap_or(false);
    summary(ui, marks);
    changed
}

fn controls(ui: &mut egui::Ui, opening: bool, marks: &mut Vec<Mark>) -> bool {
    if opening {
        ui.weak("仅在填写了开场词时执行，节目循环不重复开场词。");
    }
    ui.weak(format!("从本段画面开始计时。可安排 {LIMIT} 个动作，至少间隔 {MIN_GAP_MS} 毫秒。超出本段或角色不支持时跳过。"));
    let mut changed = false;
    let mut remove = None;
    for i in 0..marks.len() {
        let legal = range(marks, i);
        let m = &mut marks[i];
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("#{}", i + 1));
                let offset = egui::DragValue::new(&mut m.at_ms)
                    .range(legal)
                    .speed(10.)
                    .suffix(" ms");
                changed |= ui.add(offset).changed();
                egui::ComboBox::from_id_salt("action")
                    .selected_text(m.action.label())
                    .show_ui(ui, |ui| {
                        for action in [Action::Greet, Action::Blink, Action::Stop] {
                            changed |= ui
                                .selectable_value(&mut m.action, action, action.label())
                                .changed();
                        }
                    });
                if ui.small_button("移除动作").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        marks.remove(i);
        changed = true;
    }
    let next = append(marks);
    ui.horizontal_wrapped(|ui| {
        for (action, label) in [
            (Action::Greet, "添加问候"),
            (Action::Blink, "添加眨眼"),
            (Action::Stop, "添加结束点"),
        ] {
            if ui
                .add_enabled(next.is_some(), egui::Button::new(label).small())
                .clicked()
                && let Some(at_ms) = next
            {
                marks.push(Mark { action, at_ms });
                changed = true;
                break;
            }
        }
    });
    ui.weak("现场手动动作优先。编排的结束点只结束本段自动动作。");
    changed
}
