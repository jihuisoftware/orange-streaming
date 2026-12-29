//! Links live only in this editor. Nothing in a ballot or a poll command
//! can select a scene or start a capture. Only the operator can request it.
use super::Board;
use crate::relay::scenes::Editor;
use eframe::egui;
use orange_program::scene::{Scene, card::poll::MAX_CHOICES};

#[derive(Default)]
pub(super) struct Routes {
    slots: [Option<Scene>; MAX_CHOICES],
    feedback: String,
}

fn winner(counts: &[u32]) -> Option<usize> {
    let best = counts.iter().copied().max()?;
    if best == 0 {
        return None;
    }
    let mut leaders = counts.iter().enumerate().filter(|(_, n)| **n == best);
    let i = leaders.next()?.0;
    leaders.next().is_none().then_some(i)
}

fn name(scene: &Scene) -> String {
    format!("#{} {}", scene.id, scene.name)
}
impl Routes {
    pub(super) fn clear(&mut self, index: usize) {
        self.slots[index] = None;
        self.feedback.clear();
    }
    pub(super) fn edit(&mut self, ui: &mut egui::Ui, choices: &[String], editor: &Editor) {
        self.feedback.clear();
        ui.collapsing("关联预览场景（可选）", |ui| {
            let scenes = editor.saved_scenes();
            ui.weak("投票结束后可以手动预览唯一领先的选项，观众无法直接切场。关联仅在本场有效。");
            ui.horizontal_wrapped(|ui| {
                if ui.button("按场景顺序关联").clicked() {
                    for (i, slot) in self.slots.iter_mut().take(choices.len()).enumerate() {
                        *slot = scenes.get(i).cloned();
                    }
                }
                if ui.button("全部取消关联").clicked() {
                    *self = Self::default();
                }
            });
            for (i, choice) in choices.iter().enumerate() {
                let slot = &mut self.slots[i];
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}. {choice}", i + 1));
                    let text = match slot.as_ref() {
                        None => "不关联".into(),
                        Some(s) if scenes.contains(s) => name(s),
                        Some(_) => "原场景已变化，请重选".into(),
                    };
                    egui::ComboBox::from_id_salt(("poll-choice", i))
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(slot.is_none(), "不关联").clicked() {
                                *slot = None;
                            }
                            for scene in &scenes {
                                if ui
                                    .selectable_label(slot.as_ref() == Some(scene), name(scene))
                                    .clicked()
                                {
                                    *slot = Some(scene.clone());
                                }
                            }
                        });
                });
            }
        });
    }
    pub(super) fn reset_feedback(&mut self) {
        self.feedback.clear();
    }
    fn linked(&self, board: &Board, index: usize) -> Option<&Scene> {
        self.slots.get(board.original_index(index)?)?.as_ref()
    }
    pub(super) fn describe(&self, ui: &mut egui::Ui, board: &Board) {
        for (i, label) in board.choices.iter().enumerate() {
            if let Some(scene) = self.linked(board, i) {
                ui.weak(format!("{label} → {}（仅供手动预览）", name(scene)));
            }
        }
    }
    pub(super) fn offer(
        &mut self,
        ui: &mut egui::Ui,
        board: &Board,
        counts: &[u32],
        editor: &mut Editor,
    ) {
        if !self.slots.iter().any(Option::is_some) {
            return;
        }
        let Some(i) = winner(counts) else {
            ui.weak("无有效票或最高票并列，暂不推荐预览场景。");
            return;
        };
        let Some(scene) = self.linked(board, i) else {
            ui.weak("领先选项未关联场景。");
            return;
        };
        ui.label(format!("第 {} 项领先 · {}", i + 1, name(scene)));
        let linked = scene.bindings().len();
        if linked > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("预览将打开 {linked} 个已绑定的采集图层。"),
            );
        }
        if ui.button("预览领先场景").clicked() {
            self.feedback = match editor.preview_saved(scene) {
                Ok(()) => "已选择本地预览。请核对画面后再切到直播，场景轮播不会自动停止。".into(),
                Err(e) => e.into(),
            };
        }
        if !self.feedback.is_empty() {
            ui.label(&self.feedback);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::{Deck, ImageStore};
    #[test]
    fn no_preview_for_a_tie_or_an_outdated_scene() {
        assert_eq!(winner(&[0, 0]), None);
        assert_eq!(winner(&[9, 7, 9]), None);
        assert_eq!(winner(&[2, 3, 0]), Some(1));
        let folder = tempfile::tempdir().unwrap();
        let deck = Deck::default();
        let mut second = deck.scenes[1].clone();
        let mut editor =
            Editor::with_assets(deck, Ok(ImageStore::new(folder.path()))).independent();
        second.background = [48, 119, 156];
        assert!(editor.preview_saved(&second).is_err());
        assert_eq!(editor.ready().unwrap().id, 1);
    }
}
