//! An operator types and approves a new line locally. Worker snapshots
//! only identify editable layers and never echo the outgoing copy.
#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::scene::live_text::{Action, Edit, Target, valid_text};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Row {
    layer: u32,
    scroll: bool,
    once: bool,
    landscape: bool,
    portrait: bool,
    custom: bool,
    hidden: bool,
    finished: [bool; 2],
}

impl Row {
    fn label(&self) -> String {
        let mode = if self.once {
            "单次滚动"
        } else if self.scroll {
            "循环滚动"
        } else {
            "文字"
        };
        let canvas = if !self.landscape {
            "竖屏"
        } else if !self.portrait {
            "横屏"
        } else {
            "横竖屏"
        };
        format!("#{} {mode} · {canvas}", self.layer)
    }
    fn allows(&self, action: Action) -> bool {
        match action {
            Action::Replace => true,
            Action::Show => self.hidden || self.scroll,
            Action::Hide => !self.hidden,
            Action::Restore => self.custom,
        }
    }
}

struct Review {
    session: String,
    edit: Edit,
    confirming: bool,
    focus: bool,
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<Review>,
    editor_id: u64,
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let texts = &scene["texts"];
        let rows: Vec<Row> = texts["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| serde_json::from_value::<Row>(v.clone()).ok())
            .filter(|r| r.layer > 0 && (r.landscape || r.portrait))
            .collect();
        let target = |layer| -> Option<Target> {
            (session.is_some() && scene["pending"] == false && texts["pending"] == false)
                .then_some(())?;
            Some(Target {
                version: scene["version"].as_u64()?,
                gate: gate?,
                revision: texts["revision"].as_u64()?,
                layer,
            })
        };
        if self.review.as_ref().is_some_and(|r| {
            session != Some(r.session.as_str())
                || !rows.iter().any(|row| {
                    row.allows(r.edit.action) && target(row.layer) == Some(r.edit.target)
                })
        }) {
            self.review = None;
        }
        if rows.is_empty() || session.is_none() {
            return None;
        }
        let mut send = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("播出文字");
                if texts["pending"] == true {
                    ui.spinner();
                    ui.label("等待节目帧确认");
                } else if texts["last"]["applied"] == false {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "场景或备用状态已变化，文字操作已取消。",
                    );
                } else if let Some(event) = serde_json::from_value::<
                    orange_program::scene::live_text::Event,
                >(texts["last"].clone())
                .ok()
                .filter(|e| e.valid())
                {
                    ui.weak(event.description());
                }
            });
            for row in &rows {
                ui.push_id(("scene-text", row.layer), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(row.label());
                        if row.custom {
                            ui.strong("已替换");
                        }
                        if row.hidden {
                            ui.weak("手动隐藏");
                        } else if row.finished.contains(&true) {
                            ui.weak(match row.finished {
                                [true, false] if row.portrait => "横屏已播完",
                                [false, true] if row.landscape => "竖屏已播完",
                                _ => "已播完",
                            });
                        }
                        let dest = target(row.layer);
                        ui.add_enabled_ui(
                            enabled && self.review.is_none() && dest.is_some(),
                            |ui| {
                                let mut choose = |name: &str, action: Action| {
                                    if row.allows(action)
                                        && ui.small_button(name).clicked()
                                        && let Some(target) = dest
                                    {
                                        let edit = Edit {
                                            target,
                                            action,
                                            text: (action == Action::Replace).then(String::new),
                                        };
                                        if action == Action::Hide {
                                            send = Some(edit);
                                        } else {
                                            // A cancelled draft must not become undo history for the next one.
                                            self.editor_id = self.editor_id.wrapping_add(1);
                                            self.review = Some(Review {
                                                session: session.unwrap().to_owned(),
                                                edit,
                                                confirming: action != Action::Replace,
                                                focus: true,
                                            });
                                        }
                                    }
                                };
                                choose("替换文字…", Action::Replace);
                                choose("隐藏文字", Action::Hide);
                                choose(
                                    if row.hidden {
                                        "重新显示…"
                                    } else {
                                        "重播文字…"
                                    },
                                    Action::Show,
                                );
                                choose("恢复原文…", Action::Restore);
                            },
                        );
                    });
                });
            }
            if let Some(r) = &mut self.review {
                let mut close = false;
                ui.separator();
                ui.label(format!(
                    "图层 #{} · 只修改本次出场，滚动文字将从头播放。",
                    r.edit.target.layer
                ));
                if let Some(copy) = &mut r.edit.text {
                    if r.confirming {
                        ui.label("即将公开显示以下文字");
                        ui.label(egui::RichText::new(copy.as_str()).strong());
                    } else {
                        let field = ui.add(
                            egui::TextEdit::multiline(copy)
                                .id_salt((
                                    "new-live-text",
                                    &r.session,
                                    self.editor_id,
                                    r.edit.target.gate,
                                    r.edit.target.layer,
                                    r.edit.target.version,
                                    r.edit.target.revision,
                                ))
                                .desired_rows(2)
                                .hint_text("输入完整新文字，最多 120 字、4 行"),
                        );
                        if std::mem::take(&mut r.focus) {
                            field.request_focus();
                        }
                        if !copy.is_empty() && !valid_text(copy) {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "请填写 1–120 个可显示字符，最多 4 行。",
                            );
                        }
                        ui.weak(format!(
                            "{} / 120 字 · {} / 4 行",
                            copy.chars().count(),
                            copy.split('\n').count()
                        ));
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if r.confirming {
                        let label = match r.edit.action {
                            Action::Replace => "确认替换上屏",
                            Action::Show => "确认显示或重播",
                            Action::Restore => "确认显示本次切入时的原文",
                            Action::Hide => unreachable!(),
                        };
                        if ui
                            .add_enabled(enabled && r.edit.valid(), egui::Button::new(label))
                            .clicked()
                        {
                            send = Some(r.edit.clone());
                            close = true;
                        }
                        if r.edit.action == Action::Replace && ui.small_button("返回修改").clicked()
                        {
                            r.confirming = false;
                            r.focus = true;
                        }
                    } else if ui
                        .add_enabled(
                            enabled && r.edit.text.as_deref().is_some_and(valid_text),
                            egui::Button::new("核对新文字"),
                        )
                        .clicked()
                    {
                        r.confirming = true;
                    }
                    close |= ui.small_button("取消文字操作").clicked();
                });
                if close {
                    self.review = None;
                }
            }
        });
        send
    }
}
