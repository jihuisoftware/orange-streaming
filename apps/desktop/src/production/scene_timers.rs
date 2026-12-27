//! The live controls edit a worker-owned clock. A review is never reused
//! for another scene visit, standby generation or automation binding.
use eframe::egui;
use orange_program::{
    end_timer::{MAX_SECONDS, duration},
    scene::timer::live::{Action, Edit, Link},
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Reading {
    layer: u32,
    reading: u32,
    countdown: Option<u32>,
    paused: bool,
    link: Link,
}

impl Reading {
    fn ongoing(&self) -> bool {
        self.countdown
            .map_or(self.reading < MAX_SECONDS, |_| self.reading > 0)
    }

    fn accepts(&self, action: Action) -> bool {
        match action {
            Action::Pause => self.ongoing() && !self.paused,
            Action::Resume => self.paused && self.ongoing(),
            Action::Restart => self.link == Link::Free,
            Action::Set { seconds } => self.link == Link::Free && self.range().contains(&seconds),
        }
    }

    fn range(&self) -> std::ops::RangeInclusive<u32> {
        self.countdown.map_or(0..=MAX_SECONDS - 1, |n| 1..=n)
    }

    fn edit(&self, scene: &Value, gate: Option<u64>, action: Action) -> Option<Edit> {
        let timers = &scene["timers"];
        (scene["pending"] == false && timers["pending"] == false && self.accepts(action))
            .then_some(())?;
        Some(Edit {
            version: scene["version"].as_u64()?,
            gate: gate?,
            revision: timers["revision"].as_u64()?,
            layer: self.layer,
            link: self.link,
            action,
        })
    }
}

struct Review {
    session: String,
    edit: Edit,
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<Review>,
}

impl Panel {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, s: &Value, enabled: bool) -> Option<Edit> {
        let standby = &s["standby"];
        let gate = (standby["active"] == false && standby["pending"] == false)
            .then(|| standby["revision"].as_u64())
            .flatten();
        self.show_scene(ui, s["session_id"].as_str(), &s["scene"], gate, enabled)
    }

    pub(crate) fn show_scene(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let timers = &scene["timers"];
        let Some(session) = session else {
            self.review = None;
            return None;
        };
        let items: Vec<Reading> = timers["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| serde_json::from_value::<Reading>(item.clone()).ok())
            .filter(|item| {
                item.layer > 0
                    && item
                        .countdown
                        .is_none_or(|n| (1..=MAX_SECONDS).contains(&n))
                    && item.reading <= item.countdown.unwrap_or(MAX_SECONDS)
            })
            .collect();
        if !enabled
            || !items.iter().any(|t| {
                self.review.as_ref().is_some_and(|r| {
                    r.session == session && t.edit(scene, gate, r.edit.action) == Some(r.edit)
                })
            })
        {
            self.review = None;
        }
        if items.is_empty() {
            return None;
        }
        let mut send = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("播出画面计时器");
                if timers["pending"] == true {
                    ui.spinner();
                    ui.label("等待节目帧确认");
                } else if timers["cancelled"] == true {
                    ui.colored_label(ui.visuals().warn_fg_color, "状态已变化，上次操作未执行。");
                }
            });
            for item in &items {
                ui.push_id(item.layer, |ui| {
                    let editing = self
                        .review
                        .as_ref()
                        .is_some_and(|r| r.edit.layer == item.layer);
                    ui.horizontal_wrapped(|ui| {
                        let mode = if item.countdown.is_some() {
                            "倒计时"
                        } else {
                            "正计时"
                        };
                        ui.label(format!("#{0} {mode}", item.layer));
                        ui.monospace(duration(item.reading));
                        if item.paused {
                            ui.strong("已暂停");
                        } else if !item.ongoing() {
                            ui.weak("已到时");
                        }
                        match item.link {
                            Link::Free => (),
                            Link::Automatic { .. } => {
                                ui.label("联动自动切场");
                            }
                            Link::Playlist {
                                final_hold: false, ..
                            } => {
                                ui.label("联动轮播");
                            }
                            Link::Playlist {
                                final_hold: true, ..
                            } => {
                                ui.colored_label(ui.visuals().warn_fg_color, "归零后自动下播");
                            }
                        }
                        if editing {
                            return;
                        }
                        ui.add_enabled_ui(enabled && self.review.is_none(), |ui| {
                            let mut choose = |ui: &mut egui::Ui, name: &str, action: Action| {
                                let edit = item.edit(scene, gate, action);
                                if ui
                                    .add_enabled(edit.is_some(), egui::Button::new(name).small())
                                    .clicked()
                                    && let Some(edit) = edit
                                {
                                    if item.link == Link::Free
                                        && matches!(action, Action::Pause | Action::Resume)
                                    {
                                        send = Some(edit);
                                    } else {
                                        self.review = Some(Review {
                                            session: session.to_owned(),
                                            edit,
                                        });
                                    }
                                }
                            };
                            if item.paused {
                                choose(ui, "继续计时", Action::Resume);
                            } else if item.ongoing() {
                                choose(ui, "暂停计时", Action::Pause);
                            }
                            if item.link == Link::Free {
                                choose(ui, "重置…", Action::Restart);
                                let n = *item.range().start();
                                choose(
                                    ui,
                                    "调整读数…",
                                    Action::Set {
                                        seconds: item.reading.clamp(n, *item.range().end()),
                                    },
                                );
                            }
                        });
                    });
                    if !editing {
                        return;
                    }
                    let Some(r) = self.review.as_mut() else {
                        return;
                    };
                    let label = match &mut r.edit.action {
                        Action::Pause => "确认暂停计时",
                        Action::Resume => "确认继续计时",
                        Action::Restart => {
                            ui.label(format!("重置为 {}", duration(item.countdown.unwrap_or(0))));
                            "确认重置计时"
                        }
                        Action::Set { seconds } => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(if item.countdown.is_some() {
                                    "设为剩余"
                                } else {
                                    "设为已用"
                                });
                                ui.add(
                                    egui::DragValue::new(seconds)
                                        .range(item.range())
                                        .suffix(" 秒"),
                                );
                                ui.monospace(duration(*seconds));
                            });
                            "确认调整计时"
                        }
                    };
                    if item.link != Link::Free {
                        ui.weak(
                            "暂停将延后关联动作，继续后按剩余时间触发。本场定时结束仍独立运行。",
                        );
                    } else {
                        ui.weak(if item.paused {
                            "调整后仍暂停。"
                        } else {
                            "确认后从新读数继续。"
                        });
                    }
                    let mut close = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(label).clicked() {
                            send = item.edit(scene, gate, r.edit.action);
                            close = true;
                        }
                        close |= ui.small_button("取消调整").clicked();
                    });
                    if close {
                        self.review = None;
                    }
                });
            }
            ui.weak("调整只对本次出场生效。动效、声音和本场定时结束继续运行。");
        });
        send
    }
}
