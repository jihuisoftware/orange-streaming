//! Browse a bounded page of saved layouts. Choosing a tile can only update
//! the editor's preview. This window never has a live worker connection.
use super::{Canvas, Compositor, Deck, Input, Scene, egui, layout::Layout};
use orange_program::{
    scene::{ImageStore, Pictures},
    video::Resolution,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[cfg(test)]
pub(super) mod tests;

const PAGE: usize = 6;
type Result<T> = std::result::Result<T, &'static str>;
type Pair = [egui::ColorImage; 2];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Capture,
    Host,
    Media,
}
impl Filter {
    fn matches(self, s: &Scene) -> bool {
        self == Self::All
            || s.layers.iter().any(|l| {
                matches!(
                    (self, &l.input),
                    (Self::Capture, Input::Capture { .. })
                        | (Self::Host, Input::Avatar { .. })
                        | (Self::Media, Input::Media { .. })
                )
            })
    }
}

fn matches_search(s: &Scene, needle: &str, filter: Filter) -> bool {
    filter.matches(s)
        && (needle.is_empty()
            || s.name.to_lowercase().contains(needle)
            || needle.strip_prefix('#').and_then(|t| t.parse::<u32>().ok()) == Some(s.id))
}

fn render(scene: &Scene, store: &Result<ImageStore>) -> Result<Pair> {
    let pictures = if scene.needs_pictures() {
        store.as_ref().map_err(|s| *s)?.load(scene)?
    } else {
        Pictures::default()
    };
    render_pictures(scene, &pictures)
}

pub(super) fn render_pictures(scene: &Scene, pictures: &Pictures) -> Result<Pair> {
    let draw = |canvas| -> Result<egui::ColorImage> {
        let mut mixer = Compositor::at_resolution(scene, canvas, true, pictures, Resolution::P720)?;
        let size = mixer.size();
        let mut pixels = vec![0; size[0] * size[1] * 4];
        mixer.render(0, &mut pixels);
        Ok(egui::ColorImage::from_rgba_unmultiplied(size, &pixels))
    };
    Ok([draw(Canvas::Landscape)?, draw(Canvas::Portrait)?])
}

struct Job {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<(usize, Result<Pair>)>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
struct Tile {
    scene: Scene,
    images: Option<Result<[egui::TextureHandle; 2]>>,
}
#[derive(Default)]
pub(super) struct Board {
    open: bool,
    frame: Option<u64>,
    page: usize,
    filter: Filter,
    search: String,
    generation: u64,
    tiles: Vec<Tile>,
    job: Option<Job>,
    pub(super) note: Option<&'static str>,
}

impl Board {
    #[cfg(all(test, windows))]
    pub(super) fn loaded(&self, id: u32) -> bool {
        self.tiles
            .iter()
            .any(|t| t.scene.id == id && matches!(t.images, Some(Ok(_))))
    }
    pub(super) fn active(&self, ctx: &egui::Context) -> bool {
        self.open || self.frame == Some(ctx.cumulative_frame_nr())
    }
    pub(super) fn open(&mut self, deck: &Deck) {
        self.search.clear();
        self.filter = Filter::All;
        self.page = deck.selected_index() / PAGE;
        self.note = None;
        self.open = true;
    }
    pub(super) fn close(&mut self) {
        self.open = false;
        self.search.clear();
        self.discard();
    }
    fn discard(&mut self) {
        self.tiles.clear();
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Release);
        }
    }
    fn launch(&mut self, ctx: &egui::Context, items: &[&Scene], store: Result<ImageStore>) {
        self.generation = self.generation.wrapping_add(1);
        let mut work = Vec::with_capacity(items.len());
        for &scene in items {
            let mut layout = scene.clone();
            Layout::default().prepare(&mut layout, false);
            work.push(layout);
            self.tiles.push(Tile {
                scene: scene.clone(),
                images: None,
            });
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let wake = ctx.clone();
        // A worker has at most one page. Full-size source pictures are
        // released before loading the next tile, even with a missing asset.
        let worker = std::thread::Builder::new()
            .name("scene-overview".into())
            .spawn(move || {
                for (index, scene) in work.iter().enumerate() {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let result = render(scene, &store);
                    if cancel.load(Ordering::Acquire) || tx.send((index, result)).is_err() {
                        break;
                    }
                    wake.request_repaint();
                }
            });
        if worker.is_ok() {
            self.job = Some(Job { rx, stop });
        } else {
            for t in &mut self.tiles {
                t.images = Some(Err("无法启动速览，请刷新"));
            }
        }
    }
    fn sync(&mut self, ctx: &egui::Context, items: &[&Scene], store: Result<ImageStore>) {
        if self.tiles.len() != items.len()
            || self.tiles.iter().zip(items).any(|(t, s)| &t.scene != *s)
        {
            self.discard();
        }
        if let Some(job) = &self.job {
            loop {
                match job.rx.try_recv() {
                    Ok((index, pair)) => {
                        if !job.stop.load(Ordering::Acquire) {
                            self.tiles[index].images = Some(pair.map(|pictures| {
                                pictures.map(|img| {
                                    ctx.load_texture(
                                        "saved-layout",
                                        img,
                                        egui::TextureOptions::LINEAR,
                                    )
                                })
                            }));
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.job = None;
                        for tile in &mut self.tiles {
                            tile.images.get_or_insert(Err("速览载入中断，请刷新"));
                        }
                        break;
                    }
                }
            }
        }
        if self.tiles.is_empty() && !items.is_empty() && self.job.is_none() {
            self.launch(ctx, items, store);
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(90));
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        deck: &Deck,
        store: Result<ImageStore>,
        enabled: bool,
    ) -> Option<Scene> {
        if !self.open {
            return None;
        }
        self.frame = Some(ctx.cumulative_frame_nr());
        let mut visible = true;
        let mut choice = None;
        egui::Window::new("场景速览")
            .id(egui::Id::new("saved-scene-board"))
            .default_width(870.)
            .min_width(280.)
            .vscroll(true)
            .open(&mut visible)
            .show(ctx, |ui| {
                choice = self.contents(ui, deck, store.clone(), enabled);
            });
        if !visible {
            self.close();
            return None;
        }
        choice
    }
    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        deck: &Deck,
        store: Result<ImageStore>,
        enabled: bool,
    ) -> Option<Scene> {
        ui.weak("已保存的静态布局 · 蓝色代表采集，橙色代表形象，绿色代表视频。速览不打开设备、不播放声音。");
        ui.label("选择后只更新预览，可能启用该场景已绑定的来源。速览打开时暂停 F9 切场。");
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("场景名或 #编号")
                        .char_limit(48)
                        .desired_width(157.),
                )
                .changed();
            for (filter, name) in [
                (Filter::All, "全部"),
                (Filter::Capture, "含采集"),
                (Filter::Host, "含形象"),
                (Filter::Media, "含媒体"),
            ] {
                changed |= ui
                    .selectable_value(&mut self.filter, filter, name)
                    .changed();
            }
            if ui.button("定位当前预览").clicked() {
                self.open(deck);
                changed = false;
            }
            if ui.button("刷新布局").clicked() {
                self.discard();
            }
            if ui.button("关闭速览").clicked() {
                self.close();
            }
        });
        if !self.open {
            return None;
        }
        if changed {
            self.page = 0;
        }
        let needle = self.search.trim().to_lowercase();
        let entries = deck
            .scenes
            .iter()
            .filter(|s| matches_search(s, &needle, self.filter))
            .collect::<Vec<_>>();
        let pages = entries.len().div_ceil(PAGE);
        self.page = self.page.min(pages.saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.page > 0, egui::Button::new("上一页"))
                .clicked()
            {
                self.page -= 1;
            }
            ui.label(format!(
                "{} 个场景 · {} / {pages}",
                entries.len(),
                (self.page + 1).min(pages)
            ));
            if ui
                .add_enabled(self.page + 1 < pages, egui::Button::new("下一页"))
                .clicked()
            {
                self.page += 1;
            }
            let modifier = if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            };
            ui.weak(format!("速览在前台时按 {modifier} + 1–6 选择本页预览"));
        });
        let start = self.page * PAGE;
        let page = &entries[start..entries.len().min(start + PAGE)];
        let old_generation = self.generation;
        self.sync(ui.ctx(), page, store);
        if entries.is_empty() {
            ui.label("没有匹配的场景，请调整搜索或筛选。");
        }
        if !enabled {
            ui.weak("请先完成当前场景的编辑、保存或文件操作。");
        }
        if let Some(text) = self.note {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        let shortcut = if enabled && old_generation == self.generation {
            shortcut(ui)
        } else {
            None
        };
        let mut selected = None;
        let cols = ((ui.available_width() / 267.) as usize).clamp(1, 3);
        let width =
            (ui.available_width() - ui.spacing().item_spacing.x * (cols - 1) as f32) / cols as f32;
        for (r, row) in self.tiles.chunks(cols).enumerate() {
            ui.horizontal_top(|ui| {
                for (col, tile) in row.iter().enumerate() {
                    let n = r * cols + col;
                    ui.push_id((self.generation, tile.scene.id), |ui| {
                        let current = tile.scene.id == deck.selected;
                        if tile.draw(ui, width, n, current, enabled, shortcut == Some(n)) {
                            selected = Some(tile.scene.clone());
                        }
                    });
                }
            });
        }
        selected
    }
}

fn shortcut(ui: &egui::Ui) -> Option<usize> {
    let ctx = ui.ctx();
    if !ui.is_enabled()
        || ctx.wants_keyboard_input()
        || ctx.is_using_pointer()
        || egui::Popup::is_any_open(ctx)
        || ctx.top_layer_id() != Some(ui.layer_id())
    {
        return None;
    }
    use egui::Key::*;
    ui.input(|i| {
        if !i.focused || i.key_pressed(F9) || i.pointer.any_down() {
            return None;
        }
        let mut presses = i.events.iter().filter_map(|v| {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = v
                && modifiers.command
                && !modifiers.shift
                && !modifiers.alt
                && !(modifiers.mac_cmd && modifiers.ctrl)
            {
                return [Num1, Num2, Num3, Num4, Num5, Num6]
                    .iter()
                    .position(|k| k == key);
            }
            None
        });
        let selected = presses.next()?;
        presses.next().is_none().then_some(selected)
    })
}

impl Tile {
    fn draw(
        &self,
        ui: &mut egui::Ui,
        width: f32,
        n: usize,
        current: bool,
        enabled: bool,
        key: bool,
    ) -> bool {
        let mut frame = egui::Frame::group(ui.style());
        if current {
            frame.stroke = ui.visuals().selection.stroke;
        }
        let mut selected = false;
        frame.show(ui, |ui| {
            ui.vertical(|ui| {
                let w = (width - 18.).max(150.);
                ui.set_width(w);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{}.  {}  ·  #{}",
                            n + 1,
                            self.scene.name,
                            self.scene.id
                        ))
                        .strong(),
                    )
                    .truncate(),
                )
                .on_hover_text(&self.scene.name);
                let h = ((w - ui.spacing().item_spacing.x) / (16. / 9. + 9. / 16.)).min(132.);
                match &self.images {
                    Some(Ok(images)) => {
                        ui.horizontal(|ui| {
                            for (t, aspect) in images.iter().zip([16. / 9., 9. / 16.]) {
                                ui.add(
                                    egui::Image::new(t)
                                        .fit_to_exact_size(egui::vec2(h * aspect, h)),
                                );
                            }
                        });
                    }
                    state => {
                        ui.allocate_ui(egui::vec2(w, h), |ui| {
                            if let Some(Err(e)) = state {
                                ui.colored_label(ui.visuals().warn_fg_color, *e);
                            } else {
                                ui.spinner();
                            }
                        });
                    }
                }
                let sources = self
                    .scene
                    .layers
                    .iter()
                    .filter(|l| l.needs_capture())
                    .count();
                let bound = self
                    .scene
                    .layers
                    .iter()
                    .filter(|l| {
                        l.needs_capture()
                            && matches!(
                                l.input,
                                Input::Capture {
                                    target: Some(_),
                                    ..
                                }
                            )
                    })
                    .count();
                let mut details = format!("{} 层", self.scene.layers.len());
                if sources > 0 {
                    details.push_str(&format!(" · 采集已绑定 {bound}/{sources}"));
                }
                if self.scene.host().is_some() {
                    details.push_str(" · 形象");
                }
                if self.scene.clips().next().is_some() {
                    details.push_str(" · 媒体");
                }
                ui.add(egui::Label::new(details).truncate());
                let can_pick = enabled && !current && matches!(self.images, Some(Ok(_)));
                let label = if current {
                    "当前预览".into()
                } else {
                    format!("选为预览 #{}", self.scene.id)
                };
                let click = ui.add_enabled(can_pick, egui::Button::new(label)).clicked();
                selected = can_pick && (click || key);
            });
        });
        selected
    }
}
