//! Select on the composited draft. The only extra input is the fitted
//! source geometry from the renderer. No unmasked texture is opened.
use super::{
    Canvas, Layer, Rect, SCALE, Scene, Timeline, displayed,
    geometry::{self, Grip, MOVE},
    overlay,
};
use eframe::egui::{self, Color32, PointerButton, Pos2};
use orange_program::scene::{Compositor, privacy::View};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Panel {
    edit: Option<Edit>,
    notice: Option<&'static str>,
}

struct Edit {
    scene: u32,
    canvas: Canvas,
    layer: Layer,
    aspect: [u32; 2],
    original: Option<View>,
    window: Option<Rect>,
    drag: Option<Drag>,
    preview: Option<Rect>,
    apply: bool,
}

struct Drag {
    start: Pos2,
    area: egui::Rect,
    grip: Option<(Grip, Rect)>,
}

impl Panel {
    pub(crate) fn active(&self) -> bool {
        self.edit.is_some()
    }

    pub(crate) fn cancel(&mut self, notice: Option<&'static str>) -> bool {
        if self.edit.take().is_none() {
            return false;
        }
        self.notice = notice;
        true
    }

    pub(crate) fn retain(
        &mut self,
        scene: &Scene,
        canvas: Canvas,
        id: Option<u32>,
        ctx: &egui::Context,
    ) -> bool {
        let Some(e) = &self.edit else { return false };
        if !e.matches(scene, canvas, id)
            || ctx.input(|i| !i.focused || i.key_pressed(egui::Key::Escape))
        {
            return self.cancel(None);
        }
        false
    }

    /// Drawing a proposed crop must not change the editor's actual layer.
    pub(crate) fn staged(&self, scene: &Scene) -> Option<Scene> {
        let edit = self.edit.as_ref()?;
        let crop = edit.preview?;
        let mut next = scene.clone();
        *edit.destination(&mut next)? = crop;
        Some(next)
    }

    pub(crate) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Scene,
        canvas: Canvas,
        selected: Option<u32>,
        motion: &mut Timeline,
    ) -> bool {
        if let Some(e) = &mut self.edit {
            let mut redraw = false;
            ui.strong(format!("裁剪图层 #{} · {}", e.layer.id, canvas.label()));
            if e.preview.is_some() {
                if ui.button("返回框选").clicked() {
                    e.preview = None;
                    redraw = true;
                }
                e.apply = ui.button("应用裁剪").clicked();
            } else {
                e.presets(ui);
                let crop = e.result();
                if ui
                    .add_enabled(crop.is_some(), egui::Button::new("预览裁剪"))
                    .clicked()
                {
                    e.preview = crop;
                    redraw = true;
                }
            }
            if ui.button("取消裁剪").clicked() {
                return self.cancel(None);
            }
            return redraw;
        }
        if let Some(layer) = scene
            .layers
            .iter()
            .find(|l| Some(l.id) == selected && l.supports_masks())
        {
            let layout = layer.layout(canvas);
            let enabled = layout.visible && layout.opacity > 0 && !layer.locked;
            if ui
                .add_enabled(enabled, egui::Button::new("画布裁剪"))
                .on_hover_text("框选画面保留区域。先预览，确认后仅更改当前画幅。")
                .on_disabled_hover_text("请选择未锁定、有画面的可见图层。")
                .clicked()
            {
                if layer.motion.get(canvas).is_some() || layer.slideshow().is_some() {
                    motion.freeze();
                }
                let bounds = displayed(layer, canvas, motion.clock());
                let (w, h) = canvas.size();
                self.notice = None;
                self.edit = Some(Edit {
                    scene: scene.id,
                    layer: layer.clone(),
                    canvas,
                    aspect: [w * u32::from(bounds.w), h * u32::from(bounds.h)],
                    original: None,
                    window: None,
                    drag: None,
                    preview: None,
                    apply: false,
                });
                return true;
            }
        }
        if let Some(message) = self.notice {
            ui.colored_label(ui.visuals().warn_fg_color, message);
            if ui.small_button("关闭裁剪提示").clicked() {
                self.notice = None;
            }
        }
        false
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        res: &egui::Response,
        scene: &mut Scene,
        mixer: &Compositor,
    ) -> bool {
        let Some(e) = &mut self.edit else {
            return false;
        };
        let Some(view) = mixer
            .mask_view(e.layer.id)
            .filter(|v| v.width > 0 && v.height > 0)
        else {
            return self.cancel(Some("来源没有可用画面，裁剪已取消。"));
        };
        let original = *e.original.get_or_insert(view);
        if let Some(crop) = e.preview {
            // Recheck the actual rendered bitmap before committing. A camera
            // or window may have changed resolution since the last frame.
            if view.source != original.source || view.source_crop(Rect::FULL) != Some(crop) {
                return self.cancel(Some("画面尺寸已变化，裁剪已取消。"));
            }
            ui.weak("裁剪预览 · 应用后保存到当前画幅。原始素材不变，画面外的内容仍在原文件中。");
            if e.apply {
                if let Some(slot) = e.destination(scene) {
                    *slot = crop;
                    return self.cancel(None);
                }
                return self.cancel(Some("图层已变化，裁剪已取消。"));
            }
        } else {
            if view != original {
                return self.cancel(Some("来源画面或图层已变化，请重新框选。"));
            }
            let [w, h] = mixer.size();
            let scale = res.rect.size() / egui::vec2(w as f32, h as f32);
            let area = egui::Rect::from_min_size(
                res.rect.min + scale * egui::vec2(view.left as f32, view.top as f32),
                scale * egui::vec2(view.width as f32, view.height as f32),
            );
            if !e.interact(ui, res, area) {
                return self.cancel(Some("预览尺寸已变化，请重新框选。"));
            }
            let p = ui.painter_at(res.rect);
            paint(&p, area, e.window);
            if let Some(crop) = e.result() {
                ui.weak(format!(
                    "原图千分比 · X {}  Y {}  宽 {}  高 {} · 拖框可移动，拖角可调整范围。",
                    crop.x, crop.y, crop.w, crop.h
                ));
            } else {
                ui.weak(
                    "在边框内拖出保留区域或选择比例。宽高至少为原图的 1%，不能超出原裁剪范围。",
                );
            }
            if e.layer.slideshow().is_some() {
                ui.weak("本次裁剪会应用于轮播中的每张图片，请逐张核对。");
            }
        }
        false
    }
}

impl Edit {
    fn matches(&self, scene: &Scene, canvas: Canvas, id: Option<u32>) -> bool {
        self.scene == scene.id
            && self.canvas == canvas
            && id == Some(self.layer.id)
            && scene.layers.contains(&self.layer)
    }
    fn destination<'a>(&self, scene: &'a mut Scene) -> Option<&'a mut Rect> {
        if self.scene != scene.id {
            return None;
        }
        let layer = scene
            .layers
            .iter_mut()
            .find(|l| **l == self.layer && !l.locked)?;
        Some(&mut layer.layout_mut(self.canvas).crop)
    }
    fn result(&self) -> Option<Rect> {
        let crop = self.original?.source_crop(self.window?)?;
        (crop != self.layer.layout(self.canvas).crop).then_some(crop)
    }
    fn presets(&mut self, ui: &mut egui::Ui) {
        for (label, aspect) in [
            ("匹配图层", self.aspect),
            ("16:9", [16, 9]),
            ("9:16", [9, 16]),
            ("1:1", [1, 1]),
        ] {
            let region = self.original.and_then(|v| v.centred_window(aspect));
            if ui
                .add_enabled(region.is_some(), egui::Button::new(label).small())
                .clicked()
            {
                self.window = region;
            }
        }
        if ui.small_button("重选区域").clicked() {
            self.window = None;
        }
    }

    fn grip(&self, area: egui::Rect, pos: Pos2) -> Option<(Grip, Rect)> {
        let window = self.window?;
        let bounds = overlay::screen(area, window);
        let grip = overlay::hit(bounds, pos).or_else(|| bounds.contains(pos).then_some(MOVE))?;
        Some((grip, window))
    }

    fn interact(&mut self, ui: &egui::Ui, res: &egui::Response, area: egui::Rect) -> bool {
        if res.drag_started_by(PointerButton::Primary)
            && let Some(start) = ui
                .input(|i| i.pointer.press_origin())
                .filter(|&p| area.contains(p))
        {
            self.drag = Some(Drag {
                start,
                area,
                grip: self.grip(area, start),
            });
        }
        if let Some(d) = &self.drag {
            if d.area.size() != area.size() {
                return false;
            }
            if let Some(pos) = res
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                self.window = if let Some((grip, original)) = d.grip {
                    let shift = ui.input(|i| i.modifiers.shift);
                    Some(
                        geometry::solve(original, grip, pos - d.start, area.size(), shift, &[])
                            .bounds,
                    )
                } else {
                    window(d.area, d.start, pos)
                };
            }
        }
        if res.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        }
        if let Some((grip, _)) = self.drag.as_ref().and_then(|d| d.grip) {
            ui.ctx().set_cursor_icon(overlay::cursor(grip));
        } else if let Some(pos) = res.hover_pos().filter(|&p| area.contains(p)) {
            let cursor = self
                .grip(area, pos)
                .map_or(egui::CursorIcon::Crosshair, |(g, _)| overlay::cursor(g));
            ui.ctx().set_cursor_icon(cursor);
        }
        true
    }
}

fn window(area: egui::Rect, from: Pos2, to: Pos2) -> Option<Rect> {
    let chosen = egui::Rect::from_two_pos(from, to).intersect(area);
    if !chosen.is_positive() {
        return None;
    }
    let normalized = |p: Pos2| {
        let v = (p - area.min) / area.size() * f32::from(SCALE);
        (
            v.x.round().clamp(0., SCALE as f32) as u16,
            v.y.round().clamp(0., SCALE as f32) as u16,
        )
    };
    let (x, y) = normalized(chosen.min);
    let (right, bottom) = normalized(chosen.max);
    let (w, h) = (right - x, bottom - y);
    (w >= 10 && h >= 10).then_some(Rect { x, y, w, h })
}

fn paint(p: &egui::Painter, area: egui::Rect, window: Option<Rect>) {
    p.rect_stroke(
        area,
        0.,
        (1.5, Color32::from_rgb(255, 169, 54)),
        egui::StrokeKind::Inside,
    );
    let Some(window) = window else {
        return;
    };
    let b = overlay::screen(area, window);
    for outside in [
        egui::Rect::from_min_max(area.min, Pos2::new(area.right(), b.top())),
        egui::Rect::from_min_max(Pos2::new(area.left(), b.bottom()), area.max),
        egui::Rect::from_min_max(Pos2::new(area.left(), b.top()), b.left_bottom()),
        egui::Rect::from_min_max(b.right_top(), Pos2::new(area.right(), b.bottom())),
    ] {
        p.rect_filled(outside, 0., Color32::from_black_alpha(165));
    }
    let thirds = |x, y| b.min + egui::vec2(b.width() * x, b.height() * y) / 3.;
    for n in [1., 2.] {
        for line in [
            [thirds(n, 0.), thirds(n, 3.)],
            [thirds(0., n), thirds(3., n)],
        ] {
            p.line_segment(line, (1., Color32::from_white_alpha(160)));
        }
    }
    overlay::outline(p, b, true);
}
