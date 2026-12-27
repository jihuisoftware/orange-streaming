use eframe::egui;
use orange_program::scene::slideshow::{Action, Edit, MAX_SLIDES};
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
}
pub(crate) fn controls(
    ui: &mut egui::Ui,
    scene: &Value,
    gate: Option<u64>,
    enabled: bool,
) -> Option<Edit> {
    let slides = &scene["slideshows"];
    let items = slides["items"].as_array()?;
    if items.is_empty() {
        return None;
    }
    let version = scene["version"].as_u64()?;
    let revision = slides["revision"].as_u64()?;
    let ready =
        enabled && gate.is_some() && scene["pending"] == false && slides["pending"] == false;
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
        for item in items {
            let Ok(r) = serde_json::from_value::<Row>(item.clone()) else {
                continue;
            };
            if r.layer == 0 || r.total as usize > MAX_SLIDES || !(1..=r.total).contains(&r.page) {
                continue;
            }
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
                    ui.add_enabled_ui(ready, |ui| {
                        let mut choose = |a| {
                            request = Some(Edit {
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
                                    .selectable_label(page == r.page, format!("第 {page} 张"))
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
                    });
                });
            });
        }
        ui.weak("暂停时可手动翻页。重播从第一张开始自动播放，仅影响本次出场。");
    });
    request
}
