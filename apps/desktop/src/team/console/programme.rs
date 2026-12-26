//! Team presenter controls use the last server snapshot. Selecting a
//! segment never queues speech, even if the show is already on air.
use eframe::egui;
use orange_program::team::{
    Console, LiveCue,
    programme::{Operation, State},
};

#[derive(Default)]
pub(super) struct Controls {
    choosing: bool,
    selected: Option<usize>,
    follow: bool,
}

impl Controls {
    pub(super) fn reset(&mut self) {
        self.selected = None;
        self.choosing = false;
    }
    pub(super) fn poll_after(&self, c: &Console) -> Option<std::time::Duration> {
        let p = c.programme.as_ref()?;
        if p.pending || p.progress.state == State::Pausing {
            Some(std::time::Duration::from_millis(500))
        } else if self.follow {
            Some(std::time::Duration::from_millis(1500))
        } else {
            None
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, c: &Console) -> Option<LiveCue> {
        let p = c.programme.as_ref()?;
        let cursor = p.progress;
        if !cursor.valid() || cursor.count != p.segments.len() {
            ui.label("节目单与节点进度不匹配，请刷新中控。");
            self.reset();
            return None;
        }
        let mut send = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("本场节目单");
                ui.label(format!(
                    "{} · 第 {} 轮 · {}",
                    cursor.state.label(),
                    cursor.cycle,
                    if cursor.looping {
                        "循环播放"
                    } else {
                        "顺序播放"
                    }
                ));
                ui.checkbox(&mut self.follow, "自动更新进度");
            });
            if let Some(i) = cursor.index {
                let item = &p.segments[i];
                ui.label(format!(
                    "第 {} / {} 段 · {} · {}",
                    i + 1,
                    cursor.count,
                    item.kind.label(),
                    item.title
                ));
                let elapsed = cursor.position_ms as f64 / 1000.;
                if let Some(total) = cursor.total_ms.filter(|m| *m > 0) {
                    ui.add(
                        egui::ProgressBar::new(cursor.position_ms as f32 / total as f32)
                            .text(format!("{elapsed:.1} / {:.1} 秒", total as f64 / 1000.)),
                    );
                } else {
                    ui.weak(format!("已播 {elapsed:.1} 秒"));
                }
            }
            if cursor.state == State::AwaitingSegment {
                ui.label("节点接管后未自动播报。请先核对画面，再选择要从头播出的段落。");
            }
            if cursor.inserting {
                ui.weak("插播期间可暂停节目单。要结束当前回答，请使用「打断本场播报」。");
            }
            if let Some(last) = c.requests.iter().find(|q| q.kind == "programme") {
                let result = match last.state.as_str() {
                    "queued" | "claimed" => "等待节点响应",
                    "accepted" => "节点已接受，请核对播出进度",
                    "rejected" => "节点拒绝，请刷新并核对段落",
                    "expired" => "指令过期",
                    "cancelled" => "指令已取消",
                    "revoked" => "操作权限已撤销",
                    _ => "结果未确认，请核对进度后再操作",
                };
                ui.weak(format!("节目单指令 #{} · {result}", last.id));
            }
            if !p.fresh || p.pending {
                self.reset();
                if !p.fresh {
                    ui.colored_label(ui.visuals().warn_fg_color, "节点进度过期，请刷新中控。");
                }
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for op in [Operation::Pause, Operation::Resume, Operation::Skip] {
                    let title = if cursor.state == State::Failed && op == Operation::Resume {
                        "重试合成".into()
                    } else {
                        op.label()
                    };
                    if ui
                        .add_enabled(cursor.allows(op), egui::Button::new(title))
                        .clicked()
                    {
                        self.reset();
                        send = Some(op)
                    }
                }
                if ui
                    .add_enabled(
                        cursor.allows(Operation::PlayFrom { index: 0 }),
                        egui::Button::new("选择起播段落…"),
                    )
                    .clicked()
                {
                    self.reset();
                    self.choosing = true;
                }
            });
            if !cursor.allows(Operation::PlayFrom { index: 0 })
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.reset()
            }
            if self.choosing {
                egui::ScrollArea::vertical()
                    .id_salt(("programme", c.show, c.generation))
                    .max_height(155.)
                    .show(ui, |ui| {
                        for (i, entry) in p.segments.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected,
                                Some(i),
                                format!("{} · {} · {}", i + 1, entry.kind.label(), entry.title),
                            );
                        }
                    });
                if let Some(index) = self.selected.filter(|i| *i < cursor.count) {
                    let op = Operation::PlayFrom { index };
                    ui.label(format!(
                        "将从「{}」开头播出，后续按本场节目单继续。",
                        p.segments[index].title
                    ));
                    if ui.button(format!("确认{}", op.label())).clicked() {
                        send = Some(op);
                        self.reset();
                    }
                }
                if ui.button("取消选段").clicked() {
                    self.reset();
                }
            }
        });
        send.map(|operation| LiveCue::Programme {
            expected: cursor.revision,
            scene_revision: c.scene_control.map(|v| v.revision),
            operation,
        })
    }
}
