//! One operator draft for three scene-media gains. These gains follow the
//! session across scene changes and never grant a muted source a new route.
use eframe::egui;
use orange_program::mix::media_fade::{Edit, FULL, LABELS, MAX_MS, Status, Targets, percent};
use serde_json::Value;

#[cfg(test)]
mod tests;

#[derive(PartialEq, Eq)]
struct Key {
    session: String,
    gate: u64,
    revision: u64,
    playlist: Option<u64>,
    automatic: [bool; 3],
}

struct Draft {
    key: Key,
    changes: [Option<u8>; 3],
}

pub(crate) struct Panel {
    open: bool,
    draft: Option<Draft>,
    duration: u16,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            draft: None,
            duration: 1000,
        }
    }
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        value: &Value,
        playlist: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let (Some(session), Some(s)) = (
            session,
            serde_json::from_value::<Status>(value.clone())
                .ok()
                .filter(Status::valid),
        ) else {
            self.draft = None;
            return None;
        };
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "素材淡变");
            if s.pending {
                ui.spinner();
                ui.label("等待节目确认");
            }
            for (i, lane) in s.lanes.iter().enumerate() {
                if lane.current != FULL || lane.remaining_ms > 0 {
                    let mut label = format!("{} {:.1}%", LABELS[i], percent(lane.current));
                    if lane.remaining_ms > 0 {
                        label.push_str(&format!(" → {:.1}%", percent(lane.target)));
                    }
                    ui.colored_label(ui.visuals().warn_fg_color, label);
                }
            }
        });
        if !self.open || s.pending {
            self.draft = None;
            return None;
        }
        let Some(gate) = gate else {
            self.draft = None;
            ui.weak("备用期间素材淡变暂停控制，退出后请核对当前比例。");
            return None;
        };
        let plan = &playlist["media_fades"];
        let prior = plan["prior"].as_u64();
        let run = prior.and_then(|_| playlist["event"]["run"].as_u64());
        let automatic = std::array::from_fn(|i| {
            plan["lanes"][i] == true && prior.is_some_and(|v| s.manual[i] <= v)
        });
        if self.draft.as_ref().is_some_and(|d| {
            d.key.session != session
                || d.key.gate != gate
                || d.key.revision != s.revision
                || d.key.playlist != run
                || d.key.automatic != automatic
        }) {
            self.draft = None;
        }
        let draft = self.draft.get_or_insert_with(|| Draft {
            key: Key {
                session: session.into(),
                gate,
                revision: s.revision,
                playlist: run,
                automatic,
            },
            changes: [None; 3],
        });
        let edit = ui
            .group(|ui| draft.controls(ui, &s, &mut self.duration, enabled))
            .inner;
        if edit.is_some() {
            self.draft = None;
        }
        edit
    }
}

impl Draft {
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        s: &Status,
        ms: &mut u16,
        enabled: bool,
    ) -> Option<Edit> {
        ui.weak("只调整场景素材与测试音。比例叠加在现有混音上，100% 恢复原音量。切换场景或重新开始录像后仍然生效。");
        ui.weak("麦克风、系统声音和主持语音保持原设置。监听列只影响本机监听混音。");
        ui.horizontal_wrapped(|ui| {
            ui.label("淡变时长");
            ui.add(
                egui::DragValue::new(ms)
                    .range(0..=MAX_MS)
                    .speed(20.)
                    .suffix(" ms"),
            );
            for (n, label) in [(0, "立即"), (500, "半秒"), (1000, "1 秒"), (3000, "3 秒")] {
                ui.selectable_value(ms, n, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (n, label) in [(0, "三路淡出"), (25, "三路降至 25%"), (100, "三路还原")]
            {
                if ui.small_button(label).clicked() {
                    self.changes = [Some(n); 3];
                }
            }
        });
        for (i, lane) in s.lanes.iter().enumerate() {
            let name = LABELS[i];
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(name);
                    if self.key.automatic[i] {
                        ui.weak("轮播控制");
                    }
                    ui.label(format!("当前 {:.1}%", percent(lane.current)));
                    if lane.remaining_ms > 0 {
                        ui.label(format!(
                            "目标 {:.1}% · 剩余 {} ms",
                            percent(lane.target),
                            lane.remaining_ms
                        ));
                    }
                    let mut target =
                        self.changes[i].unwrap_or_else(|| percent(lane.target).round() as u8);
                    if ui
                        .add(egui::DragValue::new(&mut target).range(0..=100).suffix("%"))
                        .changed()
                    {
                        self.changes[i] = Some(target);
                    }
                    for (n, suffix) in [(0, "淡出"), (25, "降至 25%"), (100, "还原")] {
                        if ui.small_button(format!("{name}{suffix}")).clicked() {
                            self.changes[i] = Some(n);
                        }
                    }
                    if self.changes[i].is_some_and(|v| {
                        !self.key.automatic[i]
                            && u32::from(v) * (FULL / 100) == lane.target
                            && lane.remaining_ms == 0
                    }) {
                        self.changes[i] = None;
                    }
                    if let Some(goal) = self.changes[i] {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("待应用 {goal}%"));
                    }
                });
            });
        }
        if self.key.automatic.iter().any(|v| *v) {
            ui.weak("应用后，本次轮播不再自动改变所选通路。即使目标比例未变，也可点还原或淡出并应用来接管。");
        }
        if let Some(e) = s.last {
            ui.weak(e.description());
        }
        let [stream, recording, monitor] = self.changes;
        let edit = Edit {
            revision: self.key.revision,
            gate: self.key.gate,
            fade_ms: *ms,
            targets: Targets {
                stream,
                recording,
                monitor,
            },
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(edit.valid() && enabled, egui::Button::new("应用素材淡变"))
                .clicked()
            {
                return Some(edit);
            }
            if ui.small_button("清空待调整项").clicked() {
                self.changes = [None; 3];
            }
            None
        })
        .inner
    }
}
