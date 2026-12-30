//! An explicit copy rather than a live link to an editable deck.
use eframe::egui;
use orange_program::{scene::Scene, standby::silent_copy};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Picker {
    pub selected: Option<Scene>,
    choices: Option<Vec<Scene>>,
    error: Option<&'static str>,
}
impl Picker {
    pub fn show(&mut self, ui: &mut egui::Ui, load: impl FnOnce() -> Option<Vec<Scene>>) {
        self.choices_ui(ui, "静音备用", load);
    }
    fn choices_ui(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        load: impl FnOnce() -> Option<Vec<Scene>>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label(title);
            if let Some(scene) = &self.selected {
                ui.strong(&scene.name);
                if ui.button("改用内置暂停画面").clicked() {
                    *self = Self::default();
                }
            } else {
                ui.weak("内置暂停画面");
            }
            if ui.button("从已保存场景选择…").clicked() {
                self.choices = load();
                self.error = self
                    .choices
                    .is_none()
                    .then_some("读取场景失败，请检查保存状态。");
            }
        });
        if self.selected.is_some() {
            ui.weak("使用选择时的副本。视频静音循环，纯音频移除。修改原场景后请重新选择。");
        }
        if let Some(error) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(choices) = &self.choices {
            let mut done = false;
            ui.group(|ui| {
                ui.label(
                    "紧急遮挡和受保护来源中断时使用。含采集或角色的场景不可用，包括隐藏图层。",
                );
                for scene in choices {
                    ui.push_id(scene.id, |ui| {
                        let copy = silent_copy(scene);
                        let button = ui.add_enabled(
                            copy.is_ok(),
                            egui::Button::new(format!("选作备用 · {}", scene.name)),
                        );
                        match copy {
                            Ok(scene) if button.clicked() => {
                                self.selected = Some(scene);
                                done = true;
                            }
                            Err(reason) => {
                                button.on_disabled_hover_text(reason);
                            }
                            _ => {}
                        }
                    });
                }
                if ui.button("取消选择备用").clicked() {
                    done = true;
                }
            });
            if done {
                self.choices = None;
            }
        }
    }
}

/// Edits are tied to the currently displayed cover, never to the next show.
#[derive(Default)]
pub(crate) struct Live {
    key: Option<(String, u64)>,
    picker: Picker,
}
impl Live {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        revision: u64,
        load: impl FnOnce() -> Option<Vec<Scene>>,
    ) -> Option<Value> {
        if self
            .key
            .as_ref()
            .is_none_or(|(id, rev)| id != session || *rev != revision)
        {
            self.key = Some((session.into(), revision));
            self.picker = Picker::default();
        }
        let mut request = None;
        ui.collapsing("更换正在播出的备用画面",|ui|{
            ui.weak("选择新画面后点击确认。加载期间继续遮挡主节目并静音。");
            self.picker.choices_ui(ui,"待切换画面",load);
            if self.picker.choices.is_some() || self.picker.error.is_some(){return;}
            let label=if self.picker.selected.is_some(){"确认切换到所选备用场景"}else{"确认切换到内置暂停画面"};
            if ui.button(label).clicked(){
                let backup=match &self.picker.selected{
                    Some(scene)=>serde_json::json!({"mode":"scene","scene":scene}),
                    None=>serde_json::json!({"mode":"builtin"}),
                };
                request=Some(serde_json::json!({"command":"replace_backup","expected":revision,"backup":backup}));
            }
        });
        request
    }
}

pub(super) fn can_resume(s: &Value) -> Option<(u64, u64)> {
    let gate = &s["standby"];
    if gate["active"] != true
        || gate["pending"] != false
        || gate["fallback"] == true
        || !gate["blocked_by"].is_null()
        || s["scene"]["pending"] == true
    {
        return None;
    }
    Some((gate["revision"].as_u64()?, s["scene"]["version"].as_u64()?))
}

pub(super) fn status(ui: &mut egui::Ui, s: &Value) {
    let gate = &s["standby"];
    if gate["active"] != true {
        return;
    }
    if gate["loading_backup"] == true {
        ui.label("正在检查新的备用画面…");
    }
    if let Some(name) = gate["local_backup"].as_str() {
        if gate["backup_missing"] == true {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "备用媒体未就绪，已改用内置暂停画面。",
            );
        } else {
            ui.label(format!("静音备用 · {name}"));
        }
    }
    if let Ok(loss) =
        serde_json::from_value::<orange_program::scene::capture::Loss>(gate["blocked_by"].clone())
    {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            crate::relay::scenes::size_warning(&s["scene"], loss).unwrap_or_else(|| {
                format!("{} · 等待来源恢复，或切入可用场景。", loss.description())
            }),
        );
    } else if s["scene"]["pending"] == true {
        ui.weak("请等待切场完成后再恢复。");
    } else if !gate["trigger"].is_null() {
        ui.weak("已解除来源阻挡，请核对当前场景和音轨后手动恢复。");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn return_is_bound_to_both_revisions_and_requires_a_healthy_source() {
        let mut status = json!({"scene":{"version":8,"pending":false},"standby":{"active":true,"pending":false,"revision":5,"fallback":false}});
        assert_eq!(can_resume(&status), Some((5, 8)));
        status["standby"]["blocked_by"] = json!({"scene":1,"source":"window","layer":4});
        assert!(can_resume(&status).is_none());
        status["standby"]["blocked_by"] = Value::Null;
        status["scene"]["pending"] = json!(true);
        assert!(can_resume(&status).is_none());
        status["scene"] = json!({"version":9,"pending":false});
        assert_eq!(can_resume(&status), Some((5, 9)));
        status["standby"]["pending"] = json!(true);
        assert!(can_resume(&status).is_none());
    }
    #[test]
    fn live_picker_confirms_only_the_current_revision() {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut panel = Live::default();
        let mut draw = |rev, events| {
            let mut result = None;
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = panel.show(ui, "session", rev, || {
                            Some(vec![Scene::new(7, "临时卡".into())])
                        });
                    });
                },
            );
            (out, result)
        };
        let mut click = |rev, label: &str| {
            let _ = draw(rev, vec![]);
            let (out, cmd) = draw(rev, vec![]);
            assert!(cmd.is_none());
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("control not found {label}"));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = draw(rev, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(rev, vec![button(false)]).1
        };
        assert!(click(1, "更换正在播出的备用画面").is_none());
        assert!(click(1, "从已保存场景选择…").is_none());
        assert!(click(1, "选作备用 · 临时卡").is_none());
        let change = click(1, "确认切换到所选备用场景").unwrap();
        assert_eq!(change["expected"], 1);
        assert_eq!(change["backup"]["scene"]["id"], 7);
        let reset = click(2, "确认切换到内置暂停画面").unwrap();
        assert_eq!(
            reset,
            json!({"command":"replace_backup","expected":2,"backup":{"mode":"builtin"}})
        );
    }
    #[test]
    fn choosing_a_scene_freezes_its_picture_and_leaves_the_original_untouched() {
        let mut source = Scene::new(1, "暂停卡".into());
        source.add(orange_program::scene::Input::Pattern).unwrap();
        source.tone = true;
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let click = |picker: &mut Picker, label: &str, source: &Scene| {
            let mut draw = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| picker.show(ui, || Some(vec![source.clone()])));
                    },
                )
            };
            draw(vec![]);
            let out = draw(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(vec![button(false)]);
        };
        click(&mut picker, "从已保存场景选择…", &source);
        click(&mut picker, "选作备用 · 暂停卡", &source);
        assert!(source.tone);
        source.name = "已修改".into();
        assert_eq!(picker.selected.as_ref().unwrap().name, "暂停卡");
        assert!(!picker.selected.as_ref().unwrap().tone);
        click(&mut picker, "改用内置暂停画面", &source);
        assert!(picker.selected.is_none());
    }
}
