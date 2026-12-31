//! An advisory snapshot. Nothing in this panel can drain a node,
//! issue a transfer or supply an acknowledgement on behalf of a worker.
mod continuity;
mod coverage;
use super::{check, local_time};
use eframe::egui;
use orange_program::team::{
    Action, Calendar, SchedulePage,
    maintenance::{Entry, Report, State},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Panel {
    pending: Option<(i64, i64, i64, Instant)>,
    current: Option<(Report, Instant)>,
    reveal: bool,
    overlaps: coverage::View,
    continuity: continuity::View,
}

fn matches_calendar(report: &Report, calendar: &Calendar) -> bool {
    report.room == calendar.room
        && calendar.nodes.iter().any(|n| {
            n.node == report.node && n.revision == report.revision && n.draining == report.draining
        })
}

impl Panel {
    pub(super) fn begin(&mut self, op: &Action) {
        *self = Self::default();
        if let Action::NodeImpact {
            room,
            node,
            revision,
        } = *op
        {
            self.pending = Some((room, node, revision, Instant::now()));
        }
    }

    pub(super) fn receive(&mut self, report: Report, calendar: Option<&Calendar>) -> bool {
        let Some((room, node, revision, started)) = self.pending.take() else {
            return false;
        };
        if (room, node, revision) != (report.room, report.node, report.revision)
            || !calendar.is_some_and(|c| matches_calendar(&report, c))
        {
            return false;
        }
        self.current = Some((report, started));
        self.reveal = true;
        true
    }

    pub(super) fn reconcile(&mut self, c: &Calendar) {
        if self
            .current
            .as_ref()
            .is_some_and(|(r, _)| !matches_calendar(r, c))
        {
            *self = Self::default();
        }
    }

    #[cfg(test)]
    pub(super) fn expire(&mut self) {
        self.current.as_mut().unwrap().1 -= Duration::from_secs(16);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, cal: &Calendar) -> Option<Action> {
        let (report, started) = self.current.as_ref()?;
        let node = cal.nodes.iter().find(|n| n.node == report.node)?;
        let mut choice = None;
        let mut close = false;
        let elapsed = started.elapsed();
        let ttl = Duration::from_secs(15);
        let stale = elapsed >= ttl;
        if !stale {
            ui.ctx().request_repaint_after(ttl - elapsed);
        }
        let response = ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("维护影响 · {}", node.name));
                if ui.button("刷新维护检查").clicked() {
                    choice = Some(Action::NodeImpact {
                        room: report.room,
                        node: report.node,
                        revision: report.revision,
                    });
                }
                close = ui.button("收起检查结果").clicked();
            });
            let policy = if report.draining {
                "已停止接新任务"
            } else {
                "未启用排空"
            };
            ui.weak(format!(
                "本团队全部关联房间 · {} · {policy}",
                local_time(report.checked_at)
            ));
            ui.label(format!(
                "当前相关 {} 场 · 未来 24 小时及待恢复 {} 场",
                report.active_total, report.queued_total
            ));
            if report.truncated() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "结果不完整。当前和待播各列出前 {} 场，建议仅覆盖已列场次。",
                        orange_program::team::maintenance::PER_GROUP
                    ),
                );
            }
            if stale {
                ui.colored_label(ui.visuals().warn_fg_color, "快照已过期，请刷新维护检查。");
            }
            ui.weak("排空只停止本团队在此节点接新任务。在播场次需要单独迁移。");
            ui.weak("建议按每个备用节点一场分配，不预留名额。待播只检查现在可用的执行端。");
            if report.entries.is_empty() {
                ui.label("当前范围内没有关联场次。");
            }
            let eligible = report
                .entries
                .iter()
                .filter(|e| e.state == State::Sending)
                .count();
            let assigned = report
                .entries
                .iter()
                .filter(|e| e.suggestion.is_some())
                .count();
            if eligible > 0 && !stale {
                ui.strong(format!("独立备用节点建议 · {assigned}/{eligible} 场"));
            }
            let fresh = !stale && !report.truncated() && !report.entries.is_empty();
            let whole = fresh && self.continuity.show(ui, report);
            let selected = if !fresh || whole {
                None
            } else {
                self.overlaps.show(ui, report)
            };
            egui::ScrollArea::vertical()
                .id_salt((
                    "maintenance",
                    node.node,
                    selected.map(|gap| gap.starts),
                    whole,
                    self.continuity.filter,
                ))
                .max_height(310.)
                .show(ui, |ui| {
                    for entry in &report.entries {
                        if (whole && !self.continuity.includes(report, entry))
                            || selected.is_some_and(|gap| !gap.involved.contains(&entry.show))
                        {
                            continue;
                        }
                        ui.push_id(entry.show, |ui| {
                            ui.separator();
                            if row(ui, entry, cal.room, stale || whole) {
                                choice = Some(Action::BrowseCalendar {
                                    room: entry.room,
                                    page: SchedulePage::Exact { id: entry.show },
                                });
                            }
                            if whole {
                                continuity::describe(ui, report, entry);
                            }
                        });
                    }
                });
            ui.weak("其他房间请按编号打开排期。迁移前需在原场次重新检查可迁移节点并确认。");
        });
        if std::mem::take(&mut self.reveal) {
            response.response.scroll_to_me(Some(egui::Align::Min));
        }
        if close {
            *self = Self::default();
        }
        if let Some(op @ Action::NodeImpact { .. }) = &choice {
            self.begin(op);
        }
        choice
    }
}
fn row(ui: &mut egui::Ui, entry: &Entry, room: i64, hide_live_plan: bool) -> bool {
    let selected = ui
        .horizontal_wrapped(|ui| {
            ui.label(format!(
                "房间 #{} · 线路 #{} · 场次 #{} · {}",
                entry.room,
                entry.route,
                entry.show,
                label(entry.state)
            ));
            entry.room == room && ui.button("定位本场").clicked()
        })
        .inner;
    ui.weak(format!(
        "{} 至 {} · 已执行 {} 代",
        local_time(entry.starts),
        local_time(entry.ends),
        entry.generation
    ));
    if !hide_live_plan && entry.state.checks_workers() {
        describe(ui, entry);
    }
    selected
}

fn label(state: State) -> &'static str {
    match state {
        State::Sending => "发送中",
        State::Starting => "启动中，等待发送后检查",
        State::Stopping => "即将结束或正在停止",
        State::Unreachable => "节点失联，先核对接管进度",
        State::Unsupported => "当前执行端不支持计划迁移",
        State::Leaving => "正在迁出，先核对迁移结果",
        State::Incoming => "正在迁入，维护前核对交接",
        State::Recovery => "等待接管",
        State::Upcoming => "待开播",
    }
}

fn describe(ui: &mut egui::Ui, e: &Entry) {
    if e.alternatives == 0 {
        let mut reasons: Vec<_> = e.obstacles.iter().copied().map(check::reason).collect();
        if e.old_worker {
            reasons.push("不支持计划迁移");
        }
        if e.pending_target {
            reasons.push("已有迁入请求");
        }
        if reasons.is_empty() {
            reasons.push("没有其他已注册节点");
        }
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("暂无可用替代节点 · {}", reasons.join("、")),
        );
        return;
    }
    let mut text = format!("当前可选 {} 个节点", e.alternatives);
    if let Some(n) = e.with_model {
        text.push_str(&format!(" · {n} 个报告了优先模型"));
    }
    ui.label(text);
    if let Some(target) = &e.suggestion {
        ui.strong(format!("建议核对 {} · 节点 #{}", target.name, target.node));
        if e.with_model.is_some() && !target.with_model {
            ui.weak("此节点未确认优先模型。");
        }
    } else if e.state == State::Sending {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "与其他场次共用候选节点，请核对容量或分批迁移。",
        );
    }
}
