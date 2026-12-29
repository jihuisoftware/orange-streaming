//! Stage multiple picture-only changes locally. Confirmation is bound to
//! the live session, visit, standby generation and worker mix revision.
pub(crate) mod placement;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    scene::live_layers::{CANVASES, Change, Edit, MAX_MS, Row, Status},
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(PartialEq, Eq)]
struct Target {
    session: String,
    version: u64,
    gate: u64,
    revision: u64,
}
struct Draft {
    target: Target,
    levels: BTreeMap<(u32, Canvas), u8>,
    review: Option<Edit>,
}
impl Draft {
    fn changes(&self, rows: &[Row]) -> Vec<Change> {
        rows.iter()
            .filter_map(|r| {
                let mut change = Change {
                    layer: r.layer,
                    ..Default::default()
                };
                for c in CANVASES {
                    if let Some(level) = r.level(c)
                        && let Some(&v) = self.levels.get(&(r.layer, c))
                        && v != level.target
                    {
                        change.set(c, v);
                    }
                }
                change.valid().then_some(change)
            })
            .collect()
    }
    fn choose(&mut self, batch: &[Change]) {
        self.levels.clear();
        for change in batch {
            for c in CANVASES {
                if let Some(value) = change.value(c) {
                    self.levels.insert((change.layer, c), value);
                }
            }
        }
    }
    fn row(&mut self, ui: &mut egui::Ui, r: &Row) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("#{} · {}", r.layer, r.source.label()));
            if r.overlay {
                ui.weak("净版不显示");
            }
            if r.landscape.is_some() && r.portrait.is_some() {
                for (n, text) in [(0, "两幅隐藏"), (100, "两幅还原")] {
                    if ui.small_button(text).clicked() {
                        for canvas in CANVASES {
                            self.levels.insert((r.layer, canvas), n);
                        }
                    }
                }
            }
        });
        for (c, title) in [(Canvas::Landscape, "横屏"), (Canvas::Portrait, "竖屏")] {
            let Some(level) = r.level(c) else { continue };
            let n = self.levels.entry((r.layer, c)).or_insert(level.target);
            ui.push_id(c.key(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(title);
                    ui.weak(format!("原 {}%", level.original))
                        .on_hover_text("场景保存的不透明度");
                    if level.remaining_ms > 0 {
                        ui.monospace(format!(
                            "{}% → {}%",
                            (level.current + 50) / 100,
                            level.target
                        ));
                    } else {
                        ui.monospace(format!("当前 {}%", level.target));
                    }
                    ui.add(egui::DragValue::new(n).range(0..=100).suffix("%"));
                    for (value, label) in [(0, "隐藏"), (50, "减半"), (100, "还原")] {
                        ui.selectable_value(n, value, label);
                    }
                    if *n != level.target {
                        ui.colored_label(ui.visuals().warn_fg_color, "待应用");
                    }
                });
            });
        }
    }
}

pub(crate) struct Panel {
    open: bool,
    fade_ms: u16,
    draft: Option<Draft>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            fade_ms: 300,
            draft: None,
        }
    }
}
impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let (Some(session), Some(version), Some(gate), Some(status)) = (
            session,
            scene["version"].as_u64(),
            gate,
            serde_json::from_value::<Status>(scene["layer_mix"].clone()).ok(),
        ) else {
            self.draft = None;
            return None;
        };
        if scene["pending"] != false || status.rows.is_empty() {
            self.draft = None;
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "现场图层");
            let affected = status
                .rows
                .iter()
                .filter(|r| {
                    CANVASES.iter().any(|&c| {
                        r.level(c)
                            .is_some_and(|v| v.target != 100 || v.remaining_ms > 0)
                    })
                })
                .count();
            if status.pending {
                ui.spinner();
                ui.label("等待画面确认");
            } else if status.last.as_ref().is_some_and(|e| !e.applied) {
                ui.colored_label(ui.visuals().warn_fg_color, "现场调整已取消");
            }
            if affected > 0 {
                ui.strong(format!("本次出场已调整 {affected} 层"));
            }
        });
        if !self.open || status.pending {
            self.draft = None;
            return None;
        }
        let target = Target {
            session: session.into(),
            version,
            gate,
            revision: status.revision,
        };
        if self.draft.as_ref().is_some_and(|d| d.target != target) {
            self.draft = None;
        }
        let draft = self.draft.get_or_insert_with(|| Draft {
            target,
            levels: Default::default(),
            review: None,
        });
        let send = ui
            .group(|ui| draft.controls(ui, &status, &mut self.fade_ms, enabled))
            .inner;
        if send.is_some() {
            self.draft = None;
        }
        send
    }
}

impl Draft {
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        status: &Status,
        fade_ms: &mut u16,
        enabled: bool,
    ) -> Option<Edit> {
        ui.weak("只调整本次出场。100% 保留原效果，0% 隐藏。声音、采集、计时和自动切场继续运行。");
        if let Some(review) = &self.review {
            ui.strong(format!(
                "核对 {} 层 · {} ms",
                review.changes.len(),
                review.fade_ms
            ));
            for change in &review.changes {
                let row = status.rows.iter().find(|r| r.layer == change.layer)?;
                ui.label(format!("{} {}", row.source.label(), change.description()));
            }
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "隐藏或减弱图层会露出下方内容。请确认推流和录像画面。",
            );
            let (send, back) = ui
                .horizontal_wrapped(|ui| {
                    let send = ui
                        .add_enabled(enabled, egui::Button::new("确认调整播出图层"))
                        .clicked();
                    let back = ui.button("返回图层设置").clicked();
                    (send, back)
                })
                .inner;
            if send {
                return self.review.take();
            }
            if back {
                self.review = None;
            }
            return None;
        }
        let version = self.target.version;
        let gate = self.target.gate;
        let scope = (&self.target.session, version, gate, status.revision);
        egui::ScrollArea::vertical()
            .max_height(255.)
            .id_salt(("layers", scope))
            .show(ui, |ui| {
                for row in &status.rows {
                    ui.push_id(("layer-level", version, row.layer), |ui| self.row(ui, row));
                    ui.separator();
                }
            });
        ui.horizontal_wrapped(|ui| {
            ui.label("变化时长");
            for (ms, title) in [
                (0, "立即调整"),
                (300, "300 ms"),
                (600, "600 ms"),
                (1000, "1 秒"),
            ] {
                ui.selectable_value(fade_ms, ms, title);
            }
            ui.add(
                egui::DragValue::new(fade_ms)
                    .range(0..=MAX_MS)
                    .suffix(" ms"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !status.previous.is_empty(),
                    egui::Button::new("撤回上次调整").small(),
                )
                .clicked()
            {
                self.choose(&status.previous);
            }
            if ui.small_button("恢复全部强度").clicked() {
                for row in &status.rows {
                    for c in CANVASES {
                        if row.level(c).is_some() {
                            self.levels.insert((row.layer, c), 100);
                        }
                    }
                }
            }
            if ui.small_button("放弃本次修改").clicked() {
                self.levels.clear();
            }
            let changes = self.changes(&status.rows);
            if ui
                .add_enabled(
                    enabled && !changes.is_empty(),
                    egui::Button::new("核对图层调整…"),
                )
                .clicked()
            {
                self.review = Some(Edit {
                    version,
                    gate,
                    revision: status.revision,
                    fade_ms: *fade_ms,
                    changes,
                });
            }
        });
        None
    }
}

#[cfg(test)]
mod tests;
