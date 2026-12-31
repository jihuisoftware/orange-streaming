//! Shared by the independent desk and classic Windows rooms.
mod hold;
mod regions;
use eframe::egui;
use orange_program::scene::capture::curtain::{Edit, Group, Status};
use serde_json::Value;
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;

/// Clocked listening and ordinary programme previews share the same fence.
pub(crate) fn accepts_picture(scene: &Value, at: u64) -> bool {
    let cover = &scene["capture_cover"];
    cover["pending"] != true && cover["sample_48k"].as_u64().is_none_or(|start| at >= start)
}

struct Review {
    group: Group,
    session: String,
    version: u64,
    gate: u64,
    revision: u64,
    started: Instant,
}

#[derive(Default)]
pub(crate) struct Panel {
    setup: regions::opening::Setup,
    regions: regions::Panel,
    thaw: Option<hold::Review>,
    review: Option<Review>,
}
impl Panel {
    pub(super) fn setup_masks(
        &mut self,
        ui: &mut egui::Ui,
        masks: &mut orange_program::scene::capture::curtain::regions::Masks,
        preview: Option<(orange_program::canvas::Canvas, egui::TextureId)>,
    ) {
        self.setup.show(ui, masks, preview);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
        preview: Option<(orange_program::canvas::Canvas, egui::TextureId)>,
    ) -> Option<Edit> {
        let (Some(session), Some(version), Ok(status)) = (
            session,
            scene["version"].as_u64(),
            serde_json::from_value::<Status>(scene["capture_cover"].clone()),
        ) else {
            self.regions = Default::default();
            self.review = None;
            self.thaw = None;
            return None;
        };
        let can_release = |group| {
            enabled
                && gate.is_some()
                && scene["pending"] == false
                && !status.pending
                && status.mask.blocked(group)
                && !status.unavailable.blocked(group)
        };
        if self.review.as_ref().is_some_and(|r| {
            !can_release(r.group)
                || r.session != session
                || r.version != version
                || Some(r.gate) != gate
                || r.revision != status.revision
                || r.started.elapsed() >= Duration::from_secs(10)
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
        }) {
            self.review = None;
        }
        let mut command = None;
        let groups = [Group::Screens, Group::Cameras];
        if status.pending {
            ui.spinner();
            ui.label("遮挡或定格切换中，请核对节目监看。");
        } else {
            for group in groups {
                if status.mask.blocked(group) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{}已遮挡 · 切场后保持 · 声音不变", group.label()),
                    );
                }
            }
        }
        if status.declined {
            ui.weak("节目状态已变化，本次操作未生效，请重新核对。");
        }
        let section = egui::CollapsingHeader::new("采集画面遮挡")
            .id_salt(("capture-cover", session))
            .show(ui, |ui| {
                ui.weak("作用于横竖屏和录像，切场后保持。设备仍在采集。");
                ui.weak("本机草稿、麦克风和系统声不变。全场静音请用紧急备用。");
                for group in groups {
                    let title = group.label();
                    let count = scene["capture_sources"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|source| {
                            serde_json::from_value(source["kind"].clone())
                                .is_ok_and(|kind| Group::of(kind) == group)
                        })
                        .count();
                    ui.weak(format!("{title} · 当前 {count} 个采集图层"));
                    if !status.mask.blocked(group) || status.pending {
                        if ui
                            .add_enabled(enabled, egui::Button::new(format!("遮挡{title}")))
                            .clicked()
                        {
                            command = Some(Edit::Block { group });
                            self.review = None;
                        }
                    } else if let Some(r) = &self.review
                        && r.group == group
                    {
                        ui.strong(format!("恢复将开放当前和后续场景的{title}画面。"));
                        ui.label("请核对来源。延迟将从当前画面重新建立。");
                        if ui.button(format!("确认恢复{title}")).clicked() {
                            command = Some(Edit::Release {
                                group,
                                version: r.version,
                                gate: r.gate,
                                revision: r.revision,
                                seen_ms: status.now_ms,
                            });
                        }
                        if ui.button("保持遮挡").clicked() || command.is_some() {
                            self.review = None;
                        }
                    } else if ui
                        .add_enabled(
                            can_release(group),
                            egui::Button::new(format!("恢复{title}…")),
                        )
                        .on_disabled_hover_text("请等待采集正常、结束转场并退出备用。")
                        .clicked()
                        && let Some(gate) = gate
                    {
                        self.review = Some(Review {
                            group,
                            session: session.into(),
                            version,
                            gate,
                            revision: status.revision,
                            started: Instant::now(),
                        });
                    }
                }
            });
        if section.body_returned.is_none() {
            self.review = None;
        }
        if command.is_some() || self.review.is_some() {
            self.thaw = None;
        } else {
            command = self.show_holds(
                ui,
                scene,
                status,
                hold::Context {
                    session,
                    version,
                    gate,
                    enabled,
                },
            );
        }
        let change = self.regions.show(
            ui,
            scene,
            status,
            regions::Context {
                session,
                version,
                gate,
                preview,
                enabled: enabled
                    && command.is_none()
                    && self.review.is_none()
                    && self.thaw.is_none(),
            },
        );
        command.or(change)
    }
}
