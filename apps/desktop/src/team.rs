use eframe::egui;
mod alerts;
mod answer_history;
mod assets;
mod billing;
mod calendar;
mod console;
mod integrity;
mod nodes;
mod preview;
mod quality;
mod recovery;
pub(crate) mod scenes;
mod versions;
mod wall;
use orange_program::team::*;
use reqwest::{Client, StatusCode, Url, redirect::Policy};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[cfg_attr(test, derive(Debug))]
struct Failure {
    status: Option<StatusCode>,
    text: String,
}
impl Failure {
    fn message(text: &str) -> Self {
        Self {
            status: None,
            text: text.into(),
        }
    }
}
fn endpoint(base: &str) -> Result<Url, Failure> {
    let mut url = Url::parse(base.trim()).map_err(|_| Failure::message("服务地址无效"))?;
    let local = url.host_str().is_some_and(|h| {
        h.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|a| a.is_loopback())
    });
    if !(url.scheme() == "https" || local && url.scheme() == "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(Failure::message(
            "输入 HTTPS 服务根地址。本机可使用 http://127.0.0.1:端口",
        ));
    }
    url.set_path("/v1/team");
    Ok(url)
}
fn client_for(url: &Url, timeout: Duration) -> Result<Client, Failure> {
    let builder = Client::builder();
    let builder = if url.scheme() == "http" {
        builder.no_proxy()
    } else {
        builder
    };
    builder
        .redirect(Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|_| Failure::message("无法初始化 HTTPS 客户端"))
}
async fn call(url: Url, token: String, op: Action) -> Result<Reply, Failure> {
    let client = client_for(&url, Duration::from_secs(15))?;
    call_with(&client, &url, &token, op).await
}
async fn call_with(client: &Client, url: &Url, token: &str, op: Action) -> Result<Reply, Failure> {
    let mut response = client
        .post(url.clone())
        .bearer_auth(token)
        .header(orange_program::resources::GRAPHICS_HEADER, "1")
        .header(orange_program::team::answers::SILENCE_HEADER, "1")
        .json(&op)
        .send()
        .await
        .map_err(|_| Failure::message("无法连接团队服务，请检查地址、网络和证书"))?;
    let status = response.status();
    if !status.is_success() {
        let text = match status {
            StatusCode::PAYMENT_REQUIRED => {
                "本次排期的费用预留将超过团队月预算，请缩短时长、调整线路或联系管理员"
            }
            StatusCode::TOO_MANY_REQUESTS => "本场模型请求额度或待处理指令数已达上限",
            StatusCode::UNAUTHORIZED => "成员口令已失效，请重新连接",
            StatusCode::FORBIDDEN => "当前成员没有此权限",
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY
                if matches!(
                    op,
                    Action::LiveCue {
                        cue: orange_program::team::LiveCue::Programme { .. },
                        ..
                    }
                ) =>
            {
                "场景或节目单状态已变化，请刷新中控并核对当前段落"
            }
            StatusCode::CONFLICT
                if matches!(
                    op,
                    Action::Audience {
                        operation: orange_program::team::AudienceOp::Shortlist { .. },
                        ..
                    }
                ) =>
            {
                "候选顺序、评论或播出场次已变化，请刷新中控后重新核对"
            }
            StatusCode::CONFLICT
                if matches!(
                    op,
                    Action::Audience {
                        operation: orange_program::team::AudienceOp::DraftReply { .. }
                            | orange_program::team::AudienceOp::ReviewReply { .. },
                        ..
                    }
                ) =>
            {
                "评论、答复版本或主持状态已变化，请刷新中控，重新核对后再批准"
            }
            StatusCode::CONFLICT
                if matches!(
                    op,
                    Action::Audience {
                        operation: orange_program::team::AudienceOp::WithdrawAnswer { .. },
                        ..
                    }
                ) =>
            {
                "选答已结束、已撤回或执行代次发生变化，请刷新中控核对"
            }
            StatusCode::CONFLICT if matches!(op, Action::Audience { .. }) => {
                "评论或播出状态已变化，请刷新中控后重新核对"
            }
            StatusCode::CONFLICT
                if matches!(
                    op,
                    Action::LiveCue {
                        cue: orange_program::team::LiveCue::Gesture { .. },
                        ..
                    }
                ) =>
            {
                "角色或动作状态已变化，请刷新中控后重试"
            }
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY
                if matches!(
                    op,
                    Action::LiveCue {
                        cue: LiveCue::MediaFade { .. } | LiveCue::ReturnMedia { .. },
                        ..
                    }
                ) =>
            {
                "素材音量、画面或执行节点已改变，请刷新中控后重试"
            }
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY
                if matches!(
                    op,
                    Action::LiveCue {
                        cue: LiveCue::RetryOutput { .. },
                        ..
                    }
                ) =>
            {
                "目标已重试或节点状态已变化，请核对最新线路状态"
            }
            StatusCode::CONFLICT
                if matches!(op, Action::CheckSeries { .. } | Action::BookSeries { .. }) =>
            {
                "重复排期的版本、时段或并发条件已变化，请刷新后检查全部场次"
            }
            StatusCode::UNPROCESSABLE_ENTITY
                if matches!(op, Action::CheckSeries { .. } | Action::BookSeries { .. }) =>
            {
                "请核对团队服务版本、场次间隔、已保存的节目内容和模型设置。每场须在未来 366 天内开始"
            }
            StatusCode::CONFLICT
                if matches!(op, Action::Reschedule { .. } | Action::StopBooking { .. }) =>
            {
                "场次已变化或新时段冲突，请刷新排期后核对房间、线路和并发上限"
            }
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::Reschedule { .. }) => {
                "新时间必须是未来 366 天内的有效时间"
            }
            StatusCode::NOT_FOUND if matches!(op, Action::BrowseCalendar { .. }) => {
                "本房间没有这个场次或对应批次，仍显示原列表"
            }
            StatusCode::CONFLICT
                if matches!(op, Action::NodeImpact { .. } | Action::SetNodeDrain { .. }) =>
            {
                "节点维护设置已变化，请刷新排期后重新检查"
            }
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::NodeImpact { .. }) => {
                "请核对团队服务是否支持节点维护检查"
            }
            StatusCode::CONFLICT if matches!(op, Action::CheckBooking { .. }) => {
                "房间版本已变化，请刷新房间后重新检查"
            }
            StatusCode::CONFLICT if matches!(op, Action::Book { .. }) => {
                "排期冲突：请核对已保存的草稿版本、房间和线路占用，以及团队并发上限"
            }
            StatusCode::CONFLICT if matches!(op, Action::SetCapacity { .. }) => {
                "已有排期需要更高的并发上限，请先调整排期"
            }
            StatusCode::CONFLICT
                if matches!(
                    op,
                    Action::TransferOptions { .. }
                        | Action::TransferShow { .. }
                        | Action::CancelTransfer { .. }
                ) =>
            {
                "场次代次或迁移状态已变，请刷新排期后重新核对"
            }
            StatusCode::PRECONDITION_FAILED
                if matches!(
                    op,
                    Action::TransferOptions { .. } | Action::TransferShow { .. }
                ) =>
            {
                "原节点不支持迁移或目标已不可用，请检查节点版本并重新选择"
            }
            StatusCode::PRECONDITION_FAILED => "该线路没有在线且支持团队场景的执行端",
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::ChooseScenes { .. }) => {
                "请检查场景的采集绑定、角色和备用场景"
            }
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::CheckBooking { .. }) => {
                "请核对开播时间、时长、模型标签和团队服务版本"
            }
            StatusCode::UNPROCESSABLE_ENTITY
                if matches!(op, Action::Alerts { .. } | Action::AcknowledgeAlert { .. }) =>
            {
                "请检查服务是否支持团队告警"
            }
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::Multiview { .. }) => {
                "服务未接受多房间监看请求"
            }
            StatusCode::UNPROCESSABLE_ENTITY if matches!(op, Action::Book { .. }) => {
                "请核对场景、角色、模型标签、开播时间和节目单。排期须在未来 366 天内"
            }
            StatusCode::CONFLICT => "版本或成员状态已变化，请重新打开记录；团队须保留一名管理员",
            StatusCode::NOT_FOUND => "团队中找不到该记录",
            StatusCode::UNPROCESSABLE_ENTITY => "请检查房间、节目单和成员名称",
            _ => "团队服务暂时不可用",
        };
        return Err(Failure {
            status: Some(status),
            text: text.into(),
        });
    }
    let limit = if matches!(op, Action::Preview { .. }) {
        72 * 1024
    } else if matches!(op, Action::Multiview { .. }) {
        768 * 1024
    } else {
        4 * 1024 * 1024
    };
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Failure::message("读取团队响应失败"))?
    {
        if chunk.len() + bytes.len() > limit {
            return Err(Failure::message("团队响应过大"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Failure::message("工作台与团队服务版本不兼容"))
}

/// Explicitly limit local uploads to programme content. Neither desktop
/// may send a room path, credential, destination or device binding here.
pub(crate) struct Local<'a> {
    pub title: &'a str,
    pub opening: &'a str,
    pub rundown: &'a orange_program::rundown::Rundown,
}
impl Local<'_> {
    fn snapshot(&self) -> Draft {
        Draft {
            title: self.title.to_owned(),
            opening: self.opening.to_owned(),
            rundown: self.rundown.clone(),
        }
    }
}

pub struct Panel {
    programme: crate::programme::Editor,
    versions: versions::Panel,
    saved: Option<Draft>,
    presenter: crate::presenter::Editor,
    library: assets::Library,
    integrity: integrity::Panel,
    scenes: scenes::Library,
    billing: billing::Panel,
    schedule: calendar::Editor,
    wall: wall::Panel,
    alerts: alerts::Panel,
    base: String,
    token: String,
    session: Option<Workspace>,
    room: Option<Room>,
    members: Vec<Member>,
    invite_name: String,
    role: Role,
    issued: Option<String>,
    events: Vec<Event>,
    after: i64,
    pending: Option<mpsc::Receiver<Result<Reply, Failure>>>,
    status: String,
    last_check: Instant,
    create_id: Option<(Vec<u8>, String)>,
    confirm_revocation: Option<i64>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            programme: Default::default(),
            versions: Default::default(),
            saved: None,
            presenter: Default::default(),
            library: Default::default(),
            integrity: Default::default(),
            scenes: Default::default(),
            billing: Default::default(),
            schedule: Default::default(),
            wall: Default::default(),
            alerts: Default::default(),
            base: "http://127.0.0.1:7843".into(),
            token: String::new(),
            session: None,
            room: None,
            members: vec![],
            invite_name: String::new(),
            role: Role::Viewer,
            issued: None,
            events: vec![],
            after: 0,
            pending: None,
            status: String::new(),
            last_check: Instant::now(),
            create_id: None,
            confirm_revocation: None,
        }
    }
}
impl Panel {
    fn send(&mut self, ctx: &egui::Context, op: Action) {
        if self.pending.is_some() {
            return;
        }
        let url = match endpoint(&self.base) {
            Ok(u) => u,
            Err(e) => {
                self.status = e.text;
                return;
            }
        };
        let token = self.token.trim().to_owned();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Failure::message("无法启动连接任务"))
                .and_then(|rt| rt.block_on(call(url, token, op)));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }
    #[cfg(windows)]
    pub(crate) fn leave(&mut self) {
        self.wall = Default::default();
        self.alerts = Default::default();
    }
    fn clear(&mut self) {
        let base = self.base.clone();
        *self = Self {
            base,
            ..Default::default()
        };
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        let msg = match rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(Failure::message("团队连接任务已结束")),
        };
        self.pending = None;
        match msg {
            Ok(Reply::Alerts(_) | Reply::AlertAcknowledged { .. }) => {
                self.status = "告警响应与当前请求不符".into()
            }
            Ok(Reply::Preview(_) | Reply::Multiview(_)) => {
                self.status = "预览响应与当前请求不符".into()
            }
            Err(e) => {
                self.schedule.clear_impact();
                self.schedule.invalidate_check();
                if e.status == Some(StatusCode::UNAUTHORIZED) {
                    self.clear();
                }
                if e.status == Some(StatusCode::FORBIDDEN) {
                    self.versions = Default::default();
                    self.programme = Default::default();
                    self.members.clear();
                    self.issued = None;
                    self.last_check = Instant::now() - Duration::from_secs(6);
                }
                self.status = e.text;
            }
            Ok(Reply::Workspace(s)) => {
                if s.member.role == Role::Viewer
                    || self.room.as_ref().is_some_and(|room| {
                        !s.rooms
                            .iter()
                            .any(|new| new.id == room.id && new.revision == room.revision)
                    })
                {
                    self.schedule.invalidate_check();
                }
                if s.member.role == Role::Viewer {
                    self.programme = Default::default();
                    self.versions = Default::default();
                    if let (Some(r), Some(saved)) = (&mut self.room, &self.saved) {
                        r.draft.clone_from(saved);
                    }
                    self.schedule.console = Default::default();
                }
                if s.member.role != Role::Admin {
                    self.schedule.clear_impact();
                    self.schedule.clear_transfer();
                    self.members.clear();
                    self.issued = None;
                    self.confirm_revocation = None;
                }
                self.session = Some(s);
                self.last_check = Instant::now();
                if let Some(room) = self.schedule.room() {
                    self.send(ctx, Action::Calendar { room });
                }
            }
            Ok(Reply::Room(room)) => {
                if self.room.as_ref().is_none_or(|r| r.id != room.id) {
                    self.schedule = Default::default();
                }
                self.programme = Default::default();
                self.versions = Default::default();
                self.saved = Some(room.draft.clone());
                self.room = Some(room);
                self.create_id = None;
                self.status.clear();
                self.send(ctx, Action::Workspace);
            }
            Ok(Reply::Scenes { versions, more }) => self.scenes.set(versions, more),
            Ok(Reply::ScenesChosen(updated)) => {
                if let Some(r) = &mut self.room
                    && r.id == updated.id
                {
                    r.scene = updated.scene;
                    r.backup = updated.backup;
                    r.revision = updated.revision;
                }
                self.status = "已保存团队房间的节目画面，已有排期保持原版本".into();
                self.send(ctx, Action::Workspace);
            }
            Ok(Reply::Assets { versions, more }) => self.library.set(versions, more),
            Ok(Reply::AssetChosen(updated)) => {
                if let Some(room) = &mut self.room
                    && room.id == updated.id
                {
                    room.asset = updated.asset;
                    room.revision = updated.revision;
                }
                self.status = "已保存团队房间选角".into();
                self.send(ctx, Action::Workspace);
            }
            Ok(Reply::Members(list)) => {
                self.members = list;
            }
            Ok(Reply::Issued(new)) => {
                self.issued = Some(new.token);
                self.invite_name.clear();
                self.status = "成员已创建，请单独交付成员口令".into();
                self.send(ctx, Action::Members);
            }
            Ok(Reply::Updated) => {
                self.confirm_revocation = None;
                self.members.clear();
                self.status = "成员权限已更新".into();
                self.send(ctx, Action::Workspace);
            }
            Ok(Reply::Events(events)) => {
                if let Some(last) = events.last() {
                    self.after = last.sequence;
                }
                self.events.extend(events);
                let excess = self.events.len().saturating_sub(200);
                self.events.drain(..excess);
            }
            Ok(Reply::Calendar(calendar)) => {
                let active = self.schedule.console.id().filter(|id| {
                    calendar
                        .shows
                        .iter()
                        .any(|s| s.id == *id && s.state == "sending")
                });
                self.schedule.apply(calendar);
                if let Some(id) = active {
                    self.send(ctx, Action::Console { id });
                } else {
                    self.schedule.console = Default::default();
                }
            }
            Ok(Reply::Console(c)) => {
                let pending = self.schedule.console.waiting();
                self.schedule.console.set(c);
                if pending && !self.schedule.console.waiting() {
                    self.status = "节点已更新画面状态，请核对预览。".into();
                }
            }
            Ok(Reply::CueQueued(c)) => {
                self.schedule.console.accepted();
                self.schedule.console.set(c);
                self.status = "指令已排队".into();
            }
            Ok(Reply::Usage(report)) => self.billing.apply(report),
            Ok(Reply::UsageDetail { id, generations }) => {
                self.billing.details = Some((id, generations))
            }
            Ok(Reply::UsagePolicySaved) => {
                self.status = "用量策略已保存，新排期使用新单价".into();
                let page = self.billing.first_page();
                self.send(ctx, page);
            }
            Ok(Reply::ProgrammeVersions(page)) => {
                if !self.versions.accept(page) {
                    self.status = "节目列表与所选房间不符，请重新读取".into();
                }
            }
            Ok(Reply::ProgrammeVersion(edition)) => {
                if let Some(review) = self.versions.review(edition) {
                    self.programme.review(review);
                } else {
                    self.status = "节目版本与本次选择不符，请重新核对".into();
                }
            }
            Ok(Reply::AnswerHistory(page)) => {
                if !self.schedule.answers.receive(page) {
                    self.status = "选答记录与本次请求不符，请刷新执行记录".into();
                }
            }
            Ok(Reply::Runs {
                id,
                attempts,
                observations,
            }) => {
                self.schedule.answers = Default::default();
                self.schedule.history = Some((id, attempts));
                self.schedule.observations = observations;
            }
            Ok(Reply::SeriesCheck(report)) => {
                if !self.schedule.receive_series(report) {
                    self.status = "重复排期已更改，请重新检查全部场次".into();
                }
            }
            Ok(Reply::SeriesBooked(receipt)) => {
                self.schedule.ack();
                let action = if receipt.replayed {
                    "已核对原排期"
                } else {
                    "已提交重复排期"
                };
                self.status = format!("{action} · 共 {} 场", receipt.ids.len());
                if !receipt.budget_warnings.is_empty() {
                    self.status.push_str(&format!(
                        " · {} 场触发预算提醒，请查看团队用量",
                        receipt.budget_warnings.len()
                    ));
                }
                let room = receipt.room;
                self.schedule.last_series = Some(receipt);
                self.send(ctx, Action::Calendar { room });
            }
            Ok(Reply::BookingCheck(report)) => {
                if !self.schedule.receive_check(report) {
                    self.status = "排期设置已更改，请重新检查".into();
                }
            }
            Ok(Reply::NodeImpact(report)) => {
                if !self.schedule.receive_impact(report) {
                    self.status = "节点或排期已变化，请刷新后重新检查维护影响".into();
                }
            }
            Ok(Reply::TransferOptions(data)) => {
                self.schedule.transfer_options(data);
            }
            Ok(Reply::TransferStatus(receipt)) => {
                self.status = format!("场次 #{} · {}", receipt.show, receipt.phase.label());
                self.schedule.clear_transfer();
                self.send(ctx, Action::Calendar { room: receipt.room });
            }
            Ok(Reply::Booking(show)) => {
                self.schedule.ack();
                self.status = format!(
                    "场次 #{} · {} · {}",
                    show.id,
                    calendar::state(&show.state),
                    calendar::local_time(show.starts)
                );
                if let Some(warning) = show.budget_warning {
                    self.status.push_str(" · ");
                    self.status.push_str(&warning);
                }
                let refresh = self.schedule.refresh(show.room);
                self.send(ctx, refresh);
            }
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        local: Option<Local<'_>>,
        local_asset: Option<&orange_avatar::Asset>,
    ) -> Option<Box<Room>> {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        match self.scenes.poll(&mut self.status) {
            Ok(Some(op)) => self.send(&ctx, op),
            Ok(None) => {}
            Err(e) => {
                if e.status == Some(StatusCode::UNAUTHORIZED) {
                    self.clear();
                }
                self.status = e.text;
            }
        }
        if let Some(result) = self.library.poll() {
            match result {
                Ok(assets::Done::Published(asset)) => {
                    self.status = format!("团队已发布 {} · v{}", asset.name, asset.version);
                    let page = self.library.first();
                    self.send(&ctx, page);
                }
                Ok(assets::Done::Rehearsal(room)) => return Some(room),
                Err(e) => {
                    if e.status == Some(StatusCode::UNAUTHORIZED) {
                        self.clear();
                    }
                    self.status = e.text;
                }
            }
        }
        ui.heading("团队工作台");
        if self.session.is_none() {
            ui.add_enabled_ui(self.pending.is_none(), |ui| {
                ui.label("服务地址");
                ui.text_edit_singleline(&mut self.base);
                ui.label("成员口令");
                ui.add(egui::TextEdit::singleline(&mut self.token).password(true));
            });
            if ui
                .add_enabled(
                    self.pending.is_none() && !self.token.trim().is_empty(),
                    egui::Button::new("连接团队"),
                )
                .clicked()
            {
                self.status.clear();
                self.send(&ctx, Action::Workspace);
            }
            ui.label(&self.status);
            return None;
        }
        if ui.button("断开团队连接").clicked() {
            self.clear();
            return None;
        }
        let s = self.session.as_ref().unwrap();
        ui.label(format!(
            "{}（团队 #{}）· {} · {}",
            s.name,
            s.id,
            s.member.name,
            s.member.role.label()
        ));
        if self.alerts.show(ui, s, &self.base, self.token.trim())
            || self.wall.show(ui, s, &self.base, self.token.trim())
            || self.schedule.check_access(s)
        {
            self.clear();
            self.status = "成员权限或连接已变化，请重新连接团队。".into();
            return None;
        }
        let role = s.member.role;
        let mut op = None;
        let mut copy = None;
        let mut access_changed = false;
        if self.library.busy() {
            ui.label("正在传输并校验角色版本…");
        }
        self.scenes.progress(ui);
        ui.add_enabled_ui(
            self.pending.is_none() && !self.library.busy() && !self.scenes.busy(),
            |ui| {
                ui.collapsing("团队场景库", |ui| {
                    if let Some(a) =
                        self.scenes
                            .show(ui, role, self.room.as_ref(), &self.base, &self.token)
                    {
                        op = Some(a);
                    }
                });
                ui.collapsing("团队角色库", |ui| {
                    if let Some(a) = self.library.show(
                        ui,
                        role,
                        self.room.as_ref(),
                        local_asset,
                        &self.base,
                        &self.token,
                    ) {
                        op = Some(a);
                    }
                });
                ui.collapsing("用量与账单", |ui| {
                    if let Some(action) = self.billing.show(ui, s, &self.base, &self.token) {
                        op = Some(action);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("刷新房间").clicked() {
                        op = Some(Action::Workspace);
                    }
                    if role != Role::Viewer
                        && let Some(local) = &local
                        && ui
                            .button(format!("将本机「{}」作为新团队草稿", local.title))
                            .clicked()
                    {
                        let draft = local.snapshot();
                        let bytes = serde_json::to_vec(&draft).expect("serializable room");
                        if self
                            .create_id
                            .as_ref()
                            .is_none_or(|(prior, _)| prior != &bytes)
                        {
                            match crate::production::nonce() {
                                Ok(id) => self.create_id = Some((bytes, id)),
                                Err(_) => {
                                    self.status = "无法生成草稿请求编号".into();
                                    return;
                                }
                            }
                        }
                        op = Some(Action::CreateRoom {
                            request_id: self.create_id.as_ref().unwrap().1.clone(),
                            draft,
                        });
                    }
                });
                for r in &s.rooms {
                    if ui
                        .selectable_label(
                            self.room
                                .as_ref()
                                .is_some_and(|selected| selected.id == r.id),
                            format!("{} · 版本 {}", r.title, r.revision),
                        )
                        .clicked()
                    {
                        op = Some(Action::Room { id: r.id });
                    }
                }
                if let Some(r) = &mut self.room {
                    ui.separator();
                    ui.label(format!("团队草稿 #{} · 版本 {}", r.id, r.revision));
                    ui.add_enabled_ui(role != Role::Viewer, |ui| {
                        ui.label("房间名称");
                        ui.text_edit_singleline(&mut r.draft.title);
                        ui.label("开场词");
                        ui.text_edit_multiline(&mut r.draft.opening);
                        if let Some(key) = r
                            .asset
                            .as_ref()
                            .map(|a| a.digest.as_str())
                            .or_else(|| self.schedule.default_actor(r.id))
                        {
                            self.presenter.show(
                                ui,
                                &mut r.draft.rundown,
                                key,
                                self.schedule.voice_inventory(r.id),
                            );
                        }
                        if role != Role::Viewer {
                            if let Some(read) = self.versions.show(ui, &s.rooms, r.id) {
                                op = Some(read);
                            }
                            if self
                                .programme
                                .reuse(ui, &mut r.draft.opening, &mut r.draft.rundown)
                            {
                                self.status = "草稿已更改，核对后请保存团队草稿".into();
                            }
                        }
                        ui.push_id(("team-rundown", r.id), |ui| {
                            ui.collapsing("编辑团队节目单和动作", |ui| {
                                self.programme
                                    .edit(ui, &mut r.draft.rundown, None, &mut |_| {});
                                ui.weak(
                                    "点「保存团队草稿」后生效。已经排期的节目继续使用冻结版本。",
                                );
                            });
                        });
                        if ui.button("保存团队草稿").clicked() {
                            op = Some(Action::UpdateRoom {
                                id: r.id,
                                change: UpdateRoom {
                                    revision: r.revision,
                                    draft: r.draft.clone(),
                                },
                            });
                        }
                        if let Some(local) = &local
                            && ui.button("用当前本机节目单替换此草稿的节目单").clicked()
                        {
                            self.programme = Default::default();
                            r.draft.rundown = local.rundown.clone();
                            self.status = "节目单已载入，保存团队草稿后生效".into();
                        }
                    });
                    crate::programme::gestures::summary(ui, &r.draft.rundown.opening_gestures);
                    for segment in &r.draft.rundown.items {
                        ui.label(format!("{} · {}", segment.kind.label(), segment.title));
                        crate::programme::gestures::summary(ui, &segment.gestures);
                    }
                    if let Some(asset) = &r.asset {
                        ui.label(format!(
                            "已选角色：{} · v{} · {}",
                            asset.name, asset.version, asset.digest
                        ));
                        if role != Role::Viewer && ui.button("恢复线路默认角色").clicked() {
                            op = Some(Action::ChooseAsset {
                                id: r.id,
                                revision: r.revision,
                                digest: None,
                            });
                        }
                        if ui.button("取回本场角色和草稿到本机排练").clicked() {
                            self.library.copy(
                                ctx.clone(),
                                self.base.clone(),
                                self.token.clone(),
                                Box::new(r.clone()),
                            );
                        }
                    } else if ui
                        .button(if local_asset.is_some() {
                            "使用本机当前角色创建排练副本"
                        } else {
                            "创建无角色排练副本"
                        })
                        .clicked()
                    {
                        copy = Some(Box::new(r.clone()));
                    }
                    access_changed = self.integrity.show(ui, s, r, &self.base, self.token.trim());
                    self.schedule
                        .draft_changed(self.saved.as_ref() != Some(&r.draft));
                    if let Some(next) =
                        self.schedule
                            .show(ui, r, role, &mut self.status, &self.base, &self.token)
                    {
                        op = Some(next);
                    }
                }
                if role == Role::Admin {
                    ui.collapsing("成员管理", |ui| {
                        if ui.button("读取成员").clicked() {
                            op = Some(Action::Members);
                        }
                        for m in &self.members {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!("#{} · {} · {}", m.id, m.name, m.role.label()));
                                if !m.active {
                                    ui.label("已撤权");
                                    return;
                                }
                                egui::ComboBox::from_id_salt(("role", m.id))
                                    .selected_text("调整角色")
                                    .show_ui(ui, |ui| {
                                        for r in [Role::Viewer, Role::Operator, Role::Admin] {
                                            if ui.selectable_label(m.role == r, r.label()).clicked()
                                                && r != m.role
                                            {
                                                op = Some(Action::ChangeMember {
                                                    id: m.id,
                                                    change: ChangeMember {
                                                        role: r,
                                                        active: true,
                                                    },
                                                });
                                            }
                                        }
                                    });
                                if self.confirm_revocation == Some(m.id) {
                                    if ui.button("确认撤销口令").clicked() {
                                        op = Some(Action::ChangeMember {
                                            id: m.id,
                                            change: ChangeMember {
                                                role: m.role,
                                                active: false,
                                            },
                                        });
                                    }
                                    if ui.button("取消").clicked() {
                                        self.confirm_revocation = None;
                                    }
                                } else if ui.button("撤权").clicked() {
                                    self.confirm_revocation = Some(m.id);
                                }
                            });
                        }
                        ui.label("新成员名称");
                        ui.text_edit_singleline(&mut self.invite_name);
                        ui.horizontal(|ui| {
                            for r in [Role::Viewer, Role::Operator, Role::Admin] {
                                ui.selectable_value(&mut self.role, r, r.label());
                            }
                        });
                        if ui
                            .add_enabled(
                                !self.invite_name.trim().is_empty(),
                                egui::Button::new("创建成员口令"),
                            )
                            .clicked()
                        {
                            op = Some(Action::Invite {
                                invite: Invite {
                                    name: self.invite_name.clone(),
                                    role: self.role,
                                },
                            });
                        }
                        if let Some(token) = &self.issued {
                            if ui.button("复制新成员口令").clicked() {
                                ctx.copy_text(token.clone());
                            }
                            if ui.button("清除本次口令").clicked() {
                                self.issued = None;
                            }
                        }
                    });
                }
                ui.collapsing("操作记录", |ui| {
                    if ui.button("读取后续记录").clicked() {
                        op = Some(Action::Events { after: self.after });
                    }
                    for e in self.events.iter().rev() {
                        let action = match e.action.as_str() {
                            "team_created" => "新建团队",
                            "room_created" => "新建房间",
                            "room_updated" => "保存草稿",
                            "node_draining" => "排空团队节点",
                            "transfer_requested" => "申请迁移播出节点",
                            "transfer_cancelled" => "取消迁移播出节点",
                            "node_resumed" => "节点恢复接单",
                            "scene_published" => "发布场景版本",
                            "alert_acknowledged" => "确认运行告警",
                            "live_cue" => "现场指令",
                            "media_fade_result" => "节点素材音量回执",
                            "media_return_result" => "恢复主场景与素材音量",
                            "reply_drafted" => "提交人工答复",
                            "reply_approved" => "批准人工答复",
                            "reply_rejected" => "退回人工答复",
                            "reply_finished" => "人工答复播报完成",
                            "answer_withdrawn" => "撤回指定选答",
                            "comment_shortlist" => "调整候选评论",
                            "comment_selected" => "选择评论作答",
                            "comment_dismissed" => "略过评论",
                            "room_scene_selected" => "选择房间场景",
                            "asset_published" => "发布角色版本",
                            "room_asset_selected" => "选择房间角色",
                            "member_invited" => "创建成员",
                            "member_revoked" => "成员撤权",
                            "role_changed" => "调整角色",
                            other => other,
                        };
                        ui.label(format!(
                            "{} · 成员 #{} · {} · #{} {}",
                            e.at, e.member, action, e.subject, e.detail
                        ));
                    }
                });
            },
        );
        if access_changed {
            self.clear();
            self.status = "成员权限已变化，请重新连接团队。".into();
            return None;
        }
        if let Some((room, show)) = self.schedule.alert_review.take() {
            self.alerts.open_review(s.id, room, show);
            ctx.request_repaint();
        }
        if let Some(op) = op {
            self.status.clear();
            self.send(&ctx, op);
        } else if self.last_check.elapsed() >= Duration::from_secs(5)
            && self.pending.is_none()
            && !self.library.busy()
            && !self.scenes.busy()
        {
            self.last_check = Instant::now();
            self.send(&ctx, Action::Workspace);
        }
        ctx.request_repaint_after(if self.schedule.console.waiting() {
            Duration::from_millis(160)
        } else {
            Duration::from_secs(1)
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        copy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_only_go_to_expected_origins() {
        assert!(endpoint("https://studio.example").is_ok());
        assert!(endpoint("http://[::1]:7843").is_ok());
        for wrong in [
            "http://studio.example",
            "https://user@studio.example",
            "https://studio.example/some/path",
            "https://studio.example/?token=value",
        ] {
            assert!(endpoint(wrong).is_err());
        }
    }

    #[test]
    #[ignore = "run from the PostgreSQL tenancy test using a temporary team and member"]
    fn native_panel_reads_live_team_and_room() {
        let mut panel = Panel {
            base: std::env::var("ORANGE_TEST_TEAM_BASE").unwrap(),
            token: std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap(),
            ..Panel::default()
        };
        let ctx = egui::Context::default();
        let sheet = Default::default();
        let copy = std::cell::RefCell::new(None);
        let draw = |panel: &mut Panel, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 1800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(result) = panel.show(
                            ui,
                            Some(Local {
                                title: "本机排练样本",
                                opening: "",
                                rundown: &sheet,
                            }),
                            Some(&orange_avatar::Asset::Builtin {
                                id: "orange-duck".into(),
                            }),
                        ) {
                            copy.replace(Some(result));
                        }
                    });
                },
            )
        };
        let complete = |panel: &mut Panel| {
            let deadline = Instant::now() + Duration::from_secs(12);
            while panel.pending.is_some() {
                let _ = draw(panel, vec![]);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        panel.send(&ctx, Action::Workspace);
        complete(&mut panel);
        let session = panel.session.as_ref().expect("team workspace");
        assert_eq!(session.name, "动物台");
        assert_eq!(session.rooms.len(), 1);
        let id = session.rooms[0].id;
        panel.send(&ctx, Action::Room { id });
        complete(&mut panel);
        assert_eq!(panel.room.as_ref().unwrap().draft.opening, "柏树");
        let frame = draw(&mut panel, vec![]);
        let point = frame
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == "取回本场角色和草稿到本机排练"
                {
                    let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                    return rect.is_positive().then(|| rect.center());
                }
                None
            })
            .expect("visible rehearsal button");
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let _ = draw(
            &mut panel,
            vec![egui::Event::PointerMoved(point), button(true)],
        );
        let _ = draw(&mut panel, vec![button(false)]);
        let deadline = Instant::now() + Duration::from_secs(15);
        while copy.borrow().is_none() {
            let _ = draw(&mut panel, vec![]);
            assert!(Instant::now() < deadline, "{}", panel.status);
            std::thread::sleep(Duration::from_millis(15));
        }
        let room = copy.take().unwrap();
        let draft = room.draft;
        let item = room.asset.unwrap();
        assert_eq!(item.asset_id, "stage-host");
        #[cfg(windows)]
        {
            let mut local_store = crate::room::RoomStore::open().unwrap();
            let key = local_store.add_shared_character(&item).unwrap();
            local_store
                .create_template(&draft.title, &draft.opening, &draft.rundown, &key)
                .unwrap();
            drop(local_store);
            let store = crate::room::RoomStore::open().unwrap();
            let (entries, selected) = store.characters().unwrap();
            assert_eq!(selected, key);
            assert_eq!(store.load().unwrap().opening, "柏树");
            assert_eq!(
                entries
                    .iter()
                    .find(|e| e.key == key)
                    .unwrap()
                    .asset
                    .read()
                    .unwrap()
                    .digest(),
                key
            );
        }
        let root = orange_sessions::user_data().unwrap();
        let retrieved = orange_avatar::Asset::Directory {
            path: root.join("characters").join(&item.digest),
            digest: item.digest.clone(),
        };
        assert_eq!(retrieved.read().unwrap().digest(), item.digest);
        assert_eq!(draft.opening, "柏树");
        panel.send(&ctx, Action::Calendar { room: id });
        complete(&mut panel);
        assert_eq!(panel.schedule.room(), Some(id));
        panel.send(
            &ctx,
            Action::Usage {
                comparison: Default::default(),
                month: chrono::Utc::now().format("%Y-%m").to_string(),
                room: Some(id),
                after: 0,
            },
        );
        complete(&mut panel);
        assert!(panel.billing.has_report_for(id));
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("账单.csv");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let month = chrono::Utc::now().format("%Y-%m").to_string();
        let mut edition = orange_avatar::builtin("studio-fox").unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&edition.manifest).unwrap();
        manifest["id"] = "stage-host".into();
        manifest["version"] = "2".into();
        edition.manifest = serde_json::to_vec(&manifest).unwrap();
        let digest = edition.install(tmp.path()).unwrap();
        let asset = orange_avatar::Asset::Directory {
            path: tmp.path().join(&digest),
            digest: digest.clone(),
        };
        let denied = rt
            .block_on(assets::publish(&panel.base, &panel.token, &asset))
            .unwrap_err();
        assert_eq!(denied.status, Some(StatusCode::FORBIDDEN), "{denied:?}");
        let artist = std::env::var("ORANGE_TEST_PUBLISH_MEMBER").unwrap();
        let (primary, backup) = rt.block_on(scenes::check_client(
            &panel.base,
            &artist,
            &panel.token,
            tmp.path(),
        ));
        let url = endpoint(&panel.base).unwrap();
        let revision = panel.room.as_ref().unwrap().revision;
        let Reply::ScenesChosen(assigned) = rt
            .block_on(call(
                url.clone(),
                artist.clone(),
                Action::ChooseScenes {
                    id,
                    revision,
                    scene: Some(primary),
                    backup: Some(backup),
                },
            ))
            .unwrap()
        else {
            panic!("choose scenes")
        };
        let Reply::Room(selected) = rt
            .block_on(call(url, panel.token.clone(), Action::Room { id }))
            .unwrap()
        else {
            panic!("read back")
        };
        assert_eq!(selected.revision, assigned.revision);
        crate::scene_studio::team::verify_download(&panel, selected);
        let receipt = rt
            .block_on(assets::publish(&panel.base, &artist, &asset))
            .unwrap();
        assert_eq!(receipt.digest, digest);
        assert_eq!(
            rt.block_on(assets::fetch(&panel.base, &panel.token, &receipt))
                .unwrap()
                .digest(),
            digest
        );
        rt.block_on(billing::download(
            &panel.base,
            &panel.token,
            &month,
            Some(id),
            &file,
        ))
        .unwrap();
        let original = std::fs::read(&file).unwrap();
        assert!(original.starts_with(b"\xef\xbb\xbfrow_kind"));
        assert!(
            rt.block_on(billing::download(
                &panel.base,
                "invalid",
                &month,
                Some(id),
                &file
            ))
            .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), original);
        panel.clear();
        assert!(panel.token.is_empty() && panel.room.is_none() && panel.session.is_none());
    }
}
