use eframe::egui;
use orange_program::canvas::Canvas;
use orange_program::signal::{SAMPLE_RATE, TestPattern};
use std::time::{Duration, Instant};

/// The local draft has no handle to the worker or the room's destinations.
pub(super) struct Panel {
    pub signal: TestPattern,
    canvas: Canvas,
    start: Instant,
    texture: Option<(u64, egui::TextureHandle)>,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            signal: TestPattern::default(),
            canvas: Canvas::Landscape,
            start: Instant::now(),
            texture: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("本地预览");
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                ui.selectable_value(&mut self.canvas, canvas, canvas.label());
            }
        });
        let (w, h) = self.canvas.size();
        let size = [(w / 4) as usize, (h / 4) as usize];
        let tick = self.start.elapsed().as_millis() as u64 / 40;
        let image = || {
            let pixels = self
                .signal
                .preview(self.canvas, tick * u64::from(SAMPLE_RATE) / 25);
            egui::ColorImage::from_rgba_unmultiplied(size, &pixels)
        };
        let (last, texture) = self.texture.get_or_insert_with(|| {
            (
                tick,
                ui.ctx()
                    .load_texture("test-pattern", image(), egui::TextureOptions::LINEAR),
            )
        });
        if *last != tick || texture.size() != size {
            texture.set(image(), egui::TextureOptions::LINEAR);
            *last = tick;
        }
        crate::viewing::programme_texture(ui, texture);
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        ui.checkbox(
            &mut self.signal.tone,
            "推流时加入同步提示音（每秒一次，观众可听到）",
        );
        ui.label("预览静音。底部白条用于核对音画同步。推流画幅按下方各目的地的设置输出。");
        ui.weak("本地校准建议选择仅录制和 MP4，勾选同步提示音，录制至少 10 秒。结束后在场次记录里点击「检测音画同步」。");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_switches_layout_and_tone_is_opt_in_each_time() {
        let ctx = egui::Context::default();
        let mut panel = Panel::new();
        let draw = |panel: &mut Panel, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(720., 640.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
                },
            )
        };
        let click = |panel: &mut Panel, text: &str| {
            let frame = draw(panel, vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.job.text.contains(text)
                    {
                        return Some(t.visual_bounding_rect().center());
                    }
                    None
                })
                .expect("control");
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(panel, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(panel, vec![button(false)]);
        };
        draw(&mut panel, vec![]);
        assert_eq!(panel.texture.as_ref().unwrap().1.size(), [320, 180]);
        click(&mut panel, "竖屏");
        assert_eq!(panel.texture.as_ref().unwrap().1.size(), [180, 320]);
        assert!(!panel.signal.tone);
        click(&mut panel, "同步提示音");
        assert!(panel.signal.tone);
        assert!(!Panel::new().signal.tone);
    }
}
