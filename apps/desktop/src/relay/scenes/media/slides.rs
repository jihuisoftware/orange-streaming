//! Batch selection runs off the editor thread. A completed batch is
//! applied to one matching layer in one undoable draft change.
use super::super::motion::Timeline;
use super::{Imported, Input, Load, Media, PathBuf, Scene, egui};
use orange_program::scene::{
    motion::Clock,
    slideshow::{DURATION_MS, End, MAX_SLIDES, Show, Slide},
};

pub(super) struct Batch {
    original: Option<Show>,
    replacement: Option<usize>,
    images: Vec<String>,
}
impl Batch {
    pub(super) fn apply(
        self,
        scene: &mut Scene,
        layer: Option<u32>,
    ) -> Load<(u32, usize, Option<u32>)> {
        let mut next = scene.clone();
        let id = match (layer, self.original) {
            (None, None) => next.add(Input::Slideshow {
                show: Show::default(),
            })?,
            (Some(id), Some(original))
                if scene
                    .layers
                    .iter()
                    .any(|l| l.id == id && !l.locked && l.slideshow() == Some(&original)) =>
            {
                id
            }
            _ => return Err("轮播图层已更改或锁定，未应用所选图片"),
        };
        let dest = next
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("图片轮播图层已删除")?;
        let Input::Slideshow { show } = &mut dest.input else {
            return Err("需要图片轮播图层");
        };
        let selected = self.replacement.unwrap_or(show.slides.len());
        if let Some(index) = self.replacement {
            if self.images.len() != 1 {
                return Err("替换时请选择一张图片");
            }
            show.slides.get_mut(index).ok_or("所选图片已移除")?.digest =
                self.images.into_iter().next().unwrap();
        } else {
            let duration_ms = show.slides.last().map_or(3000, |s| s.duration_ms);
            show.slides
                .extend(self.images.into_iter().map(|digest| Slide {
                    digest,
                    duration_ms,
                }));
        }
        // Inspect the replacement or the first appended page under all
        // scene masks. A new automatic show rehearses from the beginning.
        let at = (layer.is_some() || show.start_paused).then(|| show.start_ms(selected));
        next.validate()?;
        *scene = next;
        Ok((id, selected, at))
    }
}

impl Media {
    pub(in crate::relay::scenes) fn pick_slides(
        &mut self,
        ctx: &egui::Context,
        scene: u32,
        layer: Option<(u32, Show)>,
        replacement: Option<usize>,
    ) {
        self.slides_with(ctx, scene, layer, replacement, move || {
            let dialog = rfd::FileDialog::new().add_filter("PNG / JPEG", &["png", "jpg", "jpeg"]);
            if replacement.is_some() {
                dialog.pick_file().map(|file| vec![file])
            } else {
                dialog.pick_files()
            }
        })
    }

    pub(in crate::relay::scenes) fn slides_with(
        &mut self,
        ctx: &egui::Context,
        scene: u32,
        layer: Option<(u32, Show)>,
        replacement: Option<usize>,
        pick: impl FnOnce() -> Option<Vec<PathBuf>> + Send + 'static,
    ) {
        self.start_import(
            ctx,
            scene,
            layer.as_ref().map(|(id, _)| *id),
            move |store| {
                let Some(paths) = pick() else { return Ok(None) };
                let original = layer.map(|(_, s)| s);
                if replacement.is_none()
                    && original.as_ref().map_or(0, |s| s.slides.len()) + paths.len() > MAX_SLIDES
                {
                    return Err("每个场景最多使用 24 张轮播图片");
                }
                let images = store?.import_images(&paths)?;
                Ok(Some(Imported::Slides(Batch {
                    original,
                    replacement,
                    images,
                })))
            },
        );
    }

    pub(in crate::relay::scenes) fn slide_controls(
        &mut self,
        ui: &mut egui::Ui,
        scene: u32,
        id: u32,
        show: &mut Show,
        time: &mut Timeline,
    ) {
        let count = show.slides.len();
        if count == 0 {
            return;
        }
        let mut index = match self.slide_selection {
            Some((s, l, n)) if (s, l) == (scene, id) => n.min(count - 1),
            _ => 0,
        };
        let mut seek = false;
        ui.push_id(("slide-editor", scene, id), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("图片轮播 · {count} 张"));
                ui.label(format!("一轮 {:.1} 秒", show.duration_ms() as f32 / 1000.));
                if ui.small_button("预演图片轮播").clicked() {
                    time.play(0);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut show.end, End::Loop, "循环翻页");
                ui.selectable_value(&mut show.end, End::Hold, "停在末张");
                ui.selectable_value(&mut show.end, End::Hide, "播完隐藏");
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut show.stretch, "拉伸填满");
                ui.checkbox(&mut show.start_paused, "上场时暂停")
                    .on_hover_text(
                        "播出时停在第一张，可手动翻页或继续自动播放。草稿仍可完整预演。",
                    );
            });
            let (Clock::Inspect(at) | Clock::Running(at)) = time.clock();
            if let Some(pos) = show.at(at) {
                if pos.hidden {
                    ui.weak("预演已结束，当前隐藏");
                } else {
                    ui.weak(format!("预演第 {} 张 · 点编号定位并编辑", pos.index + 1));
                }
            }
            ui.horizontal_wrapped(|ui| {
                for n in 0..count {
                    seek |= ui
                        .selectable_value(&mut index, n, format!("图 {}", n + 1))
                        .clicked();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let duration = &mut show.slides[index].duration_ms;
                seek |= ui
                    .add(
                        egui::DragValue::new(duration)
                            .range(DURATION_MS)
                            .speed(50.)
                            .prefix(format!("图 {} 停留 ", index + 1))
                            .suffix(" ms"),
                    )
                    .changed();
                for seconds in [1, 3, 5] {
                    seek |= ui
                        .selectable_value(duration, seconds * 1000, format!("{seconds} 秒"))
                        .changed();
                }
                let duration_ms = *duration;
                if ui.small_button("全部同长").clicked() {
                    for s in &mut show.slides {
                        s.duration_ms = duration_ms;
                    }
                    seek = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(index > 0, egui::Button::new("图片前移").small())
                    .clicked()
                {
                    show.slides.swap(index, index - 1);
                    index -= 1;
                    seek = true;
                }
                if ui
                    .add_enabled(index + 1 < count, egui::Button::new("图片后移").small())
                    .clicked()
                {
                    show.slides.swap(index, index + 1);
                    index += 1;
                    seek = true;
                }
                if ui
                    .add_enabled(count > 1, egui::Button::new("移除本张").small())
                    .clicked()
                {
                    show.slides.remove(index);
                    index = index.min(count - 2);
                    seek = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && show.slides.len() < MAX_SLIDES,
                        egui::Button::new("追加图片…"),
                    )
                    .clicked()
                {
                    self.pick_slides(ui.ctx(), scene, Some((id, show.clone())), None);
                }
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("替换本张…"))
                    .clicked()
                {
                    self.pick_slides(ui.ctx(), scene, Some((id, show.clone())), Some(index));
                }
            });
        });
        self.slide_selection = Some((scene, id, index));
        if seek {
            time.inspect(show.start_ms(index));
        }
    }
}
