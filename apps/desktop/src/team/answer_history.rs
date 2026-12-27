//! Request one bounded page from a specific schedule and playout generation.
//! A stale response must not replace another run's current page.
use crate::timecode::timestamp;
#[cfg(test)]
mod tests;
use chrono::{Local, TimeZone};
use eframe::egui;
use orange_program::team::{
    Action,
    answers::{Entry, Method, Page},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    show: i64,
    generation: i32,
    before: Option<i64>,
}
impl Request {
    fn action(self) -> Action {
        Action::AnswerHistory {
            id: self.show,
            generation: self.generation,
            before: self.before,
        }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    waiting: Option<Request>,
    page: Option<Page>,
    previous: Vec<Option<i64>>,
    incomplete: bool,
    copied: bool,
}
impl Panel {
    fn request(&mut self, request: Request) -> Action {
        self.waiting = Some(request);
        request.action()
    }
    pub(super) fn receive(&mut self, page: Page) -> bool {
        let key = Request {
            show: page.show,
            generation: page.generation,
            before: page.before,
        };
        if self.waiting != Some(key) || !page.valid() {
            return false;
        }
        if page.before.is_none() {
            self.previous.clear();
        } else if let Some(old) = &self.page {
            if old.show != page.show || old.generation != page.generation {
                return false;
            }
            if old.before != page.before {
                if self.previous.last() == Some(&page.before) {
                    self.previous.pop();
                } else if old.more && old.entries.last().map(|v| v.receipt) == page.before {
                    self.previous.push(old.before);
                } else {
                    return false;
                }
            }
        } else {
            return false;
        }
        self.waiting = None;
        self.page = Some(page);
        self.copied = false;
        true
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, show: i64, generation: i32) -> Option<Action> {
        let first = Request {
            show,
            generation,
            before: None,
        };
        ui.push_id(("answers", show, generation), |ui| self.controls(ui, first))
            .inner
    }

    fn controls(&mut self, ui: &mut egui::Ui, first: Request) -> Option<Action> {
        let Some(page) = self
            .page
            .as_ref()
            .filter(|p| p.show == first.show && p.generation == first.generation)
        else {
            return ui
                .small_button("查看选答记录")
                .clicked()
                .then(|| self.request(first));
        };
        let mut request = None;
        let mut close = false;
        let total = page.entries.len();
        let done = page.entries.iter().filter(|e| e.finished).count();
        let number = self.previous.len() + 1;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "选答记录 · 第 {number} 页 · 本页 {total} 条 · 节目端完成 {done} 条"
                ));
                if ui.small_button("刷新本页").clicked() {
                    request = Some(Request {
                        before: page.before,
                        ..first
                    });
                }
                close = ui.small_button("收起记录").clicked();
            });
            if total == 0 {
                ui.weak("本代次没有可查询的选答记录。旧版本已清除且无法关联的评论不会补录。");
                return;
            }
            ui.weak("按指令编号从新到旧排列。时间从本代次节目起点计算，完成回执需结合观看端核实。");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.previous.is_empty(), egui::Button::new("较新一页"))
                    .clicked()
                    && let Some(&before) = self.previous.last()
                {
                    request = Some(Request { before, ..first });
                }
                if ui
                    .add_enabled(page.more, egui::Button::new("较早一页"))
                    .clicked()
                {
                    request = Some(Request {
                        before: page.entries.last().map(|e| e.receipt),
                        ..first
                    });
                }
                ui.checkbox(&mut self.incomplete, "本页仅看未确认完成");
                if ui.small_button("复制整页脱敏记录").clicked() {
                    let doc = serde_json::json!({"schema":"orange.team-answers.v1","page":page});
                    if let Ok(text) = serde_json::to_string_pretty(&doc) {
                        ui.ctx().copy_text(text);
                        self.copied = true;
                    }
                }
                if self.copied {
                    ui.weak("已复制整页");
                }
            });
            egui::ScrollArea::vertical()
                .max_height(340.)
                .id_salt((page.before, self.incomplete))
                .show(ui, |ui| {
                    if self.incomplete && done == total {
                        ui.weak("本页全部确认完成");
                    }
                    for item in page
                        .entries
                        .iter()
                        .filter(|e| !self.incomplete || !e.finished)
                    {
                        ui.separator();
                        row(ui, item);
                    }
                });
        });
        if close {
            *self = Self::default();
            return None;
        }
        request.map(|key| self.request(key))
    }
}

fn row(ui: &mut egui::Ui, e: &Entry) {
    let method = match e.method {
        Method::Operator => "人工拟答",
        Method::Model => "模型拟答",
    };
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("指令 #{} · {method}", e.receipt));
        if let Some(n) = e.comment {
            ui.label(format!("评论 #{n}"));
        }
        if let Some(at) = e
            .selected_ms
            .and_then(|ms| Local.timestamp_millis_opt(ms).single())
        {
            ui.weak(at.format("%Y-%m-%d %H:%M:%S %:z").to_string());
        }
        if e.withdrawn {
            ui.colored_label(ui.visuals().warn_fg_color, "评论已撤回或来源已清除");
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{} #{} · 指令{}",
            if e.method == Method::Operator {
                "撰稿"
            } else {
                "选答"
            },
            e.selector,
            e.dispatch.label()
        ));
        if let Some(id) = e.draft {
            ui.label(format!("稿件 #{id}"));
        }
        if let (Some(id), Some(approved)) = (e.reviewer, e.approved) {
            ui.label(format!(
                "成员 #{id} {}",
                if approved { "批准" } else { "退回" }
            ));
        } else {
            ui.weak("无审核回执");
        }
    });
    ui.horizontal_wrapped(|ui| {
        if let Some(stop) = e.silence {
            ui.strong("撤回停声已确认");
            ui.monospace(format!("停声位置 {}", timestamp(stop.sample_48k / 48)));
            ui.weak(format!(
                "媒体进程处理 {:.1} ms",
                stop.stop_us as f64 / 1000.
            ))
            .on_hover_text(
                "从媒体进程收到撤回到提交停声块，不含平台通知、节点通信和观看端缓冲时间",
            );
        } else if e.finished {
            ui.strong("节目端完成");
        } else {
            ui.weak("未确认完成");
        }
        if let Some(p) = e.progress {
            if !e.finished {
                ui.label(format!("最近状态 · {}", p.stage.label()));
            }
            for (label, sample) in [
                ("节目开始", p.start_48k),
                ("语音起音", p.onset_48k),
                ("播报时长", p.samples),
            ] {
                if let Some(n) = sample {
                    ui.monospace(format!("{label} {}", timestamp(n / 48)));
                }
            }
        }
    });
}
