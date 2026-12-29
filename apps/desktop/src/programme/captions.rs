//! Silent local rehearsal with the programme renderer. Sample wording, card
//! position and the page cursor stay in the editor, outside the frozen show.
pub(crate) mod live;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    captions::{Alignment, Cue, Overlay, Style, Theme},
    rundown::{Kind, Rundown},
    scene::card::{Graphic, Position, Spec},
    video::Resolution,
};

#[derive(Default)]
pub(super) struct Editor {
    open: bool,
    canvas: Canvas,
    use_segment: bool,
    progress: u8,
    card: Option<Position>,
    previews: [Option<Preview>; 2],
}
struct Preview {
    style: Style,
    position: Option<Position>,
    speech: String,
    title: String,
    progress: u8,
    texture: egui::TextureHandle,
    page: Option<(usize, usize)>,
}
impl Preview {
    fn render(
        ctx: &egui::Context,
        style: Style,
        canvas: Canvas,
        position: Option<Position>,
        speech: &str,
        title: &str,
        progress: u8,
    ) -> Result<Self, &'static str> {
        let resolution = Resolution::P720;
        let (w, h) = resolution.size(canvas);
        let mut overlay = Overlay::new(canvas, resolution, style)?;
        let mut frame = vec![[58, 79, 106, 255]; (w * h) as usize];
        let image = frame.as_flattened_mut();
        let card = position
            .map(|position| {
                Graphic::build(
                    &Spec {
                        title: "观众提问".into(),
                        text: "新来的朋友想知道，今天的直播分为几个环节？".into(),
                        position,
                        ..Default::default()
                    },
                    canvas,
                    resolution,
                )
            })
            .transpose()?;
        if let Some(card) = &card {
            card.paint(image, 48000, None);
        }
        overlay.paint(
            &Cue::new(speech, title, usize::from(progress), 100),
            image,
            card.as_ref(),
        );
        let data = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], image);
        let texture = ctx.load_texture("caption-rehearsal", data, egui::TextureOptions::LINEAR);
        Ok(Self {
            style,
            position,
            speech: speech.into(),
            title: title.into(),
            progress,
            texture,
            page: overlay.page(),
        })
    }
    fn draw(&self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (bounds, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        ui.painter().image(
            self.texture.id(),
            bounds,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        let stroke = egui::Stroke::new(1_f32, egui::Color32::from_white_alpha(66));
        for margin in [self.style.left, 100 - self.style.right] {
            let x = bounds.left() + width * f32::from(margin) / 100.;
            ui.painter().vline(x, bounds.y_range(), stroke);
        }
    }
}

impl Editor {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, sheet: &mut Rundown, index: usize) -> bool {
        if !sheet.show_captions {
            self.previews = Default::default();
            return false;
        }
        ui.toggle_value(&mut self.open, "字幕排版与预览");
        if !self.open {
            self.previews = Default::default();
            return false;
        }
        let before = sheet.caption_layout;
        ui.push_id("presenter-captions", |ui| {
            ui.group(|ui| {
                self.settings(ui, sheet);
                self.rehearse(ui, sheet, index);
            });
        });
        before != sheet.caption_layout
    }
    fn settings(&mut self, ui: &mut egui::Ui, sheet: &mut Rundown) {
        ui.horizontal_wrapped(|ui| {
            ui.label("调整画幅");
            ui.selectable_value(&mut self.canvas, Canvas::Landscape, "横屏字幕");
            ui.selectable_value(&mut self.canvas, Canvas::Portrait, "竖屏字幕");
        });
        let (style, other, name) = match self.canvas {
            Canvas::Landscape => (
                &mut sheet.caption_layout.landscape,
                &mut sheet.caption_layout.portrait,
                "复制到竖屏字幕",
            ),
            Canvas::Portrait => (
                &mut sheet.caption_layout.portrait,
                &mut sheet.caption_layout.landscape,
                "复制到横屏字幕",
            ),
        };
        ui.push_id(self.canvas.key(), |ui| controls(ui, style));
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(name).clicked() {
                *other = *style;
            }
            if ui.small_button("恢复本画幅默认字幕").clicked() {
                *style = Style::default();
            }
        });
        ui.separator();
    }

    fn rehearse(&mut self, ui: &mut egui::Ui, sheet: &Rundown, index: usize) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("静音预览 · 720p");
            ui.selectable_value(&mut self.use_segment, false, "示例台词");
            ui.add_enabled_ui(
                sheet
                    .items
                    .get(index)
                    .is_some_and(|item| !item.text.trim().is_empty()),
                |ui| {
                    ui.selectable_value(&mut self.use_segment, true, "当前段落");
                },
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("模拟信息卡");
            ui.selectable_value(&mut self.card, None, "无卡片");
            ui.selectable_value(&mut self.card, Some(Position::Upper), "上方卡片");
            ui.selectable_value(&mut self.card, Some(Position::Lower), "下方卡片");
        });
        let segment = sheet
            .items
            .get(index)
            .filter(|item| !item.text.trim().is_empty());
        if segment.is_none() {
            self.use_segment = false;
        }
        let (text, title) = match segment.filter(|_| self.use_segment) {
            Some(item) => (
                item.text.as_str(),
                if item.kind == Kind::Product {
                    item.title.as_str()
                } else {
                    ""
                },
            ),
            None => (
                "欢迎来到直播间。今天我们介绍这款便携水杯，稍后还会回答大家的问题。",
                "随行水杯",
            ),
        };
        ui.add(
            egui::Slider::new(&mut self.progress, 0..=100)
                .text("播报进度")
                .suffix("%"),
        );
        self.compare(
            ui,
            orange_program::captions::live::Settings::launch(sheet.caption_layout),
            text,
            title,
        );
        ui.weak("细线标出左右边距，仅预览可见。字幕会让开信息卡。修改保存在节目单草稿中，下次开播生效。");
    }

    fn compare(
        &mut self,
        ui: &mut egui::Ui,
        settings: orange_program::captions::live::Settings,
        text: &str,
        title: &str,
    ) {
        let mut page_labels = Vec::new();
        let height = ((ui.available_width() - ui.spacing().item_spacing.x) / (16. / 9. + 9. / 16.))
            .clamp(1., 272.);
        ui.horizontal(|ui| {
            for (i, canvas) in [Canvas::Landscape, Canvas::Portrait]
                .into_iter()
                .enumerate()
            {
                let view = settings.view(canvas);
                let style = view.style;
                let text = if view.speech { text } else { "" };
                if self.previews[i].as_ref().is_none_or(|p| {
                    p.style != style
                        || p.progress != self.progress
                        || p.position != self.card
                        || p.speech != text
                        || p.title != title
                }) {
                    match Preview::render(
                        ui.ctx(),
                        style,
                        canvas,
                        self.card,
                        text,
                        title,
                        self.progress,
                    ) {
                        Ok(preview) => self.previews[i] = Some(preview),
                        Err(error) => {
                            self.previews[i] = None;
                            ui.colored_label(ui.visuals().error_fg_color, error);
                            return;
                        }
                    }
                }
                let p = self.previews[i].as_ref().unwrap();
                let (w, h) = canvas.size();
                p.draw(ui, height * w as f32 / h as f32, height);
                if let Some((page, total)) = p.page {
                    page_labels.push(format!("{} 第 {page}/{total} 页", canvas.label()));
                }
            }
        });
        ui.label(page_labels.join(" · "));
    }
}

fn controls(ui: &mut egui::Ui, style: &mut Style) {
    ui.horizontal_wrapped(|ui| {
        ui.label("预设");
        if ui.small_button("大字双行").clicked() {
            *style = Style {
                show_title: style.show_title,
                size: 50,
                lines: 2,
                theme: Theme::Yellow,
                ..Default::default()
            };
        }
        if ui.small_button("留出右下角").clicked() {
            *style = Style {
                show_title: style.show_title,
                left: 7,
                right: 24,
                bottom: 26,
                alignment: Alignment::Left,
                lines: 2,
                ..Default::default()
            };
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::DragValue::new(&mut style.size)
                .range(Style::SIZE)
                .prefix("字号 "),
        );
        ui.selectable_value(&mut style.lines, 1, "单行");
        ui.selectable_value(&mut style.lines, 2, "双行");
        for (value, name) in [
            (Alignment::Left, "靠左"),
            (Alignment::Center, "居中"),
            (Alignment::Right, "靠右"),
        ] {
            ui.selectable_value(&mut style.alignment, value, name);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("边距");
        for (name, field, range) in [
            ("左 ", &mut style.left, Style::SIDE),
            ("右 ", &mut style.right, Style::SIDE),
            ("下 ", &mut style.bottom, Style::BOTTOM),
        ] {
            ui.add(
                egui::DragValue::new(field)
                    .range(range)
                    .prefix(name)
                    .suffix("%"),
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("配色");
        for (theme, name) in [
            (Theme::Classic, "暗底白字"),
            (Theme::Yellow, "深底黄字"),
            (Theme::Paper, "浅底黑字"),
        ] {
            ui.selectable_value(&mut style.theme, theme, name);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut style.show_title, "显示商品标题");
        ui.add_enabled_ui(style.show_title, |ui| {
            ui.add(
                egui::DragValue::new(&mut style.title_size)
                    .range(Style::TITLE_SIZE)
                    .prefix("标题字号 "),
            );
            ui.add(
                egui::DragValue::new(&mut style.title_top)
                    .range(Style::TOP)
                    .prefix("上边距 ")
                    .suffix("%"),
            );
        });
    });
}
