#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::scene::slideshow::{Action, Edit, Link, MAX_SLIDES};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Row {
    layer: u32,
    page: u8,
    total: u8,
    paused: bool,
    finished: bool,
    hidden: bool,
    remaining_ms: u32,
    #[serde(default)]
    link: Link,
    total_remaining_ms: Option<u64>,
}

fn linked_label(link: Link) -> Option<&'static str> {
    match link {
        Link::Free => None,
        Link::Automatic { .. } => Some("联动自动切场"),
        Link::Playlist {
            final_hold: false, ..
        } => Some("联动下一场景"),
        Link::Playlist {
            final_hold: true, ..
        } => Some("联动自动下播"),
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<(String, Edit)>,
}

impl Panel {
    pub(crate) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let slides = &scene["slideshows"];
        let rows: Vec<Row> = slides["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| serde_json::from_value::<Row>(v.clone()).ok())
            .filter(|r| {
                r.layer > 0
                    && r.total as usize <= MAX_SLIDES
                    && (1..=r.total).contains(&r.page)
                    && r.link.valid()
            })
            .collect();
        let (Some(session), Some(version), Some(revision)) = (
            session,
            scene["version"].as_u64(),
            slides["revision"].as_u64(),
        ) else {
            self.review = None;
            return None;
        };
        let ready =
            enabled && gate.is_some() && scene["pending"] == false && slides["pending"] == false;
        if self.review.as_ref().is_some_and(|(id, edit)| {
            !ready
                || id != session
                || version != edit.version
                || Some(edit.gate) != gate
                || edit.revision != revision
                || !rows
                    .iter()
                    .any(|r| r.layer == edit.layer && r.link == edit.link && !r.finished)
        }) {
            self.review = None;
        }
        if rows.is_empty() {
            return None;
        }
        let mut request = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("播出图片轮播");
                if slides["pending"] == true {
                    ui.spinner();
                    ui.label("等待节目帧确认");
                } else if slides["last"]["applied"] == false {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "场景或备用状态已变化，翻页操作已取消。",
                    );
                }
            });
            for r in &rows {
                ui.push_id(("live-slides", version, r.layer), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("#{} · 第 {}/{} 张", r.layer, r.page, r.total));
                        if r.finished {
                            ui.weak(if r.hidden {
                                "播完已隐藏"
                            } else {
                                "停在末张"
                            });
                        } else if r.paused {
                            ui.strong("已暂停");
                        } else {
                            ui.monospace(format!("{:.1} 秒", r.remaining_ms as f32 / 1000.));
                        }
                        if let Some(ms) = r.total_remaining_ms {
                            ui.label(format!("整组剩 {:.2} 秒", ms as f64 / 1000.));
                        }
                        if let Some(label) = linked_label(r.link) {
                            ui.colored_label(ui.visuals().warn_fg_color, label);
                        }
                        ui.add_enabled_ui(
                            ready && self.review.is_none() && (r.link.free() || !r.finished),
                            |ui| {
                                let mut choose = |a| {
                                    request = Some(Edit {
                                        link: r.link,
                                        version,
                                        gate: gate.unwrap_or_default(),
                                        revision,
                                        layer: r.layer,
                                        action: a,
                                    })
                                };
                                if !r.finished
                                    && ui
                                        .small_button(if r.paused {
                                            "继续轮播图片"
                                        } else {
                                            "暂停轮播图片"
                                        })
                                        .clicked()
                                {
                                    choose(if r.paused {
                                        Action::Resume
                                    } else {
                                        Action::Pause
                                    });
                                }
                                if ui.small_button("上一张").clicked() {
                                    choose(Action::Jump {
                                        page: if r.page == 1 { r.total } else { r.page - 1 },
                                    });
                                }
                                if ui.small_button("下一张").clicked() {
                                    choose(Action::Jump {
                                        page: r.page % r.total + 1,
                                    });
                                }
                                ui.menu_button("跳转图片", |ui| {
                                    for page in 1..=r.total {
                                        if ui
                                            .selectable_label(
                                                page == r.page,
                                                format!("第 {page} 张"),
                                            )
                                            .clicked()
                                        {
                                            choose(Action::Jump { page });
                                            ui.close();
                                        }
                                    }
                                });
                                if ui.small_button("重播图片").clicked() {
                                    choose(Action::Restart);
                                }
                            },
                        );
                    });
                });
            }

            if let Some(edit) = request
                && !edit.link.free()
            {
                self.review = Some((session.to_owned(), edit));
                request = None;
            }
            if let Some((_, edit)) = self.review.as_ref() {
                let name = match edit.action {
                    Action::Pause => "暂停播放".into(),
                    Action::Resume => "继续播放".into(),
                    Action::Restart => "从头自动播放".into(),
                    Action::Jump { page } => format!("跳到第 {page} 张"),
                };
                ui.strong(format!("图片轮播 #{} · {name}", edit.layer));
                let outcome = match edit.link {
                    Link::Playlist {
                        final_hold: true, ..
                    } => "图片播完后将停止所有推流和录像。此操作会改变自动下播时间。",
                    _ => "图片播完后将切入下一场景。此操作会改变切场时间。",
                };
                ui.colored_label(ui.visuals().warn_fg_color, outcome);
                let mut close = false;
                ui.horizontal_wrapped(|ui| {
                    if ui.button("确认联动操作").clicked() {
                        request = Some(*edit);
                        close = true;
                    }
                    close |= ui.button("取消图片操作").clicked();
                });
                if close {
                    self.review = None;
                }
            } else {
                ui.weak("暂停时可手动翻页。重播从第一张开始自动播放，仅影响本次出场。");
            }
        });
        request
    }
}
