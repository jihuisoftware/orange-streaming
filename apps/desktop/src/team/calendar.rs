pub(super) mod check;
mod maintenance;
mod relocate;
mod repeat;
#[cfg(test)]
mod tests;
mod timing;
use chrono::{Local, NaiveDateTime, TimeZone};
use eframe::egui;
use orange_program::team::*;

pub fn state(s: &str) -> &str {
    match s {
        "queued" => "待开播",
        "starting" => "连接目的地",
        "sending" => "已开始发送",
        "stopping" => "正在停止",
        "ended" => "已结束",
        "cancelled" => "已取消",
        "missed" => "已错过",
        "failed" => "推流失败",
        "interrupted" => "执行中断",
        "unreachable" => "执行端失联",
        other => other,
    }
}
pub(super) fn local_time(seconds: i64) -> String {
    Local
        .timestamp_opt(seconds, 0)
        .single()
        .map(|v| v.format("%Y-%m-%d %H:%M:%S %:z").to_string())
        .unwrap_or_default()
}
pub struct Editor {
    export: super::quality::Export,
    pub(super) alert_review: Option<(i64, i64)>,
    preview: super::preview::Panel,
    pub console: super::console::Panel,
    pub history: Option<(i64, Vec<Run>)>,
    pub answers: super::answer_history::Panel,
    pub observations: Vec<orange_program::viewing::Observation>,
    calendar: Option<Calendar>,
    route: Option<i64>,
    capacity: i32,
    immediate: bool,
    start: String,
    minutes: u32,
    check: check::Panel,
    booked: super::integrity::Booked,
    repeat: repeat::Panel,
    pub(super) last_series: Option<series::Receipt>,
    edited: bool,
    maintenance: maintenance::Panel,
    relocate: relocate::Panel,
    request: Option<Booking>,
    stop: Option<(i64, Option<i64>)>,
    timing: timing::Panel,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            export: Default::default(),
            alert_review: None,
            preview: Default::default(),
            console: Default::default(),
            history: None,
            answers: Default::default(),
            observations: vec![],
            calendar: None,
            route: None,
            capacity: 2,
            immediate: false,
            start: (Local::now() + chrono::Duration::minutes(5))
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            minutes: 30,
            check: Default::default(),
            booked: Default::default(),
            repeat: Default::default(),
            last_series: None,
            edited: false,
            maintenance: Default::default(),
            relocate: Default::default(),
            request: None,
            stop: None,
            timing: Default::default(),
        }
    }
}
impl Editor {
    pub(super) fn check_access(&mut self, workspace: &Workspace) -> bool {
        self.booked.reconcile(workspace, self.calendar.as_ref())
    }
    pub fn default_actor(&self, room: i64) -> Option<&str> {
        self.calendar
            .as_ref()
            .filter(|c| c.room == room)?
            .routes
            .iter()
            .find(|r| Some(r.id) == self.route)?
            .actor_digest
            .as_deref()
    }
    pub fn voice_inventory(
        &self,
        room: i64,
    ) -> impl Iterator<Item = &orange_program::presenter::InstalledVoice> {
        self.calendar
            .iter()
            .filter(move |c| c.room == room)
            .flat_map(|c| &c.nodes)
            .filter(|node| !node.workers.is_empty())
            .flat_map(|n| n.hardware.voices.iter().flatten())
    }
    pub fn room(&self) -> Option<i64> {
        self.calendar.as_ref().map(|v| v.room)
    }
    pub fn transfer_options(&mut self, data: transfer::Options) {
        if let Some(c) = &self.calendar {
            self.relocate.receive(data, &c.shows);
        }
    }
    pub fn receive_impact(&mut self, report: orange_program::team::maintenance::Report) -> bool {
        self.maintenance.receive(report, self.calendar.as_ref())
    }
    pub fn clear_impact(&mut self) {
        self.maintenance = Default::default();
    }
    pub fn clear_transfer(&mut self) {
        self.relocate = Default::default();
    }
    pub(super) fn draft_changed(&mut self, edited: bool) {
        if edited && !self.edited {
            self.invalidate_check();
        }
        self.edited = edited;
    }
    pub fn invalidate_check(&mut self) {
        self.check.invalidate_report();
        self.repeat.invalidate();
    }
    pub fn receive_series(&mut self, report: series::Report) -> bool {
        self.repeat.receive(report)
    }
    pub fn receive_check(&mut self, r: preflight::Report) -> bool {
        self.check.receive(r)
    }
    pub(super) fn refresh(&self, room: i64) -> Action {
        match self
            .calendar
            .as_ref()
            .filter(|c| c.room == room)
            .and_then(|c| c.page)
        {
            None | Some(SchedulePage::Home) => Action::Calendar { room },
            Some(page) => Action::BrowseCalendar { room, page },
        }
    }
    pub fn ack(&mut self) {
        self.timing.close();
        self.check.clear();
        self.repeat = Default::default();
        self.request = None;
        self.stop = None;
    }
    pub fn apply(&mut self, data: Calendar) {
        if self.calendar.as_ref().is_some_and(|c| c.room != data.room) {
            self.history = None;
            self.answers = Default::default();
            self.observations.clear();
            self.last_series = None;
            self.timing = Default::default();
            self.repeat = Default::default();
        }
        self.stop = None;
        self.timing.reconcile(&data);
        self.preview.reconcile(&data.shows);
        self.relocate.reconcile(&data.shows);
        self.maintenance.reconcile(&data);
        if self
            .calendar
            .as_ref()
            .is_none_or(|c| c.room != data.room || c.capacity != data.capacity)
        {
            self.invalidate_check();
            self.capacity = data.capacity;
        }
        if !data.routes.iter().any(|r| Some(r.id) == self.route) {
            self.route = data
                .routes
                .iter()
                .find(|r| r.online)
                .or(data.routes.first())
                .map(|r| r.id);
        }
        self.calendar = Some(data);
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        room: &Room,
        role: Role,
        status: &mut String,
        base: &str,
        token: &str,
    ) -> Option<Action> {
        let mut action = None;
        ui.separator();
        if ui.button("查看或刷新开停播排期").clicked() {
            action = Some(self.refresh(room.id));
        }
        let Some(cal) = self.calendar.as_ref().filter(|c| c.room == room.id) else {
            return action;
        };
        if let Some(op) = self.timing.browse(ui, cal, status) {
            action = Some(op);
        }
        ui.label(format!("团队并发上限 {} 场", cal.capacity));
        if let Some(receipt) = self.last_series.as_ref().filter(|r| r.room == room.id) {
            repeat::receipt(ui, receipt, cal);
        }
        if role != Role::Admin {
            self.maintenance = Default::default();
        }
        ui.collapsing("播出节点与维护", |ui| {
            if role == Role::Admin
                && let Some(op) = self.maintenance.show(ui, cal)
            {
                action = Some(op);
            }
            if let Some(choice) = super::nodes::show(ui, &cal.nodes, room.id, role) {
                self.maintenance.begin(&choice);
                action = Some(choice);
            }
        });
        if role == Role::Admin {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.capacity).range(1..=128));
                if ui
                    .add_enabled(
                        self.capacity != cal.capacity,
                        egui::Button::new("保存并发上限"),
                    )
                    .clicked()
                {
                    action = Some(Action::SetCapacity {
                        room: room.id,
                        limit: self.capacity,
                    });
                }
            });
        }
        if role != Role::Viewer {
            if self.edited {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "本机有未提交的团队草稿。请先保存团队草稿或重新载入房间，再检查或提交新排期。",
                );
            } else if cal.routes.is_empty() {
                ui.label("此房间尚未配置执行端。请在播出工作站载入该房间的推流配置。");
            } else {
                egui::ComboBox::from_id_salt(("playout-route", room.id))
                    .selected_text(
                        cal.routes
                            .iter()
                            .find(|r| Some(r.id) == self.route)
                            .map(|r| r.name.as_str())
                            .unwrap_or("选择线路"),
                    )
                    .show_ui(ui, |ui| {
                        for r in &cal.routes {
                            ui.selectable_value(
                                &mut self.route,
                                Some(r.id),
                                format!(
                                    "{} · #{} · {}",
                                    r.name,
                                    r.id,
                                    if r.online { "在线" } else { "离线" }
                                ),
                            );
                        }
                    });
                let mut valid_scene = true;
                if room.scene.is_none()
                    && room.asset.is_none()
                    && cal
                        .routes
                        .iter()
                        .any(|r| Some(r.id) == self.route && r.needs_source)
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "该线路没有默认角色，请先选择主场景或团队角色。",
                    );
                    valid_scene = false;
                }
                if let Some(v) = &room.scene {
                    ui.strong(format!(
                        "主场景「{}」· 备用 {}",
                        v.name,
                        room.backup
                            .as_ref()
                            .map_or("默认暂停画面", |b| b.name.as_str())
                    ));
                    ui.monospace(&v.digest);
                    if v.host.is_none() {
                        ui.weak("普通场景只播素材与画面，房间开场词与角色节目单不播出。");
                    }
                    if let Some(route) = cal.routes.iter().find(|r| Some(r.id) == self.route) {
                        if v.needs_capture {
                            let online = cal
                                .nodes
                                .iter()
                                .filter(|n| {
                                    n.route == route.id
                                        && !n.draining
                                        && n.bound_scenes.contains(&v.digest)
                                })
                                .map(|n| n.name.as_str())
                                .collect::<Vec<_>>();
                            if online.is_empty() {
                                valid_scene = false;
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    "这条线路没有为本场景授权采集的在线节点。请在节点绑定后刷新。",
                                );
                            } else {
                                ui.label(format!(
                                    "已绑定节点 {} · 开播先送静音备用，在中控确认恢复主场景",
                                    online.join("、")
                                ));
                            }
                        }
                        if !route.scene_ready {
                            valid_scene = false;
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "所选线路没有支持场景的在线执行端。",
                            );
                        }
                        let asset = room
                            .asset
                            .as_ref()
                            .map(|a| &a.digest)
                            .or(route.actor_digest.as_ref());
                        if v.host.as_ref().is_some_and(|host| Some(host) != asset) {
                            valid_scene = false;
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "请先匹配场景中使用的角色版本。",
                            );
                        }
                    }
                }
                ui.checkbox(&mut self.immediate, "立即开播");
                if !self.immediate {
                    ui.label("本机开播时间（年-月-日 时:分:秒）");
                    ui.text_edit_singleline(&mut self.start);
                }
                ui.horizontal(|ui| {
                    ui.label("直播时长");
                    ui.add(
                        egui::DragValue::new(&mut self.minutes)
                            .range(1..=10080)
                            .suffix(" 分钟"),
                    );
                });
                if let Some(route) = self.route {
                    let start = if self.immediate {
                        Some(0)
                    } else {
                        NaiveDateTime::parse_from_str(self.start.trim(), "%Y-%m-%d %H:%M:%S")
                            .ok()
                            .and_then(|v| Local.from_local_datetime(&v).single())
                            .map(|v| v.timestamp())
                    };
                    let window = start.map(|s| check::window(room, route, s, self.minutes));
                    let presenter = room.scene.as_ref().map_or_else(
                        || {
                            room.asset.is_some()
                                || cal.routes.iter().any(|r| r.id == route && !r.needs_source)
                        },
                        |scene| scene.host.is_some(),
                    );
                    let settings = self.check.settings(ui, window.clone(), presenter);
                    if self.repeat.options(ui, self.immediate) {
                        self.check.invalidate_report();
                        if let Some(op) = self.repeat.show(
                            ui,
                            settings,
                            self.check.preferred_model().is_some(),
                            valid_scene,
                            status,
                        ) {
                            action = Some(op);
                        }
                    } else {
                        if let Some(op) = self.check.show(ui, settings, status) {
                            action = Some(op);
                        }
                        if ui
                            .add_enabled(
                                valid_scene,
                                egui::Button::new(format!(
                                    "提交已保存版本 {} 的播出排期",
                                    room.revision
                                )),
                            )
                            .clicked()
                        {
                            if let Some(mut w) = window {
                                let preferred_model = self.check.preferred_model();
                                w.model = preferred_model.clone().unwrap_or_default();
                                if self.request.as_ref().is_none_or(|b| !w.matches(b)) {
                                    self.request =
                                        crate::production::nonce().ok().map(|request_id| Booking {
                                            preferred_model,
                                            room: w.room,
                                            revision: w.revision,
                                            route: w.route,
                                            start: w.start,
                                            duration_secs: w.duration_secs,
                                            request_id,
                                        });
                                }
                                if let Some(b) = &self.request {
                                    action = Some(Action::Book { booking: b.clone() });
                                } else {
                                    *status = "无法生成排期编号".into();
                                }
                            } else {
                                *status =
                                    "请输入有效且唯一的本机时间，夏令时重复的时刻请改选其他时间"
                                        .into();
                            }
                        }
                    }
                }
            }
        }
        for s in &cal.shows {
            ui.group(|ui| {
                if s.state == "sending"
                    && let Some(route) = cal.routes.iter().find(|r| r.id == s.route)
                {
                    self.preview.show(ui, s, &route.canvases, base, token);
                }
                if let Some(digest) = &s.scene_digest {
                    ui.label(format!("冻结场景 · {digest}"));
                    if let Some(b) = &s.backup_digest {
                        ui.weak(format!("静音备用 · {b}"));
                    }
                    match self.console.scene_mode(s).or(s.scene_output.as_deref()) {
                        Some("pending") => {
                            ui.weak("节点正在切换画面");
                        }
                        Some("backup") => {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "本次执行使用静音备用场景",
                            );
                        }
                        Some("slate") => {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "本次执行使用默认暂停画面",
                            );
                        }
                        Some("primary") => {
                            ui.weak("本次执行使用主场景");
                        }
                        _ => {}
                    }
                }
                if let Some(tag) = &s.preferred_model {
                    ui.label(format!("计划优先模型 · {tag}"));
                    if let Some(decision) = s.model_dispatch {
                        ui.weak(format!("第 {} 代 · {}", s.attempts, decision.label()));
                    }
                    if let Some(state) = s.model_state {
                        ui.label(format!("当前执行端 · {}", check::model_state(state)));
                    }
                }
                if let Some(digest) = &s.asset_digest {
                    ui.label(format!("冻结角色摘要：{digest}"));
                }
                if role != Role::Viewer
                    && s.state == "sending"
                    && let Some(command) = self.console.show(ui, s, status)
                {
                    action = Some(command);
                }
                if s.attempts > 1 && s.state == "sending" {
                    ui.strong(format!("已接管 · 第 {} 代执行进程", s.attempts));
                }
                if let Some(voice) = &s.required_voice
                    && s.state == "queued"
                {
                    let ready = cal
                        .nodes
                        .iter()
                        .filter(|n| n.route == s.route && !n.workers.is_empty() && !n.draining)
                        .any(|n| n.hardware.voices.iter().flatten().any(|v| &v.id == voice));
                    if !ready {
                        ui.label("等待具备本场指定音色的播出节点");
                    }
                }
                if ui.button("告警复盘").clicked() {
                    self.alert_review = Some((s.room, s.id));
                }
                if s.attempts > 0
                    && ui
                        .button(format!("查看执行记录（{} 次）", s.attempts))
                        .clicked()
                {
                    action = Some(Action::Runs { id: s.id });
                }
                if let Some((id, runs)) = &self.history
                    && *id == s.id
                {
                    self.export.show(ui, base, token, s.id);
                    for o in &self.observations {
                        ui.label(format!(
                            "第 {} 代 · {}",
                            o.generation,
                            crate::viewing::summary(o)
                        ));
                        if let Some(hash) = &o.check.evidence_sha256 {
                            ui.monospace(hash);
                        }
                    }
                    for r in runs {
                        ui.label(format!(
                            "第 {} 次 · {} · {} · {} · {}",
                            r.generation,
                            r.node_name.as_deref().unwrap_or("未记录节点名"),
                            r.runner,
                            local_time(r.began),
                            r.reason.as_deref().unwrap_or("执行中")
                        ));
                        if let Some(request) = self.answers.show(ui, s.id, r.generation) {
                            action = Some(request);
                        }
                        for t in &r.transfers {
                            relocate::receipt(ui, t);
                            ui.weak(format!("申请时间 {}", local_time(t.requested_ms / 1000)));
                        }
                        if let Some(dispatch) = r.model_dispatch {
                            ui.weak(dispatch.label());
                        }
                        if let Some(ms) = r.lease_wait_ms {
                            ui.weak(format!("最后续约至确认失联 {:.2} 秒", ms as f64 / 1000.));
                        }
                        if let Some(recovery) = &r.recovery {
                            super::recovery::show(ui, r.generation, recovery);
                        }
                        if let Some(ms) = r.restart_ms {
                            ui.weak(format!(
                                "上一代确认失联至本代首次上报发送 {:.2} 秒 · 观看端需另行核验",
                                ms as f64 / 1000.
                            ));
                        }
                        ui.push_id(("process", s.id, r.generation), |ui| {
                            super::quality::summary(ui, r.output_quality.as_ref());
                            crate::resources::history(ui, &r.resources)
                        });
                        for event in &r.scene_changes {
                            let mode = match event.output.as_str() {
                                "primary" => "主场景",
                                "backup" => "静音备用场景",
                                _ => "静音暂停画面",
                            };
                            ui.weak(format!(
                                "  #{} · 版本 {} · {:.2} 秒切至{} · 节点处理 {} ms",
                                event.receipt,
                                event.revision,
                                event.sample_48k as f64 / 48000.,
                                mode,
                                event.elapsed_ms
                            ));
                        }
                    }
                }
                ui.label(format!(
                    "#{} · {} · 版本 {} · {}",
                    s.id,
                    s.title,
                    s.revision,
                    state(&s.state)
                ));
                ui.label(format!(
                    "{} 至 {}",
                    local_time(s.starts),
                    local_time(s.ends)
                ));
                if role != Role::Viewer {
                    ui.push_id(("check-booking", s.id), |ui| {
                        self.booked.row(ui, s, base, token)
                    });
                }
                if let Some(op) = self.timing.row(ui, s, role) {
                    action = Some(op);
                }
                if let Some(op) = self.relocate.show(ui, s, role, status) {
                    action = Some(op);
                }
                if role != Role::Viewer
                    && matches!(s.state.as_str(), "queued" | "starting" | "sending")
                {
                    let expected = if s.state == "queued" && s.attempts == 0 {
                        s.time_revision
                    } else {
                        None
                    };
                    if self.timing.editing(s.id) {
                        self.stop = None;
                    } else if self.stop == Some((s.id, expected)) {
                        if ui.button("确认取消排期或停止播出").clicked() {
                            action = Some(Action::StopBooking { id: s.id, expected });
                        }
                        if ui.button("返回").clicked() {
                            self.stop = None;
                        }
                    } else if ui
                        .button(if s.state == "queued" {
                            "取消排期"
                        } else {
                            "停止本场"
                        })
                        .clicked()
                    {
                        self.timing.close();
                        self.stop = Some((s.id, expected));
                    }
                }
            });
        }
        action
    }
}
