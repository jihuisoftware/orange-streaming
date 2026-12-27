//! A review is local until the operator chooses to apply it. The same
//! selection and undo rules are used by all three programme editors.
use super::Editor;
use eframe::egui;
use orange_program::rundown::{
    Rundown, Segment,
    reuse::{Script, Selection},
};

#[cfg(test)]
mod tests;

pub(crate) struct Review {
    pub label: String,
    pub source: Script,
    pick: Selection,
}

#[derive(Default)]
pub(super) struct Changes {
    review: Option<Review>,
    undo: Option<(Script, Script)>,
}

impl Review {
    pub(crate) fn new(label: String, source: Script) -> Self {
        let pick = source.select_all();
        Self {
            label,
            source,
            pick,
        }
    }

    fn line(ui: &mut egui::Ui, s: &Segment) {
        ui.strong(format!("{} · {}", s.kind.label(), s.title));
        ui.label(&s.text);
        super::gestures::summary(ui, &s.gestures);
    }

    fn compare(&mut self, ui: &mut egui::Ui, draft: &Script) {
        ui.strong(format!("复用节目 · {}", self.label));
        ui.label(
            "只复制所选台词和形象动作。保留当前房间的角色、音色、字幕设置、播报规则和资料库。",
        );
        ui.weak("请核对历史价格、活动时间和角色动作。当前直播与已保存的排期不受影响。");
        if !self.source.opening.trim().is_empty() {
            ui.checkbox(&mut self.pick.opening, "替换开场词和开场动作");
        }
        if !self.source.items.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("全选段落").clicked() {
                    self.pick.checked.fill(true);
                }
                if ui.small_button("清空段落选择").clicked() {
                    self.pick.checked.fill(false);
                }
                ui.selectable_value(&mut self.pick.append, false, "替换段落列表");
                ui.selectable_value(&mut self.pick.append, true, "追加到末尾");
            });
        }
        egui::ScrollArea::vertical()
            .id_salt("compare-scripts")
            .max_height(290.)
            .show(ui, |ui| {
                ui.columns(2, |cols| {
                    cols[0].strong(format!("当前草稿 · {} 段", draft.items.len()));
                    cols[1].strong(format!("历史版本 · {} 段", self.source.items.len()));
                });
                if !self.source.opening.trim().is_empty() || !draft.opening.trim().is_empty() {
                    ui.columns(2, |cols| {
                        for (col, script) in cols.iter_mut().zip([draft, &self.source]) {
                            col.label("开场词");
                            col.label(&script.opening);
                            super::gestures::summary(col, &script.opening_gestures);
                        }
                    });
                }
                for i in 0..draft.items.len().max(self.source.items.len()) {
                    ui.separator();
                    ui.columns(2, |cols| {
                        if let Some(s) = draft.items.get(i) {
                            cols[0].weak(format!("第 {} 段", i + 1));
                            Self::line(&mut cols[0], s);
                        }
                        if let Some(s) = self.source.items.get(i) {
                            let tag = if draft.items.get(i) == Some(s) {
                                " · 内容相同"
                            } else {
                                ""
                            };
                            cols[1].checkbox(
                                &mut self.pick.checked[i],
                                format!("选用第 {} 段{tag}", i + 1),
                            );
                            Self::line(&mut cols[1], s);
                        }
                    });
                }
            });
    }

    fn proposal(&self, ui: &mut egui::Ui, draft: &Script) -> Option<Script> {
        match self.source.prepare(draft, &self.pick) {
            Ok(next) => {
                let count = self.pick.checked.iter().filter(|&&v| v).count();
                let list = if count == 0 {
                    "保留段落".into()
                } else if self.pick.append {
                    format!("追加 {count} 段")
                } else {
                    format!("用所选 {count} 段替换原有 {} 段", draft.items.len())
                };
                let opening = if self.pick.opening {
                    "替换开场词"
                } else {
                    "保留开场词"
                };
                ui.strong(format!(
                    "{opening} · {list} · 应用后共 {} 段",
                    next.items.len()
                ));
                Some(next)
            }
            Err(message) => {
                ui.weak(message);
                None
            }
        }
    }
}

impl Editor {
    pub(crate) fn review(&mut self, review: Review) {
        self.changes.review = Some(review);
    }

    pub(crate) fn reuse(
        &mut self,
        ui: &mut egui::Ui,
        opening: &mut String,
        sheet: &mut Rundown,
    ) -> bool {
        if let Some((_, after)) = &self.changes.undo
            && !after.matches(opening, sheet)
        {
            self.changes.undo = None;
        }
        if let Some(review) = &mut self.changes.review {
            let prior = Script::capture(opening, sheet);
            let mut apply = None;
            let mut cancel = false;
            ui.group(|ui| {
                review.compare(ui, &prior);
                let next = review.proposal(ui, &prior);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(next.is_some(), egui::Button::new("将所选内容应用到草稿"))
                        .clicked()
                    {
                        apply = next;
                    }
                    cancel = ui.button("取消复用").clicked();
                });
            });
            if let Some(next) = apply {
                // Reset pending CSV edits and per-segment undo, which referred
                // to the previous list. Keep a single content-only undo.
                *self = Self::default();
                next.clone().install(opening, sheet);
                self.changes.undo = Some((prior, next));
                return true;
            }
            if cancel {
                self.changes.review = None;
            }
        } else if self.changes.undo.is_some() {
            ui.weak("已应用到草稿。再次编辑台词、段落或动作后将无法撤销本次复用。");
            if ui.button("撤销本次复用").clicked()
                && let Some((before, _)) = self.changes.undo.take()
            {
                before.install(opening, sheet);
                *self = Self::default();
                return true;
            }
        }
        false
    }
}
