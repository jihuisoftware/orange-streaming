//! Local rehearsal and keyframe editing. Moving this playhead never seeks
//! media, restarts a decoder or sends a command to the on-air programme.
use super::{Canvas, Layer, Rect, Scene, egui, rect_controls};
use orange_program::scene::motion::{
    Clock, Interpolation, Key, MAX_KEYS, MAX_MS, MIN_STEP_MS, Repeat, Track,
};
use std::time::Instant;

pub(super) struct Timeline {
    start: Option<Instant>,
    offset_ms: u64,
    editing: bool,
}
impl Default for Timeline {
    fn default() -> Self {
        Self {
            start: None,
            offset_ms: 0,
            editing: true,
        }
    }
}
impl Timeline {
    pub(super) fn for_scene(scene: &Scene) -> Self {
        let mut viewer = Self::default();
        if scene.layers.iter().any(|l| {
            !l.motion.empty()
                || l.ticker.is_some()
                || l.slideshow().is_some()
                || matches!(l.input, orange_program::scene::Input::Timer { .. })
        }) {
            viewer.play(0);
        }
        viewer
    }
    fn elapsed(&self) -> u64 {
        self.offset_ms + self.start.map_or(0, |s| s.elapsed().as_millis() as u64)
    }

    pub(super) fn inspect(&mut self, ms: u32) {
        self.editing = true;
        self.offset_ms = u64::from(ms);
        self.start = None;
    }

    pub(super) fn freeze(&mut self) {
        if self.start.is_some() {
            self.offset_ms = self.elapsed();
            self.start = None;
        }
    }

    pub(super) fn play(&mut self, ms: u64) {
        self.offset_ms = ms;
        self.editing = false;
        self.start = Some(Instant::now());
    }

    fn selected(&self) -> Option<u32> {
        self.editing.then_some(self.offset_ms as u32)
    }

    pub(super) fn clock(&self) -> Clock {
        if self.editing {
            Clock::Inspect(self.offset_ms * 48)
        } else {
            Clock::Running(self.elapsed() * 48)
        }
    }

    pub(super) fn transport(&mut self, ui: &mut egui::Ui, scene: &Scene) {
        let mut end = 0;
        let mut repeats = false;
        let mut timed = false;
        for l in &scene.layers {
            if let Some(show) = l.slideshow() {
                end = end.max(show.duration_ms());
                repeats |= show.end == orange_program::scene::slideshow::End::Loop;
            }
            if let orange_program::scene::Input::Timer { timer } = &l.input {
                timed = true;
                end = end.max(timer.countdown.unwrap_or(3600).saturating_mul(1000));
                repeats |= timer.countdown.is_none();
            }
            for c in [Canvas::Landscape, Canvas::Portrait] {
                if let (Some(ticker), super::Input::Text { text, size, .. }) = (l.ticker, &l.input)
                {
                    let duration = ticker.first_pass_ms(
                        text,
                        *size,
                        c,
                        l.layout(c).bounds,
                        orange_program::video::Resolution::P720,
                    );
                    end = end.max(duration.unwrap_or(1000));
                    repeats |= ticker.repeat;
                }
                if let Some(t) = l.motion.get(c) {
                    end = end.max(t.duration_ms());
                    repeats |= t.repeat != Repeat::Once;
                }
            }
        }
        if end == 0 {
            self.inspect(0);
            return;
        }
        let now = self.elapsed();
        if !repeats && now >= u64::from(end) && self.start.is_some() {
            self.inspect(end);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button(if timed {
                    "重播计时与动效"
                } else {
                    "重播动效"
                })
                .clicked()
            {
                self.play(0);
            }
            if self.start.is_some() {
                if ui
                    .small_button(if timed {
                        "暂停计时与动效"
                    } else {
                        "暂停动效"
                    })
                    .clicked()
                {
                    self.offset_ms = self.elapsed();
                    self.start = None;
                }
            } else if ui
                .small_button(if timed {
                    "播放计时与动效"
                } else {
                    "播放动效"
                })
                .clicked()
            {
                self.play(if !repeats && now >= u64::from(end) {
                    0
                } else {
                    now
                });
            }
            if ui
                .small_button(if timed {
                    "场景起点"
                } else {
                    "动效起点"
                })
                .clicked()
            {
                self.inspect(0);
            }
            ui.label(format!("{:.2} 秒", self.elapsed() as f64 / 1000.));
            let mut ms = now.min(u64::from(end)) as u32;
            if ui
                .add(
                    egui::Slider::new(&mut ms, 0..=end)
                        .text("首轮定位")
                        .suffix(" ms"),
                )
                .on_hover_text(
                    "只定位草稿中的图片轮播、计时器、滚动文字和首轮动效。素材、声音和正在播出的场景继续运行。",
                )
                .changed()
            {
                self.inspect(ms);
            }
        });
    }

    pub(super) fn edit_time(&self, layer: &Layer, canvas: Canvas) -> Option<u32> {
        let Some(track) = layer.motion.get(canvas) else {
            return Some(0);
        };
        self.selected()
            .filter(|&ms| ms == 0 || track.keys.iter().any(|k| k.at_ms == ms))
    }

    pub(super) fn bounds_mut<'a>(
        &self,
        layer: &'a mut Layer,
        canvas: Canvas,
    ) -> Option<&'a mut Rect> {
        let ms = self.edit_time(layer, canvas)?;
        if ms == 0 {
            return Some(&mut layer.layout_mut(canvas).bounds);
        }
        layer
            .motion
            .slot(canvas)
            .as_deref_mut()?
            .keys
            .iter_mut()
            .find(|k| k.at_ms == ms)
            .map(|k| &mut k.bounds)
    }

    pub(super) fn properties(
        &mut self,
        ui: &mut egui::Ui,
        scene: u32,
        layer: &mut Layer,
        canvas: Canvas,
    ) {
        let enabled = layer.motion.get(canvas).is_some();
        if !enabled || self.selected() == Some(0) {
            rect_controls(
                ui,
                if enabled { "起点位置" } else { "位置" },
                &mut layer.layout_mut(canvas).bounds,
            );
        }
        let title = if enabled {
            "图层动效 · 已设置"
        } else {
            "图层动效"
        };
        egui::CollapsingHeader::new(title)
            .id_salt(("motion", scene, layer.id, canvas.label()))
            .show(ui, |ui| self.panel(ui, layer, canvas));
    }

    fn panel(&mut self, ui: &mut egui::Ui, layer: &mut Layer, canvas: Canvas) {
        let base = layer.layout(canvas).bounds;
        let slot = layer.motion.slot(canvas);
        let Some(track) = slot.as_deref_mut() else {
            ui.weak("每次切入这个场景时，从图层当前位置开始。横屏、竖屏分别设置。");
            ui.horizontal_wrapped(|ui| {
                let presets = [
                    ("添加位置关键帧", Preset::Move),
                    ("淡入显示", Preset::Fade),
                    ("缩至右下角", Preset::Inset),
                ];
                for (label, preset) in presets {
                    if ui.small_button(label).clicked() {
                        *slot = Some(Box::new(preset.create(base)));
                        self.inspect(1000);
                    }
                }
            });
            return;
        };
        self.keys(ui, track, base);
        self.edit_key(ui, track);
        ui.weak("选中起点或关键帧后可在画布上拖动。动效不透明度与图层原有设置相乘，不影响声音。");
        ui.horizontal_wrapped(|ui| {
            let (other, label) = match canvas {
                Canvas::Landscape => (Canvas::Portrait, "复制动效到竖屏"),
                Canvas::Portrait => (Canvas::Landscape, "复制动效到横屏"),
            };
            if ui
                .small_button(label)
                .on_hover_text("覆盖另一画幅的关键帧，保留该画幅的起点位置和裁剪。")
                .clicked()
            {
                let copy = layer.motion.get(canvas).cloned().map(Box::new);
                *layer.motion.slot(other) = copy;
            }
            if ui.small_button("移除本画幅动效").clicked() {
                *layer.motion.slot(canvas) = None;
                self.inspect(0);
            }
        });
    }

    fn keys(&mut self, ui: &mut egui::Ui, track: &mut Track, base: Rect) {
        ui.horizontal_wrapped(|ui| {
            ui.label("到达末帧后");
            for (mode, label) in [
                (Repeat::Once, "停留"),
                (Repeat::Loop, "循环"),
                (Repeat::PingPong, "往返"),
            ] {
                ui.selectable_value(&mut track.repeat, mode, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.selected() == Some(0), "起点")
                .clicked()
            {
                self.inspect(0);
            }
            for key in &track.keys {
                if ui
                    .selectable_label(
                        self.selected() == Some(key.at_ms),
                        format!("{} ms", key.at_ms),
                    )
                    .clicked()
                {
                    self.inspect(key.at_ms);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let last = track.duration_ms();
            let append = track.keys.len() < MAX_KEYS && last + MIN_STEP_MS <= MAX_MS;
            if ui
                .add_enabled(append, egui::Button::new("追加一帧"))
                .on_hover_text("在末尾一秒后添加相同位置的关键帧")
                .clicked()
            {
                let at = (last + 1000).min(MAX_MS);
                if insert(track, base, at) {
                    self.inspect(at);
                }
            }
            let cursor = self.elapsed().min(u64::from(MAX_MS) + 1) as u32;
            if ui
                .add_enabled(can_insert(track, cursor), egui::Button::new("在此插帧"))
                .on_hover_text("使用首轮定位选择时间，关键帧间隔至少 40 ms")
                .clicked()
                && insert(track, base, cursor)
            {
                self.inspect(cursor);
            }
            ui.weak(format!("{} / {MAX_KEYS}", track.keys.len()));
        });
    }

    fn edit_key(&mut self, ui: &mut egui::Ui, track: &mut Track) {
        let Some(at) = self.selected() else { return };
        if at == 0 {
            opacity_ui(ui, &mut track.start_opacity);
            return;
        }
        let Ok(i) = track.keys.binary_search_by_key(&at, |k| k.at_ms) else {
            return;
        };
        let min = if i == 0 {
            MIN_STEP_MS
        } else {
            track.keys[i - 1].at_ms + MIN_STEP_MS
        };
        let max = track
            .keys
            .get(i + 1)
            .map_or(MAX_MS, |k| k.at_ms - MIN_STEP_MS);
        let key = &mut track.keys[i];
        ui.horizontal_wrapped(|ui| {
            ui.label("到达时间");
            let input = egui::DragValue::new(&mut key.at_ms)
                .speed(10.)
                .range(min..=max)
                .suffix(" ms");
            if ui.add(input).changed() {
                self.inspect(key.at_ms);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("到达方式");
            let modes = [
                (Interpolation::Linear, "匀速"),
                (Interpolation::Smooth, "缓入缓出"),
                (Interpolation::Hold, "瞬切"),
            ];
            for (mode, label) in modes {
                ui.selectable_value(&mut key.interpolation, mode, label);
            }
        });
        rect_controls(ui, "关键帧位置", &mut key.bounds);
        opacity_ui(ui, &mut key.opacity);
        if track.keys.len() > 1 && ui.small_button("删除当前关键帧").clicked() {
            track.keys.remove(i);
            self.inspect(if i == 0 { 0 } else { track.keys[i - 1].at_ms });
        }
    }
}

fn opacity_ui(ui: &mut egui::Ui, value: &mut u8) {
    ui.add(
        egui::Slider::new(value, 0..=100)
            .suffix("%")
            .text("动效不透明度"),
    );
}

enum Preset {
    Move,
    Fade,
    Inset,
}
impl Preset {
    fn create(&self, base: Rect) -> Track {
        let bounds = if matches!(self, Self::Inset) {
            Rect {
                x: 650,
                y: 650,
                w: 320,
                h: 320,
            }
        } else {
            base
        };
        Track {
            start_opacity: if matches!(self, Self::Fade) { 0 } else { 100 },
            repeat: Repeat::Once,
            keys: vec![Key {
                bounds,
                opacity: 100,
                at_ms: 1000,
                interpolation: Interpolation::Smooth,
            }],
        }
    }
}

fn can_insert(track: &Track, at: u32) -> bool {
    track.keys.len() < MAX_KEYS
        && (MIN_STEP_MS..=MAX_MS).contains(&at)
        && track
            .keys
            .iter()
            .all(|k| k.at_ms.abs_diff(at) >= MIN_STEP_MS)
}

fn insert(track: &mut Track, base: Rect, at: u32) -> bool {
    if !can_insert(track, at) {
        return false;
    }
    let index = track.keys.partition_point(|k| k.at_ms < at);
    let (bounds, opacity) = track.at(base, Clock::Inspect(u64::from(at) * 48));
    let interpolation = track
        .keys
        .get(index)
        .map_or(Interpolation::Smooth, |k| k.interpolation);
    track.keys.insert(
        index,
        Key {
            at_ms: at,
            bounds,
            opacity: ((opacity + 50) / 100) as u8,
            interpolation,
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn insertion_uses_first_pass_geometry_and_keeps_a_gap_on_both_sides() {
        let mut track = Preset::Inset.create(Rect::FULL);
        track.repeat = Repeat::Loop;
        assert!(!insert(&mut track, Rect::FULL, 0));
        assert!(!insert(&mut track, Rect::FULL, 961));
        assert!(insert(&mut track, Rect::FULL, 500));
        assert_eq!(track.keys[0].bounds.x, 325);
        assert!(!insert(&mut track, Rect::FULL, 539));
        assert!(insert(&mut track, Rect::FULL, 540));
        assert!(insert(&mut track, Rect::FULL, 2000));
        assert_eq!(track.keys[3].bounds, track.keys[2].bounds);
        assert!(!insert(&mut track, Rect::FULL, MAX_MS + 1));
        let mut layer = Scene::new(1, "Test".into());
        layer.add(orange_program::scene::Input::Pattern).unwrap();
        layer.layers[0].motion.landscape = Some(Box::new(track));
        let mut viewer = Timeline::for_scene(&layer);
        let layer = &mut layer.layers[0];
        assert!(viewer.bounds_mut(layer, Canvas::Landscape).is_none());
        viewer.inspect(250);
        assert!(viewer.bounds_mut(layer, Canvas::Landscape).is_none());
        viewer.inspect(500);
        assert_eq!(viewer.bounds_mut(layer, Canvas::Landscape).unwrap().x, 325);
    }
}
