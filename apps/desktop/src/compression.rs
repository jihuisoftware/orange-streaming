//! Speech dynamics share the same editor on the rehearsal and live desks.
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
    mix["speech_compression"] == 1
        || (fx.mic_compressor.is_none() && fx.presenter_compressor.is_none())
}

#[derive(Default)]
pub(crate) struct Live {
    draft: Option<(String, u64, Effects)>,
}

impl Live {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, s: &Value, enabled: bool) -> Option<Value> {
        let mix = &s["mix"];
        if mix["speech_compression"] != 1 {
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
        ui.collapsing("本场人声压缩", |ui| {
            ui.weak("只修改当前场次。应用调音台参数时会采用预演设置。");
            settings(ui, draft, true);
            if *draft != current.effects {
                ui.horizontal_wrapped(|ui| {
                    let ready = enabled
                        && mix["applied_version"] == version
                        && mix["input_change"]["state"] != "pending"
                        && draft.valid();
                    if ui
                        .add_enabled(ready, egui::Button::new("应用本场压缩"))
                        .clicked()
                    {
                        let mut edit = current;
                        edit.effects.mic_compressor = draft.mic_compressor;
                        edit.effects.presenter_compressor = draft.presenter_compressor;
                        command =
                            Some(json!({"command":"set_levels","expected":version,"levels":edit}));
                    }
                    if ui.button("放弃压缩调整").clicked() {
                        *draft = current.effects;
                    }
                });
            }
        });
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
