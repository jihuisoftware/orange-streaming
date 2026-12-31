//! Speech processors share the same editors on the rehearsal and live desks.
pub(crate) mod equalizer;
use eframe::egui;
use orange_program::mix::{Compressor, Effects, Levels, Meter};
use serde_json::{Value, json};

pub(crate) fn meter(ui: &mut egui::Ui, m: Meter) {
    for (label, tenths) in [
        ("麦克风", m.mic_compression_db10),
        ("角色", m.presenter_compression_db10),
    ] {
        if tenths != 0 {
            ui.weak(format!("{label} 压缩 −{:.1} dB", f32::from(tenths) / 10.))
                .on_hover_text("本列最近一个混音块的最大压缩量。降噪、推子和输出限幅另计。");
        }
    }
}

fn channel(ui: &mut egui::Ui, name: &str, slot: &mut Option<Compressor>) {
    ui.push_id(name, |ui| {
        let mut enabled = slot.is_some();
        if ui.checkbox(&mut enabled, format!("{name}压缩")).changed() {
            *slot = enabled.then(Compressor::default);
        }
        let Some(c) = slot else { return };
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(format!("{name} · 轻柔")).clicked() {
                *c = Compressor {
                    threshold_db: -14,
                    ratio: 2,
                    attack_ms: 18,
                    release_ms: 220,
                };
            }
            if ui.small_button(format!("{name} · 强压")).clicked() {
                *c = Compressor {
                    threshold_db: -24,
                    ratio: 5,
                    attack_ms: 4,
                    release_ms: 140,
                };
            }
            if ui.small_button(format!("{name} · 默认")).clicked() {
                *c = Default::default();
            }
        });
        ui.add(
            egui::Slider::new(&mut c.threshold_db, Compressor::THRESHOLD)
                .text("阈值")
                .suffix(" dBFS"),
        );
        ui.add(
            egui::Slider::new(&mut c.ratio, Compressor::RATIO)
                .text("压缩比")
                .suffix(" : 1"),
        );
        ui.add(
            egui::Slider::new(&mut c.attack_ms, Compressor::ATTACK)
                .text("启动")
                .suffix(" ms"),
        );
        ui.add(
            egui::Slider::new(&mut c.release_ms, Compressor::RELEASE)
                .text("释放")
                .suffix(" ms"),
        );
    });
}

fn settings(ui: &mut egui::Ui, fx: &mut Effects, role: bool) {
    ui.weak("减小响亮片段和轻声之间的音量差。先调压缩，再用对应推子调整音量。");
    channel(ui, "麦克风", &mut fx.mic_compressor);
    if role {
        channel(ui, "角色语音", &mut fx.presenter_compressor);
    }
    ui.weak("不会打开麦克风或改变发送。突发峰值仍可能过载，可配合节目输出限幅。");
}

pub(crate) fn controls(ui: &mut egui::Ui, fx: &mut Effects, role: bool) {
    ui.collapsing("人声动态压缩", |ui| settings(ui, fx, role));
}

pub(crate) fn compatible(mix: &Value, fx: Effects) -> bool {
    (mix["speech_compression"] == 1
        || (fx.mic_compressor.is_none() && fx.presenter_compressor.is_none()))
        && (mix["speech_eq"] == 1 || (fx.mic_eq.is_none() && fx.presenter_eq.is_none()))
}

#[derive(Default)]
pub(crate) struct Live {
    draft: Option<(String, u64, Effects)>,
}

impl Live {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, s: &Value, enabled: bool) -> Option<Value> {
        let mix = &s["mix"];
        if mix["speech_compression"] != 1 && mix["speech_eq"] != 1 {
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
            .is_none_or(|(session, v, _)| session != id || *v != version)
        {
            self.draft = Some((id.into(), version, current.effects));
        }
        let draft = &mut self.draft.as_mut()?.2;
        let mut command = None;
        let ready = enabled
            && mix["applied_version"] == version
            && mix["input_change"]["state"] != "pending";
        for (name, capability) in [("压缩", "speech_compression"), ("均衡", "speech_eq")] {
            if mix[capability] != 1 {
                continue;
            }
            ui.collapsing(format!("本场人声{name}"), |ui| {
                ui.weak("只修改当前场次。混音版本更新会清除其他未应用的调整。");
                let mut edit = current;
                let eq = capability == "speech_eq";
                if eq {
                    equalizer::settings(ui, draft, true);
                    edit.effects.mic_eq = draft.mic_eq;
                    edit.effects.presenter_eq = draft.presenter_eq;
                } else {
                    settings(ui, draft, true);
                    edit.effects.mic_compressor = draft.mic_compressor;
                    edit.effects.presenter_compressor = draft.presenter_compressor;
                }
                if edit != current {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                ready && edit.valid() && compatible(mix, edit.effects),
                                egui::Button::new(format!("应用本场{name}")),
                            )
                            .clicked()
                        {
                            command = Some(
                                json!({"command":"set_levels","expected":version,"levels":edit}),
                            );
                        }
                        if ui.button(format!("放弃{name}调整")).clicked() {
                            if eq {
                                draft.mic_eq = current.effects.mic_eq;
                                draft.presenter_eq = current.effects.presenter_eq;
                            } else {
                                draft.mic_compressor = current.effects.mic_compressor;
                                draft.presenter_compressor = current.effects.presenter_compressor;
                            }
                        }
                    });
                }
            });
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput};

    #[test]
    fn on_air_controls_preserve_the_remaining_mix_and_discard_stale_edits() {
        let mut base = Levels::default();
        base.microphone.percent = 73;
        base.programme.muted = true;
        base.routes.monitor.presenter = false;
        base.duck_background = true;
        base.effects.noise_floor_db = Some(-48);
        base.effects.ceiling_db = Some(-3);
        base.effects.presenter_ms = 220;
        let mut s = json!({"session_id":"show","mix":{"speech_compression":1,"version":3,
            "applied_version":3,"levels":base}});
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut panel = Live::default();
        let mut click = |s: &Value, label: &str| {
            let mut cmd = None;
            let mut draw = |events| {
                ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if let Some(req) = panel.show(ui, s, true) {
                                cmd = Some(req);
                            }
                        });
                    },
                )
            };
            draw(vec![]);
            let pos = draw(vec![])
                .shapes
                .into_iter()
                .find_map(|v| {
                    if let egui::Shape::Text(t) = v.shape
                        && t.galley.job.text == label
                    {
                        return Some(t.visual_bounding_rect().center());
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(vec![Event::PointerMoved(pos), press(true)]);
            draw(vec![press(false)]);
            cmd
        };
        for label in [
            "本场人声压缩",
            "麦克风压缩",
            "麦克风 · 轻柔",
            "角色语音压缩",
            "角色语音 · 强压",
        ] {
            assert!(click(&s, label).is_none());
        }
        s["mix"]["applied_version"] = 2.into();
        assert!(click(&s, "应用本场压缩").is_none());
        s["mix"]["applied_version"] = 3.into();
        s["mix"]["input_change"] = json!({"state":"pending"});
        assert!(click(&s, "应用本场压缩").is_none());
        s["mix"]["input_change"] = Value::Null;
        let command = click(&s, "应用本场压缩").unwrap();
        let mut expected = base;
        expected.effects.mic_compressor = Some(Compressor {
            threshold_db: -14,
            ratio: 2,
            attack_ms: 18,
            release_ms: 220,
        });
        expected.effects.presenter_compressor = Some(Compressor {
            threshold_db: -24,
            ratio: 5,
            attack_ms: 4,
            release_ms: 140,
        });
        assert_eq!(
            command,
            json!({"command":"set_levels","expected":3,"levels":expected})
        );
        assert!(!compatible(&Value::Null, expected.effects));
        assert!(compatible(&Value::Null, base.effects));
        s["mix"]["speech_eq"] = 1.into();
        for label in [
            "本场人声均衡",
            "麦克风均衡",
            "麦克风 · 清晰",
            "角色语音均衡",
            "角色语音 · 温暖",
        ] {
            assert!(click(&s, label).is_none());
        }
        s["mix"]["applied_version"] = 2.into();
        assert!(click(&s, "应用本场均衡").is_none());
        s["mix"]["applied_version"] = 3.into();
        s["mix"]["input_change"] = json!({"state":"pending"});
        assert!(click(&s, "应用本场均衡").is_none());
        s["mix"]["input_change"] = Value::Null;
        let mut tuned = base;
        tuned.effects.mic_eq = Some(equalizer::CLEAR);
        tuned.effects.presenter_eq = Some(equalizer::WARM);
        assert_eq!(
            click(&s, "应用本场均衡").unwrap(),
            json!({"command":"set_levels","expected":3,"levels":tuned})
        );
        assert_eq!(click(&s, "应用本场压缩").unwrap(), command);
        assert!(click(&s, "放弃均衡调整").is_none());
        assert_eq!(click(&s, "应用本场压缩").unwrap(), command);
        s["mix"]["speech_eq"] = Value::Null;
        assert!(!compatible(&s["mix"], tuned.effects));
        s["mix"]["version"] = 4.into();
        let render = |p: &mut Live, s: &Value| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(p.show(ui, s, true).is_none());
                });
            });
        };
        render(&mut panel, &s);
        assert_eq!(panel.draft.as_ref().unwrap().2, base.effects);
        s["mix"]["speech_compression"] = Value::Null;
        render(&mut panel, &s);
        assert!(panel.draft.is_none());
    }
}
