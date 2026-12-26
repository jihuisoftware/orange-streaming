//! Shared by the local room and independent studio. All edits are scoped to
//! one session and the worker's last timer revision, not to the planner.
use eframe::egui;
use orange_program::end_timer::{Change, Edit, MAX_HOURS, MAX_SECONDS, Status, duration};
use std::time::Duration;

struct Review {
    session: String,
    edit: Edit,
}

pub(crate) struct Panel {
    enabled: bool,
    seconds: u32,
    review: Option<Review>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 3600,
            review: None,
        }
    }
}

pub(super) fn status(snapshot: &serde_json::Value) -> Option<Status> {
    serde_json::from_value(snapshot.get("end_timer")?.clone()).ok()
}

fn remaining(status: Status, age: Duration) -> Option<u32> {
    let ms = status.remaining_ms?;
    Some(
        ms.saturating_sub(age.as_millis() as u64)
            .div_ceil(1000)
            .min(MAX_SECONDS.into()) as u32,
    )
}

pub(crate) fn countdown(ui: &mut egui::Ui, status: Status, age: Duration) {
    if let Some(seconds) = remaining(status, age) {
        let text = if seconds == 0 {
            "定时结束 · 等待收尾确认".into()
        } else {
            format!("距本场结束 {}", duration(seconds))
        };
        let color = if seconds <= 60 {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().strong_text_color()
        };
        ui.colored_label(color, text)
            .on_hover_text("按媒体进程最近一次状态估算。到时将停止本场全部推流和录像。");
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
}

impl Panel {
    pub(crate) fn seconds(&self) -> Option<u32> {
        self.enabled.then_some(self.seconds)
    }
    pub(crate) fn clear_review(&mut self) {
        self.review = None;
    }
    #[cfg(test)]
    pub(crate) fn arm(&mut self, seconds: u32) {
        self.seconds = seconds;
        self.enabled = true;
    }
    fn input(&mut self, ui: &mut egui::Ui) {
        let mut h = self.seconds / 3600;
        let mut m = self.seconds / 60 % 60;
        let mut s = self.seconds % 60;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut h)
                    .range(0..=MAX_HOURS)
                    .suffix(" 时"),
            );
            ui.add(egui::DragValue::new(&mut m).range(0..=59).suffix(" 分"));
            ui.add(egui::DragValue::new(&mut s).range(0..=59).suffix(" 秒"));
            for (label, minutes) in [("30 分钟", 30), ("1 小时", 60), ("4 小时", 240)] {
                if ui.button(label).clicked() {
                    h = minutes / 60;
                    m = minutes % 60;
                    s = 0;
                }
            }
        });
        self.seconds = h * 3600 + m * 60 + s;
        if self.seconds == 0 {
            ui.colored_label(ui.visuals().warn_fg_color, "请设置至少 1 秒。");
        }
    }
    pub(crate) fn setup(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.enabled, "本场定时结束");
        if self.enabled {
            self.input(ui);
            ui.weak("媒体进程就绪后开始计时。等待上游、先录后推和暂停录像都计时。到时停止全部推流、接流和录像，后台继续执行。");
        }
    }
    fn confirm(&mut self, session: &str, status: Status) -> Option<Edit> {
        let review = self.review.take()?;
        if review.session != session
            || review.edit.expected != status.revision
            || status.remaining_ms == Some(0)
        {
            return None;
        }
        Some(review.edit)
    }

    pub(crate) fn live(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        status: Status,
        age: Duration,
        enabled: bool,
    ) -> Option<Edit> {
        if age > Duration::from_secs(3) {
            self.review = None;
            if status.remaining_ms.is_some() {
                ui.weak("定时结束 · 等待更新");
            }
            return None;
        }
        countdown(ui, status, age);
        if remaining(status, age) == Some(0)
            || self
                .review
                .as_ref()
                .is_some_and(|r| r.session != session || r.edit.expected != status.revision)
        {
            self.review = None;
        }
        if remaining(status, age) == Some(0) {
            return None;
        }
        let mut submit = None;
        let shown = egui::CollapsingHeader::new("调整本场定时结束")
            .id_salt(("end-timer", session))
            .show(ui, |ui| {
                ui.weak("从媒体进程收到确认时重新计时。到时停止本场全部输出，转入后台后仍然有效。");
                if let Some(review) = &self.review {
                    let (msg, label) = match review.edit.change {
                        Change::Arm { seconds } => (
                            format!("从确认起 {} 后停止全部输出？", duration(seconds)),
                            "确认倒计时",
                        ),
                        Change::Cancel => ("取消原倒计时，继续当前输出？".into(), "确认取消定时"),
                    };
                    ui.strong(msg);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            submit = self.confirm(session, status);
                        }
                        if ui.button("返回").clicked() {
                            self.review = None;
                        }
                    });
                } else {
                    self.input(ui);
                    ui.horizontal_wrapped(|ui| {
                        let label = if status.remaining_ms.is_some() {
                            "重新计时"
                        } else {
                            "设置倒计时"
                        };
                        let change = if ui
                            .add_enabled(enabled && self.seconds > 0, egui::Button::new(label))
                            .clicked()
                        {
                            Some(Change::Arm {
                                seconds: self.seconds,
                            })
                        } else if status.remaining_ms.is_some()
                            && ui
                                .add_enabled(enabled, egui::Button::new("取消定时"))
                                .clicked()
                        {
                            Some(Change::Cancel)
                        } else {
                            None
                        };
                        if let Some(change) = change {
                            self.review = Some(Review {
                                session: session.to_owned(),
                                edit: Edit {
                                    expected: status.revision,
                                    change,
                                },
                            });
                        }
                    });
                }
            });
        if shown.body_returned.is_none() {
            self.review = None;
        }
        submit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_confirmation_and_elapsed_estimates_do_not_issue_edits() {
        let review = || {
            Some(Review {
                session: "live".into(),
                edit: Edit {
                    expected: 3,
                    change: Change::Cancel,
                },
            })
        };
        let mut timers = Panel {
            review: review(),
            ..Default::default()
        };
        let live = Status {
            revision: 3,
            remaining_ms: Some(1020),
        };
        assert_eq!(remaining(live, Duration::from_millis(19)), Some(2));
        assert_eq!(remaining(live, Duration::from_millis(20)), Some(1));
        assert_eq!(remaining(live, Duration::from_millis(1020)), Some(0));
        assert!(timers.confirm("other", live).is_none());
        timers.review = review();
        assert!(
            timers
                .confirm(
                    "live",
                    Status {
                        revision: 4,
                        ..live
                    }
                )
                .is_none()
        );
        timers.review = review();
        assert!(
            timers
                .confirm(
                    "live",
                    Status {
                        remaining_ms: Some(0),
                        ..live
                    }
                )
                .is_none()
        );
        timers.review = review();
        assert_eq!(timers.confirm("live", live).unwrap().change, Change::Cancel);
        assert!(timers.confirm("live", live).is_none());
    }
}
