//! A point-in-time check stays separate from the actual booking command.
use super::{egui, local_time};
use orange_program::team::{
    Action, Room,
    preflight::{Issue, ModelState, Obstacle, Report, Request, valid_model},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Panel {
    model: String,
    preference: Option<Request>,
    waiting: Option<(Request, Instant)>,
    result: Option<(Report, Instant)>,
}

pub(super) fn window(room: &Room, route: i64, start: i64, minutes: u32) -> Request {
    Request {
        room: room.id,
        revision: room.revision,
        route,
        start,
        duration_secs: i64::from(minutes) * 60,
        model: String::new(),
    }
}

pub(super) fn issue(i: Issue) -> &'static str {
    match i {
        Issue::MissingSource => "线路没有默认角色，请先选择主场景或团队角色。",
        Issue::ActorMismatch => "主场景与已选角色版本不一致。",
        Issue::InvalidRundown => "节目单未填完整，请核对标题和台词。",
        Issue::NoSceneWorker => "没有支持场景协议的在线执行端。",
        Issue::NoCaptureGrant => "没有同一执行端同时具备本场景的采集授权和所需音色。",
        Issue::RoomConflict => "房间在这个时段已有排期。",
        Issue::TargetConflict => "至少一个推流目标在这个时段已被占用。",
        Issue::Capacity => "这个时段的团队并发已达上限。",
        Issue::Budget => "预计预留将超过预算，当前策略不允许提交。",
    }
}
pub(in crate::team) fn reason(o: Obstacle) -> &'static str {
    match o {
        Obstacle::Offline => "离线",
        Obstacle::Draining => "维护中",
        Obstacle::Full => "节点无空位",
        Obstacle::Occupied => "执行端正在播出",
        Obstacle::ActorVersion => "默认角色版本不匹配或未上报",
        Obstacle::Protocol => "场景协议不兼容",
        Obstacle::Capture => "未绑定所需采集设备",
        Obstacle::Voice => "缺少所需音色",
        Obstacle::VoiceUnknown => "音色清单未知",
    }
}
pub(crate) fn model_state(v: ModelState) -> &'static str {
    match v {
        ModelState::NotAdvertised => "未配置此模型检查",
        ModelState::Stale => "模型报告已过期",
        ModelState::Unavailable => "无法读取本机模型服务",
        ModelState::Missing => "未找到指定模型",
        ModelState::Present => "已找到指定模型",
    }
}

impl Panel {
    pub fn clear(&mut self) {
        self.invalidate_report();
        self.preference = None;
    }

    // A failed HTTP response may follow a successful transaction. Keep the
    // submitted preference intact so an unchanged retry reuses the nonce.
    pub fn invalidate_report(&mut self) {
        self.waiting = None;
        self.result = None;
    }
    pub fn preferred_model(&self) -> Option<String> {
        self.preference.as_ref().map(|r| r.model.clone())
    }
    pub fn receive(&mut self, report: Report) -> bool {
        let Some((expected, at)) = self.waiting.take() else {
            return false;
        };
        if report.request != expected {
            return false;
        }
        self.result = Some((report, at));
        true
    }

    fn reconcile(&mut self, request: Option<&Request>) {
        if self.preference.as_ref() != request {
            self.preference = None;
        }
        if self
            .waiting
            .as_ref()
            .is_some_and(|(r, _)| Some(r) != request)
            || self
                .result
                .as_ref()
                .is_some_and(|(r, _)| Some(&r.request) != request)
        {
            self.clear();
        }
    }

    pub fn settings(
        &mut self,
        ui: &mut egui::Ui,
        mut request: Option<Request>,
        presenter: bool,
    ) -> Option<Request> {
        ui.horizontal_wrapped(|ui| {
            ui.label("问答模型（可选）");
            ui.add(
                egui::TextEdit::singleline(&mut self.model)
                    .hint_text("完整本地标签，例如 demo:3b")
                    .char_limit(256),
            );
        });
        if let Some(r) = &mut request {
            r.model = self.model.trim().into();
        }
        self.reconcile(request.as_ref());
        if !presenter {
            self.preference = None;
        }
        if presenter
            && let Some(r) = request.as_ref()
            && valid_model(&r.model)
        {
            let mut prefer = self.preference.is_some();
            if ui
                .checkbox(&mut prefer, "本次优先由已安装该模型的执行端开播")
                .changed()
            {
                self.preference = prefer.then(|| r.clone());
            }
            if prefer {
                ui.weak(
                    "有匹配进程时，从计划开播时间起最多优先等待 3 秒。无匹配或故障接管时不等待。",
                );
            }
        }
        request
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        request: Option<Request>,
        status: &mut String,
    ) -> Option<Action> {
        let check = ui
            .button("检查排期条件")
            .on_hover_text("按已保存的房间版本检查，不创建排期或预留资源。");
        if check.clicked() {
            self.invalidate_report();
            let Some(r) = request else {
                *status = "请输入有效且唯一的本机开播时间".into();
                return None;
            };
            if !r.model.is_empty() && !valid_model(&r.model) {
                *status = "请填写不含空格的本地模型标签，或留空".into();
                return None;
            }
            self.waiting = Some((r.clone(), Instant::now()));
            return Some(Action::CheckBooking { check: r });
        }
        if let Some((report, time)) = &self.result {
            ui.group(|ui| show_report(ui, report, time.elapsed()));
        }
        None
    }
}

pub(super) fn show_report(ui: &mut egui::Ui, r: &Report, age: Duration) {
    let warning = ui.visuals().warn_fg_color;
    let stale = age >= Duration::from_secs(15);
    if stale {
        ui.colored_label(warning, "检查已超过 15 秒，请重新检查节点和占用情况。");
    } else {
        ui.ctx()
            .request_repaint_after(Duration::from_secs(15) - age);
    }
    ui.label(format!(
        "检查时间 {} · 已保存版本 {}",
        local_time(r.checked_at),
        r.request.revision
    ));
    ui.weak(format!(
        "{} 至 {} · {} 路输出",
        local_time(r.starts),
        local_time(r.ends),
        r.outputs
    ));
    if r.issues.is_empty() {
        ui.strong("检查时未发现排期冲突");
    }
    for problem in &r.issues {
        ui.colored_label(warning, issue(*problem));
    }
    ui.label(format!(
        "已有并发峰值 {} / {} 场 · 空闲且匹配的执行端 {} 个",
        r.peak,
        r.capacity,
        r.ready_workers()
    ));
    if r.ready_nodes() == 1 {
        ui.weak("匹配的执行端只分布在一个节点上。需要跨节点接管时，请再准备一个节点。");
    } else if r.ready_nodes() > 1 {
        ui.label(format!("匹配的执行端分布在 {} 个节点上", r.ready_nodes()));
    }
    if r.ready_workers() == 0 {
        ui.colored_label(
            warning,
            "当前未找到可立即执行主节目的进程。请核对下方节点。",
        );
    }
    if !r.request.model.is_empty() {
        if r.presenter {
            ui.label(format!(
                "其中已报告模型 {} 的执行端 {} 个",
                r.request.model,
                r.with_model()
            ));
            if r.with_model() == 0 {
                ui.colored_label(
                    warning,
                    "当前没有匹配的空闲执行端。开播时如仍无匹配，将按普通条件接单。",
                );
            }
            ui.weak("检查不会启动模型。仅填写标签不会改变分配顺序。");
        } else {
            ui.weak("普通场景不使用主持人和问答模型。");
        }
    }
    for (label, ok) in [
        ("主场景", r.primary_complete),
        ("备用场景", r.backup_complete),
        ("团队角色", r.actor_complete),
    ] {
        if let Some(complete) = ok {
            if complete {
                ui.label(format!("{label} · 存储长度检查通过"));
            } else {
                ui.colored_label(
                    warning,
                    format!("{label} · 数据包不完整，请检查团队素材库。"),
                );
            }
        }
    }
    let price = &r.estimate;
    ui.label(format!(
        "{}（UTC）已用及预留 {} 分 · 本次预计增加 {} 分",
        price.month, price.committed_fen, price.additional_fen
    ));
    if price.budget_fen > 0 {
        ui.label(format!("团队预算 {} 分", price.budget_fen));
        if price.over() && !price.deny_over_budget {
            ui.colored_label(warning, "预计超出预算，当前策略只提醒。");
        }
    }
    ui.collapsing("逐个核对执行端", |ui| {
        for (i, w) in r.workers.iter().enumerate() {
            let mut facts = w.obstacles.iter().copied().map(reason).collect::<Vec<_>>();
            if facts.is_empty() {
                facts.push("执行端条件匹配");
            }
            if let Some(m) = w.model {
                facts.push(model_state(m));
            }
            ui.label(format!("{}. {} · {}", i + 1, w.name, facts.join(" · ")));
        }
    });
    ui.weak("仅供本次核对，尚未锁定时段、节点或费用。提交时会重新检查排期。设备和素材仍需执行端在开播时验证。");
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Request {
        Request {
            room: 1,
            revision: 8,
            route: 4,
            start: 0,
            duration_secs: 1800,
            model: "fixture:3b".into(),
        }
    }
    #[test]
    fn changed_inputs_invalidate_even_a_response_in_flight() {
        let original = request();
        let mut panel = Panel::default();
        for changed in [
            Request {
                room: 2,
                ..request()
            },
            Request {
                revision: 9,
                ..request()
            },
            Request {
                route: 3,
                ..request()
            },
            Request {
                start: 9,
                ..request()
            },
            Request {
                duration_secs: 60,
                ..request()
            },
            Request {
                model: String::new(),
                ..request()
            },
        ] {
            panel.waiting = Some((original.clone(), Instant::now()));
            panel.reconcile(Some(&original));
            assert!(panel.waiting.is_some());
            panel.reconcile(Some(&changed));
            assert!(panel.waiting.is_none());
        }
    }
}
