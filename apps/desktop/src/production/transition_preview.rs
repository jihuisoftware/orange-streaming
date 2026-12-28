//! Local visual rehearsal. Applying a choice edits only the next manual take
//! or a specific playlist draft entry. There is no worker command in this panel.
mod frames;
#[cfg(test)]
mod tests;
use super::{Editor, playlist};
use crate::relay::transitions;
use eframe::egui;
use orange_program::{
    scene::{
        Deck,
        transition::{Effect, Transition},
    },
    video::{Profile, Rate},
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Playhead {
    frame: u64,
    start: Option<(Instant, u64)>,
    repeat: bool,
}

impl Playhead {
    fn seek(&mut self, frame: u64) {
        self.frame = frame;
        self.start = None;
    }
    fn last(spec: Transition, rate: Rate) -> u64 {
        // A cut still has two inspectable images.
        spec.samples().div_ceil(rate.samples() as u64).max(1)
    }
    fn advance(&mut self, now: Instant, last: u64, rate: Rate) {
        if let Some((start, initial)) = self.start {
            let fps = u64::from(rate.fps());
            let delta = (now.saturating_duration_since(start).as_nanos() * u128::from(fps)
                / 1_000_000_000) as u64;
            let next = initial + delta;
            if self.repeat {
                // A short hold at the end makes even a cut visible on repeat.
                self.frame = (next % (last + 1 + fps / 3)).min(last);
            } else if next >= last {
                self.seek(last);
            } else {
                self.frame = next;
            }
        }
    }
    fn show(&mut self, ui: &mut egui::Ui, spec: Transition, rate: Rate) {
        let last = Self::last(spec, rate);
        self.frame = self.frame.min(last);
        self.advance(Instant::now(), last, rate);
        let mut frame = self.frame;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.start.is_some() {
                    "暂停预演"
                } else {
                    "播放预演"
                })
                .clicked()
            {
                if self.start.is_some() {
                    self.start = None;
                } else {
                    if self.frame == last {
                        self.frame = 0;
                        frame = 0;
                    }
                    self.start = Some((Instant::now(), self.frame));
                }
            }
            if ui.button("起点").clicked() {
                frame = 0;
            }
            if ui.button("上一帧").clicked() {
                frame = frame.saturating_sub(1);
            }
            if ui.button("下一帧").clicked() {
                frame = (frame + 1).min(last);
            }
            if ui.button("终点").clicked() {
                frame = last;
            }
            if ui.checkbox(&mut self.repeat, "循环预演").changed() && self.start.is_some() {
                self.start = Some((Instant::now(), self.frame));
            }
        });
        if ui
            .add(egui::Slider::new(&mut frame, 0..=last).text("帧"))
            .changed()
            || frame != self.frame
        {
            self.seek(frame);
        }
        let ms = self.frame * rate.samples() as u64 / 48;
        ui.weak(format!(
            "第 {} / {last} 帧 · {ms} ms · {} fps",
            self.frame,
            rate.fps()
        ));
        if self.start.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(12));
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Source {
    #[default]
    Full,
    Inset,
    Saved(u32),
}

struct Selection {
    index: usize,
    entries: Vec<(u32, Transition)>,
}
#[derive(Default)]
pub(crate) struct Preview {
    open: bool,
    ids: [Source; 2],
    selection: Option<Selection>,
    controls: transitions::Panel,
    loader: frames::Loader,
    playhead: Playhead,
    rate: Rate,
    posters: bool,
    note: String,
}

fn scene_name(deck: &Deck, source: Source) -> String {
    let id = match source {
        Source::Full => return "示例全屏".into(),
        Source::Inset => return "示例画中画".into(),
        Source::Saved(id) => id,
    };
    deck.scenes
        .iter()
        .find(|s| s.id == id)
        .map(|s| format!("#{} · {}", s.id, s.name))
        .unwrap_or_else(|| "场景已删除".to_owned())
}

impl Preview {
    pub fn close(&mut self) {
        self.open = false;
        self.posters = false;
        self.loader.discard();
        self.selection = None;
        self.playhead.seek(0);
        self.note.clear();
    }
    fn open(&mut self, deck: &Deck, spec: Transition) {
        self.close();
        self.open = true;
        let from = deck.current().id;
        let to = deck
            .scenes
            .get((deck.selected_index() + 1) % deck.scenes.len())
            .unwrap()
            .id;
        self.ids = if from == to {
            [Source::Full, Source::Inset]
        } else {
            [from, to].map(Source::Saved)
        };
        self.controls.set(if spec.effect == Effect::Cut {
            Transition {
                effect: Effect::Dissolve,
                duration_ms: 600,
            }
        } else {
            spec
        });
    }
    fn pick_entry(&mut self, index: usize, entries: Vec<(u32, Transition)>, current: u32) {
        let (to, transition) = entries[index];
        let from = index.checked_sub(1).map_or(current, |i| entries[i].0);
        self.ids = [from, to].map(Source::Saved);
        self.selection = Some(Selection { index, entries });
        self.controls.set(transition);
        self.note.clear();
        self.playhead.seek(0);
    }

    fn sources(&mut self, ui: &mut egui::Ui, deck: &Deck, entries: Vec<(u32, Transition)>) {
        if let Some(sel) = &self.selection
            && sel.entries != entries
        {
            self.selection = None;
            self.note = "轮播列表已修改，请重新选择要预演的项。".into();
        }
        if !entries.is_empty() {
            let mut pick = None;
            egui::ComboBox::from_id_salt("rehearse-playlist")
                .selected_text(self.selection.as_ref().map_or_else(
                    || "载入轮播项的转场…".into(),
                    |s| format!("轮播第 {} 项", s.index + 1),
                ))
                .show_ui(ui, |ui| {
                    for (i, (id, t)) in entries.iter().enumerate() {
                        if ui
                            .selectable_label(
                                self.selection.as_ref().is_some_and(|s| s.index == i),
                                format!(
                                    "{}. {} · {}",
                                    i + 1,
                                    scene_name(deck, Source::Saved(*id)),
                                    t.effect.description()
                                ),
                            )
                            .clicked()
                        {
                            pick = Some(i);
                        }
                    }
                });
            if let Some(i) = pick {
                self.pick_entry(i, entries, deck.current().id);
            }
        }
        let before = self.ids;
        ui.horizontal_wrapped(|ui| {
            for (index, title) in ["原场景", "新场景"].into_iter().enumerate() {
                let id = &mut self.ids[index];
                ui.label(title);
                egui::ComboBox::from_id_salt(("transition-scene", index))
                    .selected_text(scene_name(deck, *id))
                    .show_ui(ui, |ui| {
                        for sample in [Source::Full, Source::Inset] {
                            ui.selectable_value(id, sample, scene_name(deck, sample));
                        }
                        for scene in &deck.scenes {
                            ui.selectable_value(
                                id,
                                Source::Saved(scene.id),
                                format!("#{} · {}", scene.id, scene.name),
                            );
                        }
                    });
            }
            if ui.button("交换").clicked() {
                self.ids.swap(0, 1);
            }
        });
        if before != self.ids {
            self.playhead.seek(0);
            self.note.clear();
            if self
                .selection
                .as_ref()
                .is_some_and(|sel| sel.index > 0 || before[1] != self.ids[1])
            {
                self.selection = None;
            }
        }
        if self.selection.as_ref().is_some_and(|s| s.index == 0) {
            ui.weak("首项默认从当前编辑场景切入，可更换原场景。实际轮播从节目画面开始。");
        }
    }
    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        editor: &Editor,
        profile: &Profile,
        manual: &mut transitions::Panel,
        list: &mut playlist::Panel,
        editable: bool,
    ) {
        let (deck, store) = editor.transition_assets();
        ui.weak("使用已保存的场景布局，静态预演，不采集设备、不播放声音。打开预演时暂停 F9 切场快捷键。");
        self.sources(ui, deck, list.transitions());
        let before = self.controls.selected();
        ui.horizontal_wrapped(|ui| self.controls.settings(ui));
        let spec = self.controls.selected();
        if spec != before || self.rate != profile.rate {
            let same_timing = self.rate == profile.rate && spec.duration_ms == before.duration_ms;
            self.rate = profile.rate;
            let last = Playhead::last(spec, self.rate);
            // Keep the edited colour visible, including at either endpoint.
            let frame = if spec.effect.palette().is_some() {
                if same_timing && (1..last).contains(&self.playhead.frame) {
                    self.playhead.frame
                } else {
                    (spec.samples() / 2).div_ceil(self.rate.samples() as u64)
                }
            } else {
                0
            };
            self.playhead.seek(frame);
            self.note.clear();
        }
        if editor.pending() {
            ui.label("请先完成场景保存。");
            self.playhead.seek(0);
            return;
        }
        let Ok(pair) = frames::Pair::select(deck, self.ids, profile.resolution, self.posters)
        else {
            ui.label("请重新选择两个有效场景。");
            self.loader.discard();
            self.playhead.seek(0);
            return;
        };
        if pair.has_video
            && ui
                .checkbox(&mut self.posters, "读取本地视频首帧")
                .on_hover_text("核对素材摘要后，读取每份可见视频的第一帧。大文件可能需要等待。")
                .changed()
        {
            self.loader.discard();
            self.playhead.seek(0);
            ui.ctx().request_repaint();
            return;
        }
        if pair.placeholders {
            ui.weak("色块占位 · 蓝色为采集，绿色为视频，橙色为形象。");
        }
        match self.loader.poll(ui.ctx(), pair, store) {
            None => {
                self.playhead.seek(0);
                ui.spinner();
                return;
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
                if ui.button("重新载入布局").clicked() {
                    self.loader.discard();
                }
                return;
            }
            Some(Ok(images)) => {
                self.playhead.show(ui, spec, profile.rate);
                images.show(ui, spec, self.playhead.frame, profile.rate);
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("应用到手动切场").clicked() {
                manual.set(spec);
                self.note = "已更新手动切场效果，预演场景不会切入节目。".into();
            }
            if let Some(sel) = &mut self.selection {
                let label = format!("应用到轮播第 {} 项", sel.index + 1);
                if ui.add_enabled(editable, egui::Button::new(label)).clicked() {
                    if list.change_transition(sel.index, &sel.entries, spec) {
                        sel.entries[sel.index].1 = spec;
                        self.note = "已更新轮播草稿，需要保留时请保存本房间轮播。".into();
                    } else {
                        self.note = "轮播已变化或正在核对，请返回编辑并重新选择。".into();
                    }
                }
            }
        });
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
    }

    /// Return whether the window was active during this frame, even when
    /// closed by the window control on the same frame as an F9 press.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &Editor,
        profile: &Profile,
        manual: &mut transitions::Panel,
        list: &mut playlist::Panel,
        editable: bool,
    ) -> bool {
        ui.horizontal_wrapped(|ui| {
            if ui.button("转场预演…").clicked() && !self.open {
                self.open(editor.transition_assets().0, manual.selected());
            }
            let t = manual.selected();
            ui.weak(format!(
                "手动切场 · {} · {} ms",
                t.effect.description(),
                t.duration_ms
            ));
        });
        if !self.open {
            return false;
        }
        let mut open = true;
        egui::Window::new("转场预演")
            .id(egui::Id::new("studio-transition-preview"))
            .open(&mut open)
            .default_width(555.)
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                self.contents(ui, editor, profile, manual, list, editable)
            });
        if !open {
            self.close();
        }
        true
    }
}
