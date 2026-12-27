//! One optional media change on the first programme frame of an entry.
use eframe::egui;
use orange_program::mix::media_fade::{LABELS, MAX_MS, Spec, Targets};
use serde_json::Value;
#[cfg(test)]
mod tests;

pub(super) fn row(ui: &mut egui::Ui, value: &mut Option<Spec>) {
    let mut on = value.is_some();
    if ui.checkbox(&mut on, "切入时调整素材音量").changed() {
        *value = on.then_some(Spec {
            fade_ms: 1000,
            targets: Targets::default(),
        });
    }
    let Some(spec) = value else { return };
    let t = &mut spec.targets;
    ui.horizontal_wrapped(|ui| {
        ui.label("淡变时长");
        ui.add(
            egui::DragValue::new(&mut spec.fade_ms)
                .range(0..=MAX_MS)
                .speed(20.)
                .suffix(" ms"),
        );
        if ui.small_button("立即切换音量").clicked() {
            spec.fade_ms = 0;
        }
        if ui.small_button("还原三路音量").clicked() {
            *t = Targets {
                stream: Some(100),
                recording: Some(100),
                monitor: Some(100),
            };
        }
    });
    for (label, target) in LABELS
        .into_iter()
        .zip([&mut t.stream, &mut t.recording, &mut t.monitor])
    {
        ui.push_id(label, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut selected = target.is_some();
                if ui.checkbox(&mut selected, format!("{label}目标")).changed() {
                    *target = selected.then_some(100);
                }
                if let Some(n) = target {
                    ui.add(egui::DragValue::new(n).range(0..=100).suffix("%"));
                    for v in [0, 25, 50, 100] {
                        ui.selectable_value(n, v, format!("{v}%"));
                    }
                } else {
                    ui.weak("沿用当前设置");
                }
            });
        });
    }
    ui.weak("从切入首帧开始，可跨场景继续。100% 沿用原混音，0% 关闭此路素材声音。");
}

pub(super) fn active(ui: &mut egui::Ui, s: &Value) {
    let plan = &s["scene"]["playlist"]["media_fades"];
    let Some(prior) = plan["prior"].as_u64() else {
        return;
    };
    if let Ok(next) = serde_json::from_value::<Spec>(plan["next"].clone())
        && next.valid()
    {
        ui.weak(next.description());
    }
    let held = LABELS
        .iter()
        .enumerate()
        .filter_map(|(i, &label)| {
            (plan["lanes"][i] == true
                && s["media_fade"]["manual"][i]
                    .as_u64()
                    .is_some_and(|v| v > prior))
            .then_some(label)
        })
        .collect::<Vec<_>>();
    if !held.is_empty() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "本次轮播现场优先 · {}，后续自动淡变会跳过这些通路。",
                held.join("、")
            ),
        );
    }
}
