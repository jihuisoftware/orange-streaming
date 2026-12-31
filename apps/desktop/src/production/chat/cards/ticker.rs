//! Preview both orientations without advancing the programme or a lease.
use super::*;

pub(super) fn controls(ui: &mut egui::Ui, d: &mut Draft) {
    ui.horizontal_wrapped(|ui| {
        ui.label("显示方式");
        ui.selectable_value(&mut d.direction, None, "信息卡");
        ui.selectable_value(&mut d.direction, Some(Direction::Left), "向左滚动");
        ui.selectable_value(&mut d.direction, Some(Direction::Right), "向右滚动");
    });
    if d.direction.is_some() {
        if d.spec.seconds == 0 {
            d.spec.seconds = 10;
        }
        ui.weak("标题固定，正文滚动一次后自动撤下。两种画幅同时结束。文字较长时请增加显示时长。");
    }
}

pub(super) struct Motion {
    pub direction: Direction,
    graphics: [Graphic; 2],
    started: Instant,
    base_ms: u64,
    duration_ms: u64,
    playing: bool,
    last: Option<u64>,
}

impl Motion {
    pub fn new(direction: Direction, graphics: [Graphic; 2], seconds: u16) -> Self {
        Self {
            direction,
            graphics,
            started: Instant::now(),
            base_ms: 0,
            duration_ms: u64::from(seconds) * 1000,
            playing: true,
            last: None,
        }
    }
    fn position(&self) -> u64 {
        let delta = if self.playing {
            self.started.elapsed().as_millis() as u64
        } else {
            0
        };
        self.base_ms.saturating_add(delta).min(self.duration_ms)
    }
    pub fn update(
        &mut self,
        ui: &mut egui::Ui,
        textures: &mut [(egui::TextureHandle, egui::Rect); 2],
        resolution: Resolution,
    ) {
        let mut ms = self.position();
        if ms == self.duration_ms {
            self.playing = false;
            self.base_ms = ms;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(match self.direction {
                Direction::Left => "向左滚动",
                Direction::Right => "向右滚动",
            });
            if ui
                .button(if self.playing {
                    "暂停预览"
                } else if ms == self.duration_ms {
                    "重播预览"
                } else {
                    "继续预览"
                })
                .clicked()
            {
                if ms == self.duration_ms {
                    ms = 0;
                }
                self.base_ms = ms;
                self.started = Instant::now();
                self.playing = !self.playing;
            }
            if ui
                .add(egui::Slider::new(&mut ms, 0..=self.duration_ms).show_value(false))
                .changed()
            {
                self.playing = false;
                self.base_ms = ms;
            }
            ui.label(format!(
                "{:.1} / {:.1} 秒",
                ms as f64 / 1000.,
                self.duration_ms as f64 / 1000.
            ));
        });
        if self.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
            ms = ms / 40 * 40;
        }
        if self.last == Some(ms) {
            return;
        }
        self.last = Some(ms);
        for ((card, (texture, rect)), canvas) in self
            .graphics
            .iter()
            .zip(textures)
            .zip([Canvas::Landscape, Canvas::Portrait])
        {
            let Some((y, image)) = card.ticker_preview(ms * 48) else {
                continue;
            };
            let (_, height) = resolution.size(canvas);
            rect.min.y = y as f32 / height as f32;
            rect.max.y = (y + image.height()) as f32 / height as f32;
            texture.set(
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            );
        }
    }
}
