mod colors;
use eframe::egui;
use orange_program::scene::transition::{Effect, Transition};
use serde_json::Value;

pub(crate) struct Panel {
    colors: colors::Editor,
    effect: Effect,
    duration_ms: u16,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            colors: Default::default(),
            effect: Effect::Cut,
            duration_ms: 600,
        }
    }
}
pub fn progress(ui: &mut egui::Ui, status: &Value) {
    if let (Some(name), Some(elapsed), Some(total)) = (
        status["target"].as_str(),
        status["elapsed_ms"].as_u64(),
        status["duration_ms"].as_u64(),
    ) && total > 0
    {
        let effect = serde_json::from_value::<Effect>(status["effect"].clone())
            .map(|e| e.label())
            .unwrap_or("转场");
        ui.add(
            egui::ProgressBar::new(elapsed as f32 / total as f32)
                .text(format!("{effect} → {name} · {elapsed} / {total} ms")),
        );
    }
}
impl Panel {
    #[cfg(test)]
    pub(crate) fn configured(effect: Effect, duration_ms: u16) -> Self {
        let mut colors = colors::Editor::default();
        colors.sync(effect);
        Self {
            colors,
            effect,
            duration_ms,
        }
    }
    #[cfg(test)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        enabled: bool,
        supported: bool,
    ) -> Option<Transition> {
        self.controls(ui, name, enabled, supported, "切到直播", true)
    }
    pub(crate) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        enabled: bool,
        supported: bool,
        action: &str,
        allow_key: bool,
    ) -> Option<Transition> {
        if supported {
            ui.add_enabled_ui(enabled, |ui| self.settings(ui));
        }
        let clicked = ui
            .add_enabled(enabled, egui::Button::new(format!("{action} · {name}  F9")))
            .on_hover_text("将已准备好的预览场景切到节目。转场结束前不能再次切换。")
            .clicked();
        let shortcut = allow_key
            && enabled
            && !ui.ctx().wants_keyboard_input()
            && !ui.ctx().is_using_pointer()
            && ui.input(|i| {
                i.focused
                    && i.events.iter().any(|event| {
                        matches!(event, egui::Event::Key {
                        key:egui::Key::F9, pressed:true, repeat:false, modifiers, ..
                    } if modifiers.is_none())
                    })
            });
        if !enabled || !(clicked || shortcut) {
            return None;
        }
        Some(if supported {
            self.selected()
        } else {
            Transition::default()
        })
    }

    pub(crate) fn set(&mut self, transition: Transition) {
        self.colors.sync(transition.effect);
        self.effect = transition.effect;
        if transition.effect != Effect::Cut {
            self.duration_ms = transition.duration_ms;
        }
    }
    pub(crate) fn settings(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("transition")
            .selected_text(self.effect.label())
            .show_ui(ui, |ui| {
                for effect in Effect::ALL {
                    let selected =
                        std::mem::discriminant(&self.effect) == std::mem::discriminant(&effect);
                    if ui.selectable_label(selected, effect.label()).clicked() {
                        self.effect = self.colors.choose(effect);
                    }
                }
            });
        self.colors.show(ui, &mut self.effect);
        if self.effect.is_zoom() {
            ui.weak(match self.effect {
                Effect::GrowBottomLeft | Effect::GrowBottomRight => {
                    "新场景从所选角落放大，逐渐盖住原场景。原场景保持原位。"
                }
                _ => "原场景向所选角落缩小，露出保持原位的新场景。",
            });
        }
        if self.effect.is_slide() {
            ui.weak(match self.effect {
                Effect::CoverLeft | Effect::CoverRight | Effect::CoverUp | Effect::CoverDown => {
                    "新场景滑入，原场景保持原位。方向指新场景的移动方向。"
                }
                _ => "原场景滑出，露出保持原位的新场景。方向指原场景的移动方向。",
            });
        }
        if self.effect != Effect::Cut {
            ui.add(
                egui::Slider::new(
                    &mut self.duration_ms,
                    Transition::MIN_MS..=Transition::MAX_MS,
                )
                .step_by(f64::from(Transition::STEP_MS))
                .suffix(" ms")
                .text("时长"),
            );
        }
    }
    pub(crate) fn selected(&self) -> Transition {
        if self.effect != Effect::Cut {
            Transition {
                effect: self.effect,
                duration_ms: self.duration_ms,
            }
        } else {
            Transition::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holding_f9_does_not_retrigger_and_editing_text_blocks_it() {
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let mut text = String::new();
        let mut frame = |pressed: bool, editing: bool| {
            let mut result = None;
            let _ = ctx.run(
                egui::RawInput {
                    focused: true,
                    events: vec![egui::Event::Key {
                        key: egui::Key::F9,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let field = ui.text_edit_singleline(&mut text);
                        if editing {
                            field.request_focus();
                        }
                        result = panel.show(ui, "新场景", true, true);
                    });
                },
            );
            result
        };
        assert_eq!(frame(true, false), Some(Transition::default()));
        assert_eq!(frame(true, false), None);
        assert_eq!(frame(false, false), None);
        assert_eq!(frame(true, true), None);
    }

    #[test]
    fn hotkey_requires_focus_readiness_and_a_fresh_unmodified_press() {
        let ctx = egui::Context::default();
        let mut panel = Panel::configured(Effect::WipeLeft, 800);
        let mut press = |enabled, focused, repeat, modifiers, supported| {
            let mut result = None;
            let _ = ctx.run(
                egui::RawInput {
                    focused,
                    events: vec![
                        egui::Event::Key {
                            key: egui::Key::F9,
                            physical_key: None,
                            pressed: true,
                            repeat,
                            modifiers,
                        },
                        egui::Event::Key {
                            key: egui::Key::F9,
                            physical_key: None,
                            pressed: false,
                            repeat: false,
                            modifiers,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = panel.show(ui, "下一个", enabled, supported);
                    });
                },
            );
            result
        };
        let none = egui::Modifiers::NONE;
        assert!(press(false, true, false, none, true).is_none());
        assert!(press(true, false, false, none, true).is_none());
        assert!(press(true, true, false, egui::Modifiers::CTRL, true).is_none());
        assert_eq!(
            press(true, true, false, none, true),
            Some(Transition {
                effect: Effect::WipeLeft,
                duration_ms: 800
            })
        );
        assert_eq!(
            press(true, true, false, none, false),
            Some(Transition::default())
        );
    }
}
