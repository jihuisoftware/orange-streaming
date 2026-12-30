use super::*;
use egui::{Color32, FontId, Pos2};
use std::time::Duration;

pub(super) const FONT: std::ops::RangeInclusive<u32> = 20..=64;
pub(super) const RATE: std::ops::RangeInclusive<u32> = 4..=120;

pub(super) struct Scroll {
    running: bool,
    last: Option<f64>,
    line: f32,
    starts: Vec<usize>,
    pub(super) size: u32,
    pub(super) rate: u32,
}
impl Default for Scroll {
    fn default() -> Self {
        Self {
            running: false,
            last: None,
            line: 0.,
            starts: vec![],
            size: 32,
            rate: 18,
        }
    }
}
impl Scroll {
    pub(super) fn playing(&self) -> bool {
        self.running
    }
    pub(super) fn play(&mut self) {
        if self.line >= self.starts.len() as f32 {
            self.line = 0.;
        }
        self.running = true;
        self.last = None;
    }
    pub(super) fn pause(&mut self) {
        self.running = false;
        self.last = None;
    }
    pub(super) fn reset(&mut self) {
        self.pause();
        self.line = 0.;
        self.starts.clear();
    }
    // Keep the text under the reading guide when the font or width changes.
    fn layout(&mut self, galley: &egui::Galley) {
        let mut index = 0;
        let starts: Vec<_> = galley
            .rows
            .iter()
            .map(|row| {
                let at = index;
                index += row.char_count_including_newline();
                at
            })
            .collect();
        if starts != self.starts {
            if !self.starts.is_empty() {
                if let Some(cursor) = self.starts.get(self.line as usize) {
                    self.line = starts.partition_point(|at| at <= cursor).saturating_sub(1) as f32;
                } else {
                    self.line = starts.len() as f32;
                }
            }
            self.starts = starts;
        }
    }
    // Advance by actual elapsed time, never by repaint count. A suspended
    // window must not skip paragraphs on the next redraw.
    fn step(&mut self, now: f64) -> bool {
        if !self.running || self.starts.is_empty() {
            return false;
        }
        let Some(prev) = self.last.replace(now) else {
            return false;
        };
        let elapsed = now - prev;
        if !(0.0..=1.0).contains(&elapsed) {
            self.pause();
            return false;
        }
        self.line += elapsed as f32 * self.rate as f32 / 60.;
        if self.line >= self.starts.len() as f32 {
            self.line = self.starts.len() as f32;
            self.pause();
            return true;
        }
        false
    }
    fn paint(&mut self, ui: &mut egui::Ui, text: &str, available: bool) -> bool {
        let width = ui.available_width().max(180.);
        let height = (ui.ctx().content_rect().height() - 300.).clamp(110., 330.);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8., Color32::from_rgb(13, 20, 29));
        if !available {
            self.last = None;
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "等待场景",
                FontId::proportional(24.),
                Color32::LIGHT_GRAY,
            );
            return false;
        }
        let galley = painter.layout(
            text.to_owned(),
            FontId::proportional(self.size as f32),
            Color32::from_rgb(244, 247, 250),
            width - 40.,
        );
        self.layout(&galley);
        if response.clicked() {
            if self.running {
                self.pause();
            } else {
                self.play();
            }
        }
        if !ui.input(|i| i.focused) {
            self.pause();
        }
        let end = self.step(ui.input(|i| i.time));
        if self.running {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if galley.rows.is_empty() {
            return end;
        }
        let row = self.line.min((galley.rows.len() - 1) as f32);
        let a = row.floor() as usize;
        let centre = galley.rows[a].rect().center().y;
        let next = galley
            .rows
            .get(a + 1)
            .map_or(centre, |v| v.rect().center().y);
        let guide = rect.top() + height * 0.38;
        let half = (galley.rows[a].rect().height() * 0.54).min(height * 0.33);
        let stripe = egui::Rect::from_min_max(
            Pos2::new(rect.left() + 4., guide - half),
            Pos2::new(rect.right() - 4., guide + half),
        );
        painter.rect_filled(stripe, 4., Color32::from_rgb(58, 46, 33));
        painter.rect_filled(
            egui::Rect::from_min_size(stripe.min, egui::vec2(4., stripe.height())),
            2.,
            Color32::from_rgb(255, 160, 65),
        );
        painter.galley(
            Pos2::new(
                rect.left() + 20.,
                guide - centre - (next - centre) * row.fract(),
            ),
            galley,
            Color32::WHITE,
        );
        let total = self.starts.len();
        ui.horizontal(|ui| {
            ui.label(format!(
                "第 {} / {total} 行",
                (self.line as usize + 1).min(total)
            ));
            if ui
                .add(egui::Slider::new(&mut self.line, 0.0..=total as f32).show_value(false))
                .changed()
            {
                self.pause();
            }
            if self.line >= total as f32 {
                ui.weak("本段已读完");
            }
        });
        end && self.line >= total as f32
    }
}
impl Panel {
    fn links(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        let current = self.sections[self.index].scene;
        let label = |id: u32| {
            scenes.iter().find(|s| s.id == id).map_or_else(
                || format!("#{id} · 场景已移除"),
                |s| format!("#{id} · {}", s.name),
            )
        };
        let mut choice = current;
        egui::ComboBox::from_id_salt(("scene-for-section", self.index))
            .selected_text(current.map_or_else(|| "未关联".to_string(), label))
            .width(184.)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut choice, None, "未关联");
                for scene in scenes {
                    let bound = self.sections.iter().position(|p| p.scene == Some(scene.id));
                    let name = match bound {
                        Some(i) if i != self.index => {
                            format!("{} · 已关联第 {} 段", label(scene.id), i + 1)
                        }
                        _ => label(scene.id),
                    };
                    ui.add_enabled_ui(bound.is_none_or(|i| i == self.index), |ui| {
                        ui.selectable_value(&mut choice, Some(scene.id), name);
                    });
                }
            });
        if choice != current {
            self.sections[self.index].scene = choice;
            self.visit = None;
            self.scroll.pause();
        }
    }

    pub(super) fn reader(&mut self, ui: &mut egui::Ui, scenes: &[Scene], feed: Feed<'_>) {
        let before = self.mode;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mode, Mode::Single, "单段");
            ui.selectable_value(&mut self.mode, Mode::Continuous, "连续读稿");
            ui.selectable_value(&mut self.mode, Mode::Scenes, "跟随切场");
            ui.separator();
            if ui.button("返回编辑").clicked() {
                self.edit();
            }
        });
        if !self.reading {
            return;
        }
        if before != self.mode {
            self.visit = None;
            self.scroll.pause();
        }
        let hold = self.follow(feed);
        let follow = self.mode == Mode::Scenes;
        let count = self.sections.len();
        ui.horizontal_wrapped(|ui| {
            let current = format!("第 {} / {count} 段", self.index + 1);
            if follow || count == 1 {
                ui.strong(current);
            } else {
                let mut section = self.index;
                egui::ComboBox::from_id_salt("prompt-jump")
                    .selected_text(current)
                    .width(108.)
                    .show_ui(ui, |ui| {
                        for (i, part) in self.sections.iter().enumerate() {
                            let label = part
                                .text
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .chars()
                                .take(16)
                                .collect::<String>();
                            ui.selectable_value(&mut section, i, format!("{} · {}", i + 1, label));
                        }
                    });
                if section != self.index {
                    self.jump(section);
                }
            }
            if ui
                .add_enabled(!follow && self.index > 0, egui::Button::new("上一段"))
                .clicked()
            {
                self.jump(self.index - 1);
            }
            if ui
                .add_enabled(
                    !follow && self.index + 1 < count,
                    egui::Button::new("下一段"),
                )
                .clicked()
            {
                self.jump(self.index + 1);
            }
            if !scenes.is_empty() || self.sections[self.index].scene.is_some() {
                ui.label("本段场景");
                self.links(ui, scenes);
            }
        });
        if let Some(msg) = hold {
            ui.colored_label(ui.visuals().warn_fg_color, msg);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    hold.is_none() || self.scroll.running,
                    egui::Button::new(if self.scroll.running {
                        "暂停滚动"
                    } else {
                        "开始滚动"
                    }),
                )
                .clicked()
            {
                if self.scroll.running {
                    self.scroll.pause();
                } else {
                    self.scroll.play();
                }
            }
            if ui.button("回到段首").clicked() {
                self.scroll.reset();
            }
            ui.label("字号");
            ui.add(egui::DragValue::new(&mut self.scroll.size).range(FONT));
            ui.label("速度");
            ui.add(
                egui::DragValue::new(&mut self.scroll.rate)
                    .range(RATE)
                    .suffix(" 行/分"),
            );
        });
        let ended = self
            .scroll
            .paint(ui, &self.sections[self.index].text, hold.is_none());
        if ended && self.mode == Mode::Continuous && self.index + 1 < count {
            self.jump(self.index + 1);
            self.scroll.play();
            ui.ctx().request_repaint();
        }
        ui.weak(if follow {
            "仅跟随已切入的本机场景。切换预览不会翻稿。"
        } else {
            "点击读稿区可暂停或继续。拖动行进度可定位并暂停。"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speed_is_independent_of_paint_frequency_and_a_sleep_never_fast_forwards() {
        for fps in [8, 25, 30, 60, 144] {
            let mut s = Scroll {
                rate: 30,
                starts: (0..10).collect(),
                ..Default::default()
            };
            s.play();
            for frame in 0..=fps * 5 {
                assert!(!s.step(frame as f64 / fps as f64));
            }
            assert!((s.line - 2.5).abs() < 0.001);
            let last = s.line;
            assert!(!s.step(30.));
            assert!(!s.playing());
            assert_eq!(s.line, last);
            s.play();
            assert!(!s.step(32.));
            assert_eq!(s.line, last);
            s.reset();
            assert!(s.starts.is_empty() && !s.playing() && s.line == 0.);
        }
    }
    #[test]
    fn final_line_has_a_full_read_interval_and_replay_rewinds() {
        let mut s = Scroll {
            rate: 60,
            starts: vec![0, 10],
            ..Default::default()
        };
        s.play();
        assert!(!s.step(0.));
        assert!(!s.step(1.));
        assert!(!s.step(1.5));
        assert!(s.step(2.));
        assert!(!s.playing());
        assert!(!s.step(2.1));
        s.play();
        assert_eq!(s.line, 0.);
    }
    #[test]
    fn reflow_follows_the_same_original_text() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let text = "Here are some details about the new cup. ".repeat(15);
            let make = |w| {
                ctx.fonts_mut(|f| {
                    f.layout(text.clone(), FontId::proportional(32.), Color32::WHITE, w)
                })
            };
            let mut s = Scroll::default();
            s.layout(&make(470.));
            s.line = 3.;
            let at = s.starts[3];
            s.layout(&make(195.));
            let i = s.line as usize;
            assert!(i > 3 && s.starts[i] <= at && at < s.starts[i + 1]);
        });
    }
}
