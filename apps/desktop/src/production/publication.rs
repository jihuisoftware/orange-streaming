//! The initial recording and later network activation are two distinct
//! confirmations. Selecting a subset never modifies the frozen route list.
use super::{Destination, Panel, Value, egui, json, watch, worker};
use std::collections::BTreeSet;
mod schedule;
mod windows;
pub(super) use schedule::summary;

impl Panel {
    pub(super) fn staged(&self) -> bool {
        self.defer_publish && !self.rehearsing() && !self.destinations.is_empty()
    }

    pub(super) fn staged_settings(&mut self, ui: &mut egui::Ui) {
        if self.destinations.is_empty() {
            return;
        }
        if ui
            .add_enabled(
                self.recording.is_some() || self.defer_publish,
                egui::Checkbox::new(&mut self.defer_publish, "先录像，手动开始推流"),
            )
            .on_hover_text("需要先选择录像目录。开场时只录制，稍后可在同一场次启用预留的线路。")
            .changed()
        {
            self.review = None;
            self.note.clear();
        }
        if self.defer_publish {
            ui.label("先不连接平台。中控确认后才开始推流，录制和节目单不中断。");
            ui.weak("媒体进程会收到目标和推流码。若要让排练完全不使用目标，请选「仅录不推，保留目标」。");
            if self.recording.is_none() {
                ui.colored_label(ui.visuals().warn_fg_color, "请先选择录像目录。");
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Desk {
    review: Option<Review>,
    adjustment: Option<windows::Adjustment>,
    note: &'static str,
}

struct Review {
    revision: u64,
    context: Value,
    targets: BTreeSet<String>,
    stop_all: bool,
    clock: Option<super::automation::clock::Picker>,
    end: Option<super::automation::clock::Picker>,
}

fn request(state: &Value, targets: &BTreeSet<String>) -> Value {
    let info = &state["publication"];
    json!({"command":"publish_selection","expected":info["revision"],"targets":targets,"permit":info["permit"]})
}

impl Desk {
    pub(super) fn cancel(&mut self) {
        *self = Self::default();
    }

    pub(super) fn stop_one(&mut self, s: &Value, id: &str, run: &worker::Run) {
        self.cancel();
        let remaining = watch::routes(s)
            .into_iter()
            .filter(|r| r.id != id && r.data["enabled"] == true)
            .map(|r| r.id.to_owned())
            .collect();
        run.send(request(s, &remaining));
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        routes: &[watch::Route<'_>],
        destinations: &[Destination],
        external: bool,
        run: &worker::Run,
    ) {
        let info = &s["publication"];
        let Some(revision) = info["revision"].as_u64() else {
            return;
        };
        let context = &info["permit"]["context"];
        let active: BTreeSet<_> = routes
            .iter()
            .filter(|r| r.data["enabled"] == true)
            .map(|r| r.id.to_owned())
            .collect();
        let scheduled = info["schedule"]["event"]["phase"] == "armed";
        let available = context.is_object()
            && !run.stopping()
            && (!scheduled
                || (info["route_windows"] == true && windows::reserved(s).len() < routes.len()));
        if self.review.as_ref().is_some_and(|r| {
            r.revision != revision || !r.stop_all && (!available || r.context != *context)
        }) {
            self.review = None;
            self.note = "节目或线路状态已变化，请重新选择。";
        }
        ui.group(|ui| {
            ui.strong(format!(
                "先录后推 · 已启用 {} / {} 路",
                active.len(),
                routes.len()
            ));
            if s["card"]["rotation"].is_object() {
                ui.weak("已批准的整组信息卡会继续在新目标上轮播，包括当前空档后的卡片。");
            } else if s["card"]["id"].is_string() {
                ui.weak("当前信息卡也会出现在新启用的目标上，请先核对节目监看。");
            }
            let scheduled = schedule::status(ui, s, run, &mut self.adjustment);
            if let Some(edit) = &mut self.adjustment {
                self.review = None;
                if edit.show(ui, s, run) {
                    self.adjustment = None;
                }
                // Keep the emergency stop path available throughout a review.
                self.buttons(ui, false, revision, context, &active, scheduled);
                if self.review.is_some() {
                    self.adjustment = None;
                }
                return;
            }
            if !available && !scheduled {
                ui.weak(if external {
                    "等待上游关键帧和新的画面。"
                } else {
                    "请等待场景和混音就绪。"
                });
            }
            if let Some(review) = &mut self.review {
                if review.stop_all {
                    ui.label("停止全部网络推流？本场继续运行，不改变录像状态。");
                } else {
                    review.select(ui, s, routes, destinations, external);
                }
                if review.confirm(ui, &active, s, run) {
                    self.review = None;
                }
            } else {
                self.buttons(ui, available, revision, context, &active, scheduled);
            }
        });
    }

    fn buttons(
        &mut self,
        ui: &mut egui::Ui,
        available: bool,
        revision: u64,
        context: &Value,
        active: &BTreeSet<String>,
        scheduled: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            let label = if scheduled {
                "新增定时安排…"
            } else if active.is_empty() {
                "选择推流目标"
            } else {
                "调整推流目标"
            };
            if ui
                .add_enabled(available, egui::Button::new(label))
                .clicked()
            {
                self.note = "";
                self.review = Some(Review {
                    revision,
                    context: context.clone(),
                    targets: active.clone(),
                    stop_all: false,
                    clock: scheduled.then(Default::default),
                    end: None,
                });
            }
            if !active.is_empty() && ui.button("停止全部推流…").clicked() {
                self.note = "";
                self.review = Some(Review {
                    revision,
                    context: Value::Null,
                    targets: BTreeSet::new(),
                    stop_all: true,
                    clock: None,
                    end: None,
                });
            }
        });
        if !self.note.is_empty() {
            ui.label(self.note);
        }
    }
}

impl Review {
    fn select(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        routes: &[watch::Route<'_>],
        destinations: &[Destination],
        external: bool,
    ) {
        ui.label("新勾选的线路开始推流，取消勾选的线路停止推流。其余线路保持原状态。");
        if external {
            ui.weak("将转发当前上游音画。启用的线路在上游重连后也会继续推流。");
        } else {
            ui.label(format!(
                "当前场景 · {}",
                s["scene"]["name"].as_str().unwrap_or("本机节目")
            ));
            if let Some(summary) = super::automation::summary(s) {
                ui.colored_label(ui.visuals().warn_fg_color, summary);
            }
            if s["standby"]["active"] == true {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "当前为静音备用，返回主节目后也将继续推流。",
                );
            }
            if let Ok(levels) =
                serde_json::from_value::<orange_program::mix::Levels>(s["mix"]["levels"].clone())
            {
                let output = levels.routes.stream.apply(levels);
                if output.mute_all {
                    ui.label("调音台已全场静音。");
                } else {
                    for (input, fader, label) in [
                        ("microphone", output.microphone, "推流混音包含麦克风"),
                        ("system", output.system, "推流混音包含系统声音和通知"),
                    ] {
                        if !s["mix"][input].is_null() && fader.gain() > 0 {
                            ui.colored_label(ui.visuals().warn_fg_color, label);
                        }
                    }
                }
            }
            ui.weak("请核对调音台的推流列。录像与推流的声音可以不同，含延迟的来源仍按设置播出。");
        }
        if s["recording"]["state"] != "recording" {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "当前录像未在写入，请核对录像状态。",
            );
        }
        let reserved = windows::reserved(s);
        if ui.small_button("全选目标").clicked() {
            self.targets = routes
                .iter()
                .filter(|r| !reserved.contains(&r.number) || r.data["enabled"] == true)
                .map(|r| r.id.to_owned())
                .collect();
        }
        for row in routes {
            let Some(dest) = destinations.get(row.number.saturating_sub(1)) else {
                continue;
            };
            let canvas = if external {
                "上游原画幅"
            } else {
                dest.canvas.label()
            };
            let mut on = self.targets.contains(row.id);
            ui.push_id(row.id, |ui| {
                if reserved.contains(&row.number) {
                    ui.weak(format!("目标 {} · 已有安排", row.number));
                    return;
                }
                if ui
                    .checkbox(
                        &mut on,
                        format!("目标 {} · {} · {canvas}", row.number, dest.platform.name()),
                    )
                    .changed()
                {
                    if on {
                        self.targets.insert(row.id.to_owned());
                    } else {
                        self.targets.remove(row.id);
                    }
                }
                if let Some(host) = crate::publish_target::endpoint(&dest.server) {
                    ui.weak(host);
                } else {
                    ui.weak("接回后台的原线路，请按目标编号核对。");
                }
            });
        }
    }

    fn confirm(
        &mut self,
        ui: &mut egui::Ui,
        active: &BTreeSet<String>,
        s: &Value,
        run: &worker::Run,
    ) -> bool {
        ui.label(format!(
            "将启用 {} 路 · 新增 {} 路 · 停止 {} 路",
            self.targets.len(),
            self.targets.difference(active).count(),
            active.difference(&self.targets).count()
        ));
        if let Some(done) = self.timed(ui, active, s, run) {
            return done;
        }
        let label = if self.targets.is_empty() {
            "确认停止全部推流"
        } else if active.is_empty() {
            "确认开始所选推流"
        } else {
            "确认调整推流目标"
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.targets != *active, egui::Button::new(label))
                .clicked()
            {
                run.send(request(s, &self.targets));
                true
            } else {
                ui.button("取消线路操作").clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
            }
        })
        .inner
    }
}
