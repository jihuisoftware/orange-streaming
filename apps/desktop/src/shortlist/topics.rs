//! Common read-only view for the local and team inboxes. A group has no
//! action of its own. Opening one returns the original row handles only.
use eframe::egui;
use orange_program::team::shortlist::topics::Group;
use std::{collections::HashSet, hash::Hash};

const PER_PAGE: usize = 12;

#[derive(Clone, Copy)]
pub(crate) struct Browser<K> {
    pub enabled: bool,
    pub opened: Option<K>,
    page: usize,
}
impl<K> Default for Browser<K> {
    fn default() -> Self {
        Self {
            enabled: false,
            opened: None,
            page: 0,
        }
    }
}
impl<K: Copy + Eq + Hash> Browser<K> {
    pub fn reset_filter(&mut self) {
        self.opened = None;
        self.page = 0;
    }
    pub fn toggle(&mut self, ui: &mut egui::Ui) -> bool {
        let changed = ui
            .checkbox(&mut self.enabled, "多人同问")
            .on_hover_text("按不同账号数查看重复问题。只整理待选列表，不会选答或上屏。")
            .changed();
        if changed {
            self.reset_filter();
        }
        changed
    }

    /// No stored text or author key. If moderation removes the anchor,
    /// return to the list instead of opening the next group at its rank.
    pub fn show<'a>(
        &mut self,
        ui: &mut egui::Ui,
        groups: &[Group<K>],
        text: impl Fn(K) -> Option<&'a str>,
    ) -> Option<HashSet<K>> {
        if let Some(anchor) = self.opened {
            if let Some(group) = groups.iter().find(|g| g.ids.contains(&anchor)) {
                let back = ui
                    .horizontal_wrapped(|ui| {
                        let back = ui.button("返回同问列表").clicked();
                        ui.strong(format!(
                            "{} 个账号 · {} 条原文",
                            group.accounts,
                            group.ids.len()
                        ));
                        ui.weak("每次只处理选中的原文。");
                        back
                    })
                    .inner;
                if !back {
                    return Some(group.ids.iter().copied().collect());
                }
            } else {
                ui.weak("当前同问组已变化，请重新选择。");
            }
            self.opened = None;
        }
        if groups.is_empty() {
            self.page = 0;
            ui.weak("当前范围内没有至少两个账号提出的相同问题。取消「多人同问」可查看单条评论。");
            return None;
        }
        let pages = groups.len().div_ceil(PER_PAGE);
        self.page = self.page.min(pages - 1);
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{} 组同问", groups.len()));
            ui.weak("按提问账号数排序，同一账号重复提问只计一次。");
            if pages > 1 {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("上一页"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("第 {} / {pages} 页", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("下一页"))
                    .clicked()
                {
                    self.page += 1;
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt(("question-groups", self.page))
            .max_height(240.)
            .show(ui, |ui| {
                for group in groups.iter().skip(self.page * PER_PAGE).take(PER_PAGE) {
                    let Some(&id) = group.ids.first() else {
                        continue;
                    };
                    let Some(body) = text(id) else { continue };
                    ui.push_id(("question", id), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!(
                                "{} 个账号 · {} 条",
                                group.accounts,
                                group.ids.len()
                            ));
                            if ui.button("查看原文").clicked() {
                                self.opened = Some(id);
                                ui.ctx().request_repaint();
                            }
                        });
                        ui.add(egui::Label::new(body).truncate());
                        ui.separator();
                    });
                }
            });
        None
    }
}
