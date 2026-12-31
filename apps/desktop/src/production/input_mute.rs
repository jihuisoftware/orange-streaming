//! Mute immediately. Releasing one input requires a separate confirmation
//! tied to the active session, standby generation, input and mix snapshot.
use eframe::egui;
use orange_program::mix::{
    Levels,
    input_mute::{Edit, Input, Outcome, Status},
};
use serde_json::Value;

#[cfg(test)]
mod tests;
mod timer;
pub(crate) fn status(mix: &Value) -> Option<Status> {
    if mix["switchable"] != true {
        return None;
    }
    serde_json::from_value::<Status>(mix["input_mute"].clone())
        .ok()
        .filter(|s| s.valid())
}
pub(crate) fn shortcut(ui: &egui::Ui) -> bool {
    ui.input(|i| {
        i.focused
            && i.events.iter().any(|event| {
                matches!(event, egui::Event::Key{
            key:egui::Key::F3,
            pressed:true,
            repeat:false,
            modifiers,..
        } if modifiers.is_none())
            })
    })
}
pub(crate) fn summary(ui: &mut egui::Ui, mix: &Value) {
    let Some(s) = status(mix) else { return };
    timer::countdown(ui, mix, s);
    let locks = s.locks();
    let label = match (locks.microphone, locks.system) {
        _ if s.pending => "输入静音切换中",
        (true, true) => "麦克风与系统声已锁定静音",
        (true, false) => "麦克风已锁定静音",
        (false, true) => "系统声已锁定静音",
        _ => return,
    };
    ui.colored_label(ui.visuals().warn_fg_color, label);
}

#[derive(Default)]
pub(crate) struct Panel {
    confirm: Option<Confirmation>,
}
#[derive(PartialEq, Eq)]
struct Confirmation {
    capture: Option<orange_program::mix::input_mute::Capture>,
    session: String,
    revision: u64,
    mix: u64,
    gate: u64,
    input: Input,
}
impl Panel {
    pub fn cancel(&mut self) {
        self.confirm = None;
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        mix: &Value,
        gate: Option<u64>,
        enabled: bool,
        studio: bool,
    ) -> Option<Edit> {
        let Some(s) = status(mix) else {
            self.cancel();
            return None;
        };
        let (Some(version), Ok(levels)) = (
            mix["version"].as_u64(),
            serde_json::from_value::<Levels>(mix["levels"].clone()),
        ) else {
            self.cancel();
            return None;
        };
        let capture = timer::eligible(mix, &levels);
        let reserved = mix["question_input"]["ticket"]
            .as_u64()
            .is_some_and(|n| n > 0);
        if reserved {
            ui.weak("正在保护语音提问，暂不能解除输入静音锁。");
        }
        let stable = enabled
            && !reserved
            && gate.is_some()
            && !s.pending
            && s.through_48k > 0
            && mix["applied_version"] == version
            && mix["input_change"]["state"] != "pending";
        if !stable
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
            || self.confirm.as_ref().is_some_and(|c| {
                c.session != session
                    || c.revision != s.revision()
                    || c.mix != version
                    || Some(c.gate) != gate
                    || c.capture.is_some() && c.capture != capture
            })
        {
            self.cancel();
        }
        let locks = s.locks();
        timer::countdown(ui, mix, s);
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            let label = if studio {
                "静音双输入  F3"
            } else {
                "静音双输入"
            };
            if ui
                .add_enabled(enabled, egui::Button::new(label))
                .on_hover_text("锁定麦克风和系统声的推流、录像和监听。画面、素材和主持语音继续。")
                .clicked()
            {
                edit = Some(Edit::Mute { input: Input::Both });
            }
            for input in [Input::Microphone, Input::System] {
                let name = input.label();
                if locks.holds(input) {
                    if ui
                        .add_enabled(
                            stable,
                            egui::Button::new(format!("解除{name}静音锁…"))
                                .fill(ui.visuals().faint_bg_color),
                        )
                        .on_disabled_hover_text("请等待设备和调音台就绪，并先退出备用。")
                        .clicked()
                    {
                        self.confirm = Some(Confirmation {
                            capture: if input == Input::Microphone {
                                capture
                            } else {
                                None
                            },
                            session: session.to_owned(),
                            input,
                            gate: gate.unwrap(),
                            mix: version,
                            revision: s.revision(),
                        });
                    }
                } else if ui
                    .add_enabled(enabled, egui::Button::new(format!("锁定{name}静音")))
                    .clicked()
                {
                    edit = Some(Edit::Mute { input });
                }
            }
            if s.pending {
                ui.spinner();
                ui.label("等待混音确认");
            }
        });
        if edit.is_some() {
            self.cancel();
            return edit;
        }
        if let Some(last) = s.last {
            let color = if last.outcome == Outcome::Cancelled || locks.microphone || locks.system {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.colored_label(color, last.description());
            if locks.microphone || locks.system {
                ui.weak("静音锁覆盖推流、录像与监听。已连接的设备仍在采集，切换设备或应用混音后仍会静音。");
            }
        }
        if let Some(c) = &self.confirm {
            let input = c.input;
            let name = input.label();
            let mic = input == Input::Microphone;
            let key = if mic { "microphone" } else { "system" };
            let fader = if mic {
                levels.microphone
            } else {
                levels.system
            };
            let routes = [
                ("推流", levels.routes.stream),
                ("录像", levels.routes.recording),
                ("监听", levels.routes.monitor),
            ]
            .into_iter()
            .filter_map(|(name, r)| (if mic { r.microphone } else { r.system }).then_some(name))
            .collect::<Vec<_>>();
            let mut cancel = false;
            ui.group(|ui| {
                ui.strong(format!("解除{name}静音锁？"));
                if mix[key].is_null() {
                    ui.label("此输入未连接。解锁不会打开设备，稍后连接的设备将按调音台设置送出。");
                } else if mix[key]["active"] != true {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "输入尚未就绪。常规解锁后，设备恢复时可能自动送出声音。",
                    );
                }
                if levels.mute_all || fader.gain() == 0 || routes.is_empty() {
                    ui.label("当前混音仍然静音或没有送出通路。解除后再改动混音可能送出声音。");
                } else {
                    ui.label(format!(
                        "本场设置 · {}% · {}",
                        fader.percent,
                        routes.join("、")
                    ));
                }
                if let Some(timed) = timer::buttons(ui, c, s) {
                    edit = Some(timed);
                    cancel = true;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("确认解除{name}静音锁")).clicked() {
                        edit = Some(Edit::Release {
                            input,
                            revision: c.revision,
                            mix: c.mix,
                            gate: c.gate,
                            through_48k: s.through_48k,
                        });
                        cancel = true;
                    }
                    cancel |= ui.button("保持锁定").clicked();
                });
            });
            if cancel {
                self.cancel();
            }
        }
        edit
    }
}
