//! The incident inbox polls independently of live controls and the preview
//! feed. Acknowledgement is a staff action, never a media command.
mod review;
#[cfg(test)]
mod tests;
use super::{Failure, call_with, client_for, endpoint};
use eframe::egui;
use orange_program::team::{
    Action, Reply, Role, Workspace,
    alerts::{Entry, Filter, Kind, PAGE, Page, Resolution},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

type Scope = (i64, i64, Role);
#[derive(Clone, Copy)]
enum Job {
    Read(Filter, Option<i64>),
    Acknowledge(i64),
}
struct Worker {
    tx: mpsc::SyncSender<Job>,
    rx: mpsc::Receiver<Result<Option<Page>, Failure>>,
}
impl Worker {
    fn open(ctx: egui::Context, base: &str, key: &str, scope: Scope) -> Result<Self, Failure> {
        let url = endpoint(base)?;
        let client = client_for(&url, Duration::from_secs(4))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::message("无法启动告警任务"))?;
        let token = key.to_owned();
        let (tx, requests) = mpsc::sync_channel::<Job>(1);
        let (replies, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            for job in requests {
                let op = match job {
                    Job::Read(filter, before) => Action::Alerts { filter, before },
                    Job::Acknowledge(id) => Action::AcknowledgeAlert { id },
                };
                let result = rt
                    .block_on(call_with(&client, &url, &token, op))
                    .and_then(|reply| match (job, reply) {
                        (Job::Read(..), Reply::Alerts(page))
                            if (page.team, page.member, page.role) != scope =>
                        {
                            Err(Failure {
                                status: Some(reqwest::StatusCode::UNAUTHORIZED),
                                text: "成员身份或权限已改变".into(),
                            })
                        }
                        (Job::Read(filter, before), Reply::Alerts(page))
                            if valid(&page, filter, before) =>
                        {
                            Ok(Some(page))
                        }
                        (Job::Acknowledge(expected), Reply::AlertAcknowledged { id })
                            if id == expected =>
                        {
                            Ok(None)
                        }
                        _ => Err(Failure::message("请核对团队服务版本和告警响应")),
                    });
                if replies.send(result).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Ok(Self { tx, rx })
    }
}
fn valid(page: &Page, filter: Filter, before: Option<i64>) -> bool {
    if page.filter != filter
        || page.before != before
        || page.entries.len() > PAGE
        || page.active < 0
        || page.unread < 0
        || page.more && page.entries.len() != PAGE
    {
        return false;
    }
    let mut prior = before.unwrap_or(i64::MAX);
    for e in &page.entries {
        if e.id <= 0
            || e.id >= prior
            || e.room <= 0
            || e.show <= 0
            || e.generation < 0
            || e.acknowledged_by.is_some() != e.acknowledged_utc.is_some()
            || e.closed_utc.is_some() != e.resolution.is_some()
            || (filter == Filter::Active && e.resolution.is_some())
            || (filter == Filter::Unread && e.acknowledged_by.is_some())
            || e.acknowledged_by.is_some_and(|id| id <= 0)
            || e.kind.has_destination() == e.destination.is_empty()
            || e.destination.len() > 64
            || !e
                .destination
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return false;
        }
        prior = e.id;
    }
    true
}
#[derive(Default)]
pub(super) struct Panel {
    review: review::Panel,
    scope: Option<Scope>,
    worker: Option<Worker>,
    pending: Option<Job>,
    next: Option<Instant>,
    updated: Option<Instant>,
    page: Option<Page>,
    filter: Filter,
    cursors: Vec<i64>,
    error: String,
    notice: String,
}
impl Panel {
    pub(super) fn open_review(&mut self, team: i64, room: i64, show: i64) {
        self.review.select(review::Target {
            team,
            room,
            show,
            focus: None,
        });
    }
    fn submit(&mut self, job: Job) {
        if self.pending.is_none()
            && self
                .worker
                .as_ref()
                .is_some_and(|w| w.tx.try_send(job).is_ok())
        {
            self.pending = Some(job);
        }
    }
    fn tick(
        &mut self,
        ctx: &egui::Context,
        scope: Scope,
        base: &str,
        token: &str,
    ) -> Result<(), Failure> {
        if self.scope != Some(scope) {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
        }
        if self
            .updated
            .is_some_and(|t| t.elapsed() > Duration::from_secs(10))
        {
            self.page = None;
        }
        if let Some(worker) = &self.worker {
            match worker.rx.try_recv() {
                Ok(reply) => {
                    let pending = self.pending.take();
                    self.error.clear();
                    match reply? {
                        Some(page) => {
                            if page.filter == self.filter
                                && page.before == self.cursors.last().copied()
                            {
                                self.page = Some(page);
                                self.updated = Some(Instant::now());
                                self.next = Some(Instant::now() + Duration::from_secs(4));
                            }
                        }
                        None => {
                            if let Some(Job::Acknowledge(id)) = pending {
                                self.notice = format!("已确认告警 #{id}。是否恢复以节点状态为准。");
                            }
                            self.page = None;
                            self.next = None;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.pending = None;
                    return Err(Failure::message("告警连接已停止"));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.pending.is_none() && self.next.is_none_or(|at| Instant::now() >= at) {
            if self.worker.is_none() {
                self.worker = Some(Worker::open(ctx.clone(), base, token, scope)?);
            }
            self.submit(Job::Read(self.filter, self.cursors.last().copied()));
        }
        Ok(())
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        base: &str,
        token: &str,
    ) -> bool {
        let scope = (workspace.id, workspace.member.id, workspace.member.role);
        if let Err(e) = self.tick(ui.ctx(), scope, base, token) {
            self.page = None;
            self.next = Some(Instant::now() + Duration::from_secs(5));
            if matches!(
                e.status,
                Some(reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN)
            ) {
                return true;
            }
            self.error = if e.status == Some(reqwest::StatusCode::CONFLICT) {
                "该告警已由其他成员确认，请刷新记录。".into()
            } else {
                format!("未能更新告警。{}。", e.text)
            };
        }
        let mut title = "团队告警".to_owned();
        let mut warning = !self.error.is_empty();
        if let Some(page) = &self.page {
            warning |= page.unread > 0 || page.active > 0 || !page.fresh;
            title.push_str(&format!(
                " · {} 条待确认 · {} 条仍在发生",
                page.unread, page.active
            ));
            if !page.fresh {
                title.push_str(" · 采样未更新");
            }
        } else if warning {
            title.push_str(" · 连接异常");
        }
        let color = if warning {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().text_color()
        };
        egui::CollapsingHeader::new(egui::RichText::new(title).color(color))
            .id_salt("team-alerts")
            .show(ui, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &self.error);
                }
                if !self.notice.is_empty() {
                    ui.label(&self.notice);
                }
                let mut older = None;
                let original = self.filter;
                let mut back = false;
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (filter, label) in [
                            (Filter::Unread, "待确认"),
                            (Filter::Active, "仍在发生"),
                            (Filter::All, "全部记录"),
                        ] {
                            ui.selectable_value(&mut self.filter, filter, label);
                        }
                        if ui.button("刷新告警").clicked() {
                            self.next = None;
                        }
                        if !self.cursors.is_empty() && ui.button("较新告警").clicked() {
                            back = true;
                        }
                        if let Some(page) = &self.page
                            && page.more
                            && ui.button("较早告警").clicked()
                        {
                            older = page.entries.last().map(|e| e.id);
                        }
                    });
                });
                if self.filter != original || back || older.is_some() {
                    if self.filter != original {
                        self.cursors.clear();
                    } else if back {
                        self.cursors.pop();
                    } else if let Some(id) = older {
                        self.cursors.push(id);
                    }
                    self.next = None;
                    self.page = None;
                    self.notice.clear();
                }
                let Some(page) = &self.page else {
                    if self.error.is_empty() {
                        ui.spinner();
                    }
                    return;
                };
                if !page.fresh {
                    ui.colored_label(
                        color,
                        "服务端超过 10 秒未完成告警扫描，请核对节点和服务状态。",
                    );
                }
                ui.weak("时间为 UTC。确认只记录团队已知悉，不会恢复推流、切换画面或关闭告警。");
                if page.entries.is_empty() {
                    ui.label("当前筛选下没有告警记录。");
                }
                let mut ack = None;
                egui::ScrollArea::vertical()
                    .max_height(365.)
                    .id_salt("alert-rows")
                    .show(ui, |ui| {
                        for e in &page.entries {
                            ui.push_id(e.id, |ui| {
                                if entry(ui, e, workspace, self.pending.is_none(), &mut self.review)
                                {
                                    ack = Some(e.id);
                                }
                            });
                        }
                    });
                if let Some(id) = ack {
                    self.submit(Job::Acknowledge(id));
                }
            });
        self.review.show(ui.ctx(), base, token);
        ui.ctx().request_repaint_after(if self.pending.is_some() {
            Duration::from_millis(200)
        } else {
            Duration::from_secs(1)
        });
        false
    }
}
fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::LateStart => "超过计划时间仍未开播",
        Kind::LostNode => "播出节点中断",
        Kind::Delivery => "目标未能持续发送",
        Kind::NoVideo => "目标视频发送进度未更新",
        Kind::NoAudio => "目标音频发送进度未更新",
        Kind::StatusStale => "节点播出状态未更新",
        Kind::BlockedSource => "受保护的采集来源不可用",
        Kind::Failed => "场次失败",
        Kind::Interrupted => "场次中断",
        Kind::Missed => "错过开播时间",
    }
}
fn outcome(value: Option<Resolution>) -> &'static str {
    match value {
        None => "仍在发生",
        Some(Resolution::Recovered) => "已恢复",
        Some(Resolution::Replaced) => "原执行代次已结束",
        Some(Resolution::Ended) => "场次已结束",
    }
}
fn entry(
    ui: &mut egui::Ui,
    e: &Entry,
    w: &Workspace,
    enabled: bool,
    review: &mut review::Panel,
) -> bool {
    let label = kind_label(e.kind);
    let state = outcome(e.resolution);
    let name = w
        .rooms
        .iter()
        .find(|r| r.id == e.room)
        .map_or("", |r| r.title.as_str());
    let mut ack = false;
    ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("#{} · {label} · {state}", e.id));
            if ui.button("复盘本场").clicked() {
                review.select(review::Target {
                    team: w.id,
                    room: e.room,
                    show: e.show,
                    focus: Some(e.id),
                });
            }
            if e.acknowledged_by.is_none()
                && w.member.role != Role::Viewer
                && ui
                    .add_enabled(enabled, egui::Button::new("确认知悉"))
                    .clicked()
            {
                ack = true;
            }
        });
        let mut target = format!("房间 #{} {name} · 场次 #{}", e.room, e.show);
        if e.generation > 0 {
            target.push_str(&format!(" · 第 {} 代", e.generation));
        }
        if !e.destination.is_empty() {
            target.push_str(&format!(" · 目标 {}", e.destination));
        }
        ui.label(target);
        ui.weak(format!(
            "发现 {}{}",
            e.opened_utc,
            e.closed_utc
                .as_ref()
                .map(|s| format!(" · 更新 {s}"))
                .unwrap_or_default()
        ));
        if let Some((by, at)) = e.acknowledged_by.zip(e.acknowledged_utc.as_ref()) {
            ui.weak(format!("成员 #{by} 已于 {at} 确认"));
        }
        if e.resolution.is_none() {
            ui.label(match e.kind {
                Kind::NoAudio => "请检查该目标的音频发包和观看端声音。静音也会发送音频包，单独调高推子不能解决停发。",
                Kind::Delivery | Kind::NoVideo => {
                    "请检查中控中的对应推流目标、网络和平台接收状态。"
                }
                Kind::BlockedSource => "请在节点检查采集绑定，确认来源恢复后再返回主场景。",
                _ => "请检查排期、节点心跳和可用并发容量。",
            });
        }
    });
    ack
}
