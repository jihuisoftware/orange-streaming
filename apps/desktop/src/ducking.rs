//! Shared speech ducking controls for the rehearsal desk and on-air mixers.
use eframe::egui;
use orange_program::mix::{DuckTarget, DuckTrigger, Ducking, Levels, Meter};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

pub(crate) fn meter(ui: &mut egui::Ui, m: Meter) {
    for (title, amount) in [
        ("素材", m.reduction_percent),
        ("系统", m.system_reduction_percent),
    ] {
        if amount > 0 {
            ui.weak(format!("{title} −{amount}%"))
                .on_hover_text("本路当前自动压低的音量比例。限幅和推子另计。");
        }
    }
}

pub(crate) fn detector(ui: &mut egui::Ui, threshold: i8, readings: [u16; 3]) {
    let fraction = |db: f32| ((db + 66.) / 66.).clamp(0., 1.);
    ui.horizontal_wrapped(|ui| {
        ui.weak("触发电平");
        for (title, peak) in ["推流", "录制", "监听"].into_iter().zip(readings) {
            let db = 20. * (f32::from(peak.max(1)) / 32768.).log10();
            let label = if peak == 0 {
                format!("{title} · 静音")
            } else {
                format!("{title} · {db:.1} dBFS")
            };
            let bar = ui.add(
                egui::ProgressBar::new(fraction(db))
                    .desired_width(136.)
                    .text(label),
            );
            let x = bar.rect.left() + bar.rect.width() * fraction(f32::from(threshold));
            let stroke = egui::Stroke::new(2.0_f32, ui.visuals().warn_fg_color);
            let top = bar.rect.top();
            let bottom = bar.rect.bottom();
            ui.painter().vline(x, top..=top + 4., stroke);
            ui.painter().vline(x, bottom - 4.0..=bottom, stroke);
            bar.on_hover_text(format!(
                "当前阈值 {threshold} dBFS。显示本路最响的 10 毫秒触发电平。"
            ));
        }
    });
}

pub(crate) fn live_detector(ui: &mut egui::Ui, mix: &Value, applied: Levels) {
    if applied.duck_background
        && mix["custom_ducking"] == true
        && mix["applied_version"] == mix["version"]
    {
        let readings = ["stream", "recording", "monitor"].map(|k| {
            mix["outputs"][k]["duck_rms"]
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .unwrap_or(0)
        });
        ui.weak("以下电平和标线使用本场已生效的设置。");
        detector(ui, applied.ducking.threshold_db, readings);
    }
}

pub(crate) fn controls(ui: &mut egui::Ui, levels: &mut Levels, supported: bool) {
    if !supported {
        ui.checkbox(&mut levels.duck_background, "讲话时自动压低素材音量")
            .on_hover_text("当前媒体进程仅支持默认参数，讲话时将素材音量降至 25%。");
        return;
    }
    ui.checkbox(&mut levels.duck_background, "讲话时自动压低背景音")
        .on_hover_text("每个输出按自己的音频路由判断。不会开启采集、解除静音或改变声音去向。");
    if !levels.duck_background {
        return;
    }
    let tune = &mut levels.ducking;
    ui.horizontal_wrapped(|ui| {
        ui.label("触发来源");
        ui.selectable_value(&mut tune.trigger, DuckTrigger::Either, "麦克风或角色");
        ui.selectable_value(&mut tune.trigger, DuckTrigger::Microphone, "仅麦克风");
        ui.selectable_value(&mut tune.trigger, DuckTrigger::Presenter, "仅角色语音");
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("压低对象");
        ui.selectable_value(&mut tune.target, DuckTarget::Media, "素材与测试音");
        ui.selectable_value(&mut tune.target, DuckTarget::System, "仅系统声音");
        ui.selectable_value(&mut tune.target, DuckTarget::Both, "素材和系统声音");
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("讲话阈值");
        ui.add(
            egui::DragValue::new(&mut tune.threshold_db)
                .range(Ducking::THRESHOLD)
                .suffix(" dBFS"),
        )
        .on_hover_text("按每 10 毫秒的平均能量检测。数值越低越灵敏，噪声大时请提高阈值。");
        ui.label("降至");
        ui.add(egui::Slider::new(&mut tune.floor_percent, Ducking::FLOOR).suffix("%"))
            .on_hover_text("讲话时保留的音量比例。0% 会让对应背景音暂时静音。");
    });
    ui.horizontal_wrapped(|ui| {
        for (label, ms, range) in [
            ("压低", &mut tune.attack_ms, Ducking::ATTACK),
            ("保持", &mut tune.hold_ms, Ducking::HOLD),
            ("恢复", &mut tune.release_ms, Ducking::RELEASE),
        ] {
            ui.label(label);
            ui.add(egui::DragValue::new(ms).range(range).suffix(" ms"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .small_button("轻柔伴奏")
            .on_hover_text("降至 55% · 压低 100 ms · 保持 350 ms · 恢复 850 ms")
            .clicked()
        {
            *tune = Ducking {
                floor_percent: 55,
                attack_ms: 100,
                hold_ms: 350,
                release_ms: 850,
                ..*tune
            };
        }
        if ui
            .small_button("突出解说")
            .on_hover_text("降至 15% · 压低 20 ms · 保持 450 ms · 恢复 300 ms")
            .clicked()
        {
            *tune = Ducking {
                floor_percent: 15,
                attack_ms: 20,
                hold_ms: 450,
                release_ms: 300,
                ..*tune
            };
        }
        if ui.small_button("恢复压低默认值").clicked() {
            *tune = Ducking::default();
        }
    });
    if tune.target != DuckTarget::Media {
        ui.weak("系统声音可能包含连麦嘉宾和其他应用，讲话时也会被压低。");
    }
}

#[derive(Default)]
pub(crate) struct Live {
    draft: Option<(String, u64, Levels)>,
}
impl Live {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, s: &Value, enabled: bool) -> Option<Value> {
        let mix = &s["mix"];
        if mix["custom_ducking"] != true {
            self.draft = None;
            return None;
        }
        let id = s["session_id"].as_str()?;
        let version = mix["version"].as_u64()?;
        let current: Levels = serde_json::from_value(mix["levels"].clone()).ok()?;
        if !current.valid() {
            return None;
        }
        if self
            .draft
            .as_ref()
            .is_none_or(|(prev, v, _)| prev != id || *v != version)
        {
            self.draft = Some((id.to_owned(), version, current));
        }
        let draft = &mut self.draft.as_mut()?.2;
        let mut command = None;
        ui.collapsing("本场讲话压低", |ui| {
            ui.weak("只修改当前播出的自动压低。之后「应用调音台参数」会用预演设置覆盖本场混音。");
            controls(ui, draft, true);
            live_detector(ui, mix, current);
            if *draft != current {
                ui.horizontal_wrapped(|ui| {
                    let ready = enabled
                        && mix["applied_version"] == version
                        && mix["input_change"]["state"] != "pending";
                    if ui
                        .add_enabled(ready, egui::Button::new("应用本场压低"))
                        .clicked()
                    {
                        let edit = Levels {
                            duck_background: draft.duck_background,
                            ducking: draft.ducking,
                            ..current
                        };
                        command =
                            Some(json!({"command":"set_levels","expected":version,"levels":edit}));
                    }
                    if ui.button("放弃压低调整").clicked() {
                        *draft = current;
                    }
                });
            }
        });
        command
    }
}
