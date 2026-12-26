//! A node move is a separate, generation-bound confirmation. Refreshing
//! options cannot itself send a transfer or stop a programme.
use super::local_time;
use eframe::egui;
use orange_program::team::{
    Action, Role, Show,
    transfer::{Options, Receipt, Request},
};

#[derive(Default)]
pub(super) struct Panel {
    options: Option<Options>,
    selected: Option<Request>,
}

fn available(show: &Show, generation: i32) -> bool {
    show.attempts == generation
        && show.state == "sending"
        && !show.transfer.as_ref().is_some_and(|r| r.phase.pending())
}

pub(super) fn receipt(ui: &mut egui::Ui, r: &Receipt) {
    ui.label(format!(
        "第 {} 代迁移 · {} → {} · {}",
        r.generation,
        r.source,
        r.target,
        r.phase.label()
    ));
    if let Some(actual) = &r.actual
        && actual != &r.target
    {
        ui.weak(format!("实际接管节点 {actual}"));
    }
    if let Some(ms) = r.release_to_send_ms {
        ui.weak(format!(
            "释放至报告发送 {:.2} 秒 · 请另行核对观看端",
            ms as f64 / 1000.
        ));
    }
}

impl Panel {
    pub fn reconcile(&mut self, shows: &[Show]) {
        if let Some(p) = &self.options
            && !shows
                .iter()
                .any(|s| s.id == p.show && available(s, p.generation))
        {
            *self = Self::default();
        }
    }
    pub fn receive(&mut self, data: Options, shows: &[Show]) {
        self.selected = None;
        self.options = Some(data);
        self.reconcile(shows);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        show: &Show,
        role: Role,
        status: &mut String,
    ) -> Option<Action> {
        if let Some(r) = &show.transfer {
            receipt(ui, r);
            if role == Role::Admin
                && r.generation == show.attempts
                && r.phase.cancellable()
                && ui.button("取消本次节点迁移").clicked()
            {
                return Some(Action::CancelTransfer {
                    id: show.id,
                    generation: r.generation,
                    transfer: r.id,
                });
            }
        }
        if role != Role::Admin || !available(show, show.attempts) {
            return None;
        }
        if ui.button("检查可迁移节点").clicked() {
            *self = Self::default();
            return Some(Action::TransferOptions {
                id: show.id,
                generation: show.attempts,
            });
        }
        let options = self
            .options
            .as_ref()
            .filter(|o| o.show == show.id && o.generation == show.attempts)?;
        ui.strong(format!(
            "当前节点 {} · 第 {} 代",
            options.source, options.generation
        ));
        if options.targets.is_empty() {
            ui.weak(
                "没有符合本场已冻结版本的其他空闲节点。请核对线路、版本、采集授权、音色和容量。",
            );
        }
        if let Some(request) = &self.selected {
            let node = options.targets.iter().find(|n| n.node == request.target)?;
            ui.strong(format!("迁移到 {} · 场次 #{}", node.name, show.id));
            ui.colored_label(ui.visuals().warn_fg_color,"迁移将断开并重新连接所有推流目标。已有对话和播报进度不会转移。目标不可用时将按故障恢复规则处理。");
            if show.scene_digest.is_some() {
                ui.label("接管后先播静音备用或暂停画面。请在中控核对后恢复主场景。");
            } else {
                ui.label("整屏角色接管后不自动重播。可在新节点中控选择节目段落。");
            }
            ui.weak(format!("原定结束时间不变 · {}", local_time(show.ends)));
            if ui.button("确认迁移并重连输出").clicked() {
                return Some(Action::TransferShow {
                    request: request.clone(),
                });
            }
            if ui.button("返回选择节点").clicked() {
                self.selected = None;
            }
        } else {
            for target in &options.targets {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("迁移到 {}…", target.name)).clicked() {
                        if let Ok(request_id) = crate::production::nonce() {
                            self.selected = Some(Request {
                                show: show.id,
                                generation: show.attempts,
                                target: target.node,
                                request_id,
                            });
                        } else {
                            *status = "无法生成迁移请求编号，请重试".into();
                        }
                    }
                    ui.label(format!("{} 个候选进程", target.eligible));
                    if show.preferred_model.is_some() {
                        ui.weak(format!(
                            "其中 {} 个报告了优先模型，接管不等待模型",
                            target.with_model
                        ));
                    }
                });
            }
        }
        if ui.button("收起迁移选项").clicked() {
            *self = Self::default();
        }
        None
    }
}
