//! An explicit, per-connection opt-in. Scheduling runs in the normal
//! desktop poll, independently of which chat tab is expanded.
use super::{Check, Duration, Instant, Report, State, egui};
use std::collections::VecDeque;
#[cfg(test)]
mod tests;

const HISTORY: usize = 8;
#[derive(Default)]
pub(super) struct Watch {
    minutes: u8,
    due: Option<Instant>,
    previous: Option<State>,
    failures: u8,
    changes: VecDeque<(Instant, Report)>,
    notice: Option<&'static str>,
}

impl Watch {
    fn interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.minutes.max(1)) * 60)
    }

    pub(super) fn disconnected(&mut self) {
        let was_active = self.due.is_some() || self.notice.is_some();
        *self = Self::default();
        if was_active {
            self.notice = Some("连接已变化或发送进度过期，巡检已停止。请核对后重新开启。");
        }
    }

    pub(super) fn due(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| due <= now)
    }

    pub(super) fn observed(&mut self, at: Instant, report: Report) {
        if self.due.is_none() {
            return;
        }
        if self.changes.front().is_none_or(|(_, last)| {
            *last != report && !matches!((last, report), (Report::Limited(_), Report::Limited(_)))
        }) {
            self.changes.truncate(HISTORY - 1);
            self.changes.push_front((at, report));
        }
        let mut delay = self.interval();
        match report {
            Report::Broadcast(state) => {
                let previous = self.previous.replace(state);
                if state == State::Ended {
                    self.notice = Some("平台显示已结束，巡检已停止。请核对观看端和本机输出。");
                    self.due = None;
                } else if state == State::Live {
                    if previous.is_some_and(|s| s != State::Live) || self.failures != 0 {
                        self.notice = Some("巡检曾收到直播中状态，请在播放器核对本场画面和声音。");
                    }
                } else if previous == Some(State::Live) {
                    self.notice = Some("平台不再显示直播中，请检查平台后台和观看端。");
                } else if self.failures != 0 || previous.is_none() && state == State::Inactive {
                    self.notice = Some("平台未显示直播中，请核对所选视频或频道。");
                }
                self.failures = 0;
            }
            Report::Unavailable | Report::Limited(_) => {
                self.failures = self.failures.saturating_add(1);
                if matches!(report, Report::Limited(_)) {
                    self.notice = Some("平台限制查询，巡检已延后。当前开播状态未知。");
                } else {
                    self.notice = Some("平台查询暂时失败，当前开播状态未知。");
                    delay = (delay * 2u32.pow(u32::from(self.failures.min(4))))
                        .min(Duration::from_secs(900));
                }
            }
            Report::Authorization | Report::WrongChannel => {
                self.notice = Some("授权或频道校验失败，巡检已停止。请重新核对评论连接。");
                self.due = None;
                return;
            }
        }
        if self.due.is_some() {
            self.due = Some(at + delay);
        }
    }
}

impl Check {
    pub(in crate::production::chat) fn watching(&self) -> bool {
        self.watch.due.is_some()
    }

    pub(in crate::production::chat) fn has_summary(&self) -> bool {
        self.watching() || self.watch.notice.is_some()
    }

    fn start_watch(&mut self, link: i64, now: Instant) {
        if self.link != Some(link) || self.pending.is_some() || self.watching() {
            return;
        }
        let previous = match self.current() {
            Some(Report::Broadcast(s)) => Some(s),
            _ => None,
        };
        self.watch = Watch {
            minutes: self.watch.minutes.max(1),
            due: Some(now),
            previous,
            ..Default::default()
        };
        self.tick_at(Some(link), now);
    }

    fn stop_watch(&mut self) {
        self.discard_pending();
        self.watch = Watch {
            minutes: self.watch.minutes,
            ..Default::default()
        };
    }

    pub(in crate::production::chat) fn summary(&mut self, ui: &mut egui::Ui, title: &str) {
        if !self.has_summary() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(title);
            if self.watching() {
                let label = if self.pending.is_some() {
                    "正在巡检…"
                } else {
                    self.current()
                        .map(Report::label)
                        .unwrap_or("暂无近期平台状态")
                };
                ui.label(label);
                if ui.small_button("停止巡检").clicked() {
                    self.stop_watch();
                }
            }
            if let Some(text) = self.watch.notice {
                ui.colored_label(ui.visuals().warn_fg_color, text);
                if ui.small_button("知道了").clicked() {
                    self.watch.notice = None;
                }
            }
        });
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    pub(super) fn watch_controls(&mut self, ui: &mut egui::Ui, link: Option<i64>) {
        if let Some(due) = self.watch.due {
            let wait = self
                .next
                .unwrap_or(due)
                .max(due)
                .saturating_duration_since(Instant::now())
                .as_secs();
            ui.horizontal_wrapped(|ui| {
                if self.pending.is_some() {
                    ui.weak("正在巡检平台状态");
                } else {
                    ui.weak(format!(
                        "每 {} 分钟巡检 · 约 {wait} 秒后再查",
                        self.watch.minutes
                    ));
                }
                if ui.button("关闭自动巡检").clicked() {
                    self.stop_watch();
                }
            });
        } else {
            self.watch.minutes = self.watch.minutes.max(1);
            ui.horizontal_wrapped(|ui| {
                ui.label("巡检间隔");
                for minutes in [1, 3, 5] {
                    ui.selectable_value(
                        &mut self.watch.minutes,
                        minutes,
                        format!("{minutes} 分钟"),
                    );
                }
                if ui
                    .add_enabled(
                        link.is_some() && self.pending.is_none(),
                        egui::Button::new("开始巡检"),
                    )
                    .clicked()
                    && let Some(id) = link
                {
                    self.start_watch(id, Instant::now());
                }
            });
            ui.weak("仅当前目标，收起评论后继续查询并消耗接口配额。断开或更换连接后停止。");
        }
        if !self.watch.changes.is_empty() {
            ui.collapsing("最近巡检状态变化", |ui| {
                for (at, value) in &self.watch.changes {
                    ui.weak(format!(
                        "{} 秒前 · {}",
                        at.elapsed().as_secs(),
                        value.label()
                    ));
                }
            });
        }
    }
}
