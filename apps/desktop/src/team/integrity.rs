//! A separate request lets the operator keep using programme controls
//! while the service reads a large saved package.
use super::{Failure, client_for, endpoint};
use eframe::egui;
use orange_program::team::{
    Role, Room, Workspace,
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
                if self
                    .scope
                    .is_some_and(|(s, _)| report.matches(s.team, room)) =>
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
            ui.horizontal_wrapped(|ui| {
                if let Some((at,_))=&self.running {
                    ui.spinner();
                    ui.label(format!("正在校验已保存版本 {} · {} 秒",room.revision,at.elapsed().as_secs()));
                    if ui.button("取消校验").clicked() {
                        self.running=None;
                        self.note="已停止等待校验结果".into();
                    }
                }else if ui.button("校验已保存素材包").on_hover_text("服务端逐包读取并核对 SHA-256。大文件会占用存储带宽。不会开播、修改排期或下载到本机。").clicked(){
                    self.start(ui.ctx().clone(),base,token);
                }
            });
            if !self.note.is_empty(){ui.colored_label(ui.visuals().warn_fg_color,&self.note);}
            if let Some(report)=self.result {
                ui.label(format!("版本 {} · 存储快照 {}",room.revision,super::calendar::local_time(report.checked_at)));
                for (name,value) in [("主场景",report.primary),("备用场景",report.backup),("团队角色",report.actor)] {
                    let Some(result)=value else {continue};
                    let reason=match result {
                        Outcome::Verified=>{ui.label(format!("{name} · 内容校验通过"));continue;},
                        Outcome::Incomplete=>"数据缺失或分块长度错误",
                        Outcome::Mismatch=>"内容与发布版本不符",
                        Outcome::InvalidMetadata=>"版本信息无效",
                    };
                    ui.colored_label(ui.visuals().warn_fg_color,format!("{name} · {reason}，请先核对团队素材库"));
                }
            }
            ui.weak("仅核对本房间选定的团队包。线路默认角色、设备权限和实际播放能力需另行核实。");
        });
        false
    }
}

#[cfg(test)]
mod tests;
