//! A separate request lets the operator keep using programme controls
//! while the service reads a large saved package.
use super::{Failure, client_for, endpoint};
use eframe::egui;
use orange_program::team::{
    Calendar, Role, Room, Show, Workspace,
    package_check::{Outcome, PATH, Report, Selection, TIMEOUT_SECS},
};
use reqwest::StatusCode;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, Failure>;

async fn request(base: &str, token: &str, selection: Selection) -> Result<Report> {
    let mut url = endpoint(base)?;
    url.set_path(PATH);
    let client = client_for(&url, Duration::from_secs(TIMEOUT_SECS + 10))?;
    let mut response = client
        .post(url)
        .bearer_auth(token)
        .json(&selection)
        .send()
        .await
        .map_err(|_| Failure::message("素材包校验未完成，请检查网络后重试"))?;
    let status = response.status();
    if !status.is_success() {
        let message = match status {
            StatusCode::CONFLICT if selection.booking.is_some() => {
                "排期或执行状态已变化，请刷新排期后重试"
            }
            StatusCode::CONFLICT => "房间版本已更改，请重新打开房间",
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "成员权限已变化，请重新连接团队",
            StatusCode::TOO_MANY_REQUESTS => "服务正在校验其他素材包，请稍后重试",
            StatusCode::NOT_FOUND => "房间不可用或服务尚未支持素材包校验",
            StatusCode::REQUEST_TIMEOUT => "素材包校验超时，请检查服务与存储",
            _ => "素材包校验未完成，请核对服务与房间版本",
        };
        return Err(Failure {
            status: Some(status),
            text: message.into(),
        });
    }
    let mut data = Vec::new();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|_| Failure::message("无法读取校验结果"))?
    {
        if bytes.len() > 4096 - data.len() {
            return Err(Failure::message("校验结果过大"));
        }
        data.extend_from_slice(&bytes);
    }
    serde_json::from_slice(&data).map_err(|_| Failure::message("无法识别校验结果，请核对服务版本"))
}

#[derive(Default)]
pub(super) struct Panel {
    scope: Option<(Selection, i64)>,
    running: Option<(Instant, oneshot::Receiver<Result<Report>>)>,
    result: Option<Report>,
    note: String,
}
impl Panel {
    fn bind(&mut self, workspace: &Workspace, room: &Room) -> bool {
        let scope = (
            Selection {
                team: workspace.id,
                room: room.id,
                revision: room.revision,
                booking: None,
            },
            workspace.member.id,
        );
        let enabled = workspace.member.active
            && workspace.member.role != Role::Viewer
            && workspace
                .rooms
                .iter()
                .any(|r| r.id == room.id && r.revision == room.revision)
            && (room.asset.is_some() || room.scene.is_some() || room.backup.is_some());
        if !enabled || self.scope != Some(scope) {
            *self = Self {
                scope: enabled.then_some(scope),
                ..Default::default()
            };
        }
        enabled
    }

    fn start(&mut self, ctx: egui::Context, base: &str, token: &str) {
        let Some((selection, _)) = self.scope else {
            return;
        };
        let (mut tx, rx) = oneshot::channel();
        self.running = Some((Instant::now(), rx));
        self.result = None;
        self.note.clear();
        let base = base.to_owned();
        let token = token.to_owned();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Failure::message("无法启动校验任务"))
                .and_then(|rt| {
                    rt.block_on(async {
                        tokio::select! {
                            _=tx.closed()=>Err(Failure::message("已取消校验")),
                            result=request(&base,&token,selection)=>result,
                        }
                    })
                });
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn poll(&mut self, room: &Room) -> bool {
        self.receive(|r| r.matches(r.selection.team, room))
    }
    fn receive(&mut self, matches: impl FnOnce(&Report) -> bool) -> bool {
        let Some((_, rx)) = &mut self.running else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(value) => value,
            Err(oneshot::error::TryRecvError::Empty) => return false,
            Err(oneshot::error::TryRecvError::Closed) => {
                Err(Failure::message("素材包校验连接已结束"))
            }
        };
        self.running = None;
        match result {
            Ok(report)
                if self.scope.is_some_and(|(s, _)| s == report.selection) && matches(&report) =>
            {
                self.result = Some(report)
            }
            Ok(_) => self.note = "素材包校验结果与当前版本不符，请重新检查".into(),
            Err(e)
                if matches!(
                    e.status,
                    Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
                ) =>
            {
                return true;
            }
            Err(e) => self.note = e.text,
        }
        false
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        room: &Room,
        base: &str,
        token: &str,
    ) -> bool {
        if !self.bind(workspace, room) {
            return false;
        }
        if self.poll(room) {
            return true;
        }
        ui.group(|ui| {
            if self.controls(ui, "校验已保存素材包") {
                self.start(ui.ctx().clone(), base, token);
            }
            self.packages(ui);
            ui.weak("仅核对本房间选定的团队包。线路默认角色、设备权限和实际播放能力需另行核实。");
        });
        false
    }

    fn controls(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        let Some((at, _)) = &self.running else {
            return ui
                .button(label)
                .on_hover_text("服务端核对 SHA-256，可能占用存储带宽。不会开播或修改排期。")
                .clicked();
        };
        let seconds = at.elapsed().as_secs();
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(format!("正在校验 · {seconds} 秒"));
            if ui.button("取消校验").clicked() {
                self.running = None;
                self.note = "已停止等待校验结果".into();
            }
        });
        false
    }

    fn packages(&self, ui: &mut egui::Ui) {
        if !self.note.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.note);
        }
        let Some(report) = &self.result else { return };
        ui.label(format!(
            "版本 {} · 存储快照 {}",
            report.selection.revision,
            super::calendar::local_time(report.checked_at)
        ));
        for (name, value) in [
            ("主场景", report.primary),
            ("备用场景", report.backup),
            ("团队角色", report.actor),
        ] {
            let Some(result) = value else { continue };
            let reason = match result {
                Outcome::Verified => {
                    ui.label(format!("{name} · 内容校验通过"));
                    continue;
                }
                Outcome::Incomplete => "数据缺失或分块长度错误",
                Outcome::Mismatch => "内容与发布版本不符",
                Outcome::InvalidMetadata => "版本信息无效",
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{name} · {reason}，请先核对团队素材库"),
            );
        }
    }
}

/// One in-flight booked scan per calendar. The current draft can change
/// without invalidating the independent frozen selection.
#[derive(Default)]
pub(super) struct Booked {
    operator: Option<(i64, i64)>,
    panel: Panel,
    received: Option<Instant>,
}
impl Booked {
    pub(super) fn reconcile(&mut self, workspace: &Workspace, calendar: Option<&Calendar>) -> bool {
        let member = &workspace.member;
        let operator =
            (member.active && member.role != Role::Viewer).then_some((workspace.id, member.id));
        if operator != self.operator {
            *self = Self {
                operator,
                ..Default::default()
            };
        }
        let Some((selection, _)) = self.panel.scope else {
            return false;
        };
        let Some(show) = calendar.and_then(|c| {
            c.shows
                .iter()
                .find(|s| Selection::queued(workspace.id, s) == Some(selection))
        }) else {
            self.panel = Panel::default();
            self.received = None;
            return false;
        };
        let before = self.panel.running.is_some();
        let denied = self.panel.receive(|r| r.matches_show(workspace.id, show));
        if before && self.panel.result.is_some() {
            self.received = Some(Instant::now());
        }
        denied
    }

    pub(super) fn row(&mut self, ui: &mut egui::Ui, s: &Show, base: &str, token: &str) {
        let Some((team, member)) = self.operator else {
            return;
        };
        let Some(key) = Selection::queued(team, s) else {
            return;
        };
        let selected = self.panel.scope == Some((key, member));
        let label = format!("复查待播场次 #{}", s.id);
        let start = if selected {
            self.panel.controls(ui, &label)
        } else {
            ui.add_enabled(self.panel.running.is_none(), egui::Button::new(label))
                .on_hover_text("按本场冻结版本校验素材并检查空闲执行端。不会更改房间、排期或费用。")
                .clicked()
        };
        if start {
            self.received = None;
            self.panel.scope = Some((key, member));
            self.panel.start(ui.ctx().clone(), base, token);
        }
        if !selected {
            return;
        }
        self.panel.packages(ui);
        let Some(report) = &self.panel.result else {
            return;
        };
        let Some(ready) = &report.readiness else {
            return;
        };
        if report.primary.is_none() && report.backup.is_none() && report.actor.is_none() {
            ui.weak("本场没有冻结的团队素材包，仅检查执行端。");
        }
        let warning = ui.visuals().warn_fg_color;
        ui.label(format!(
            "执行端快照 {} · 空闲匹配 {} 个进程 / {} 个节点",
            super::calendar::local_time(ready.checked_at),
            ready.ready_workers,
            ready.ready_nodes
        ));
        match ready.ready_nodes {
            0 => {
                ui.colored_label(warning, "当前无可用执行端，请核对线路与节点。");
            }
            1 => {
                ui.weak("仅一个节点匹配，暂无独立备用节点。");
            }
            _ => {}
        }
        if let Some(n) = ready.with_model {
            ui.label(format!("其中已报告优先模型的进程 {n} 个"));
        }
        if !ready.obstacles.is_empty() {
            let reasons = ready
                .obstacles
                .iter()
                .copied()
                .map(super::calendar::check::reason)
                .collect::<Vec<_>>();
            ui.weak(format!("未匹配原因 · {}", reasons.join("、")));
        }
        if let Some(when) = self.received {
            let age = when.elapsed();
            let limit = Duration::from_secs(15);
            if age >= limit {
                ui.colored_label(warning, "执行端读数已超过 15 秒，请重新检查。");
            } else {
                ui.ctx().request_repaint_after(limit - age);
            }
        }
        ui.weak("按冻结版本复查。匹配数量不保证素材可用、设备能打开或开播时仍有空位。");
    }
}

#[cfg(test)]
mod tests;
