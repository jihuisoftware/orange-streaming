//! Replace any subset of one room image's occurrences as a single draft edit.
//! Only the explicit final confirmation may add bytes to the local library.
use super::{Deck, Input, Scene, board, egui, layout::Layout};
use orange_program::scene::{
    ImageStore,
    reuse::replace::{self, Reference, StagedImage},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, mpsc},
};

#[cfg(test)]
mod tests;

type Pair = [egui::ColorImage; 2];
type Textures = [egui::TextureHandle; 2];
type Result<T> = std::result::Result<T, String>;

pub(super) fn available(deck: &Deck) -> bool {
    replace::references(deck).any(|(_, layer, _)| !layer.locked)
}

pub(super) enum Action {
    Review,
    Cancel,
    Apply(Deck),
}

struct Row {
    key: Reference,
    label: String,
    locked: bool,
    hidden: bool,
    mask: bool,
    overlay: bool,
}

struct Review {
    before: Option<Textures>,
    after: Textures,
}

enum Done {
    Picked(Option<StagedImage>),
    Checked(Option<Pair>, Pair),
    Saved,
}

pub(super) struct Panel {
    base: Deck,
    lifetime: Arc<()>,
    images: BTreeMap<String, Vec<Row>>,
    source: String,
    chosen: BTreeSet<Reference>,
    focus: Option<Reference>,
    candidate: Option<StagedImage>,
    preview: Option<Review>,
    job: Option<mpsc::Receiver<Result<Done>>>,
    saving: bool,
    error: String,
}

fn layout(scene: &Scene, focus: Reference) -> Scene {
    let mut scene = scene.clone();
    // Use the same device-free stand-ins as the scene overview. Rotating a
    // temporary copy to its inspected page keeps every mask donor present.
    Layout::default().prepare(&mut scene, false);
    if scene.id == focus.scene
        && let Some(index) = focus.page.checked_sub(1)
        && let Some(layer) = scene.layers.iter_mut().find(|l| l.id == focus.layer)
        && let Input::Slideshow { show } = &mut layer.input
    {
        show.slides.rotate_left(index);
    }
    scene
}

fn render(store: &ImageStore, scene: &Scene, staged: Option<&StagedImage>) -> Result<Pair> {
    let pictures = store.load_staged(scene, staged)?;
    Ok(board::render_pictures(scene, &pictures)?)
}

fn pictures(ui: &mut egui::Ui, images: &Textures, width: f32) {
    for image in images {
        let size = image.size_vec2();
        let scale = (width / size.x).min(192. / size.y).min(1.);
        ui.image((image.id(), size * scale));
    }
}

impl Panel {
    pub(super) fn new(deck: &Deck, selected: Option<u32>) -> Option<Self> {
        deck.validate().ok()?;
        let mut images = BTreeMap::<String, Vec<Row>>::new();
        let mut preferred = None;
        for (key, layer, digest) in replace::references(deck) {
            let scene = deck.scenes.iter().find(|s| s.id == key.scene)?;
            let page = if key.page == 0 {
                String::new()
            } else {
                format!(" · 第 {} 张", key.page)
            };
            let label = format!("{} #{} · 图层 {}{page}", scene.name, key.scene, key.layer);
            let row = Row {
                key,
                label,
                locked: layer.locked,
                hidden: !layer.landscape.visible && !layer.portrait.visible,
                mask: !scene.masks_for(layer).is_empty(),
                overlay: layer.overlay,
            };
            if !layer.locked {
                let rank = if key.scene != deck.selected {
                    0
                } else if Some(key.layer) == selected {
                    2
                } else {
                    1
                };
                if preferred.as_ref().is_none_or(|(score, _, _)| rank > *score) {
                    preferred = Some((rank, key, digest.to_owned()));
                }
            }
            images.entry(digest.to_owned()).or_default().push(row);
        }
        let (_, key, source) = preferred?;
        Some(Self {
            base: deck.clone(),
            lifetime: Arc::new(()),
            images,
            source,
            chosen: BTreeSet::from([key]),
            focus: Some(key),
            candidate: None,
            preview: None,
            job: None,
            saving: false,
            error: String::new(),
        })
    }

    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Result<Done> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        self.error.clear();
        match std::thread::Builder::new()
            .name("room-image-review".into())
            .spawn(move || {
                let _ = tx.send(work());
                wake.request_repaint();
            }) {
            Ok(_) => self.job = Some(rx),
            Err(_) => {
                self.saving = false;
                self.error = "无法启动图片处理任务。".into();
            }
        }
    }
    fn proposal(&self) -> Result<Deck> {
        let image = self.candidate.as_ref().ok_or("请先选择新图片。")?;
        replace::propose(&self.base, &self.source, image.digest(), &self.chosen)
    }

    fn check(&mut self, ctx: &egui::Context, store: ImageStore) -> Result<()> {
        self.preview = None;
        let proposed = self.proposal()?;
        let focus = self
            .focus
            .filter(|key| self.chosen.contains(key))
            .ok_or("请勾选要检查的图片。")?;
        let before = self
            .base
            .scenes
            .iter()
            .find(|s| s.id == focus.scene)
            .ok_or("场景已变化。")?;
        let original = layout(before, focus);
        let changed = proposed
            .scenes
            .iter()
            .zip(&self.base.scenes)
            .filter(|(after, before)| after != before)
            .map(|(after, _)| layout(after, focus))
            .collect::<Vec<_>>();
        let image = self.candidate.clone().ok_or("请先选择新图片。")?;
        let panel = Arc::downgrade(&self.lifetime);
        self.start(ctx, move || {
            let mut preview = None;
            for scene in changed {
                // Closing the panel abandons the rest of a large room scan.
                if panel.upgrade().is_none() {
                    return Err("已取消换图。".into());
                }
                let loaded = store
                    .load_staged(&scene, Some(&image))
                    .map_err(|e| format!("场景「{}」 · {e}", scene.name))?;
                if scene.id == focus.scene {
                    preview = Some(board::render_pictures(&scene, &loaded)?);
                }
            }
            let after = preview.ok_or("没有可替换的图片。")?;
            Ok(Done::Checked(render(&store, &original, None).ok(), after))
        });
        Ok(())
    }
    fn receive(&mut self, ctx: &egui::Context) -> Option<Action> {
        let result = match self.job.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("图片处理任务中断。".into()),
            Ok(result) => result,
        };
        self.job = None;
        self.saving = false;
        match result {
            Err(reason) => self.error = reason,
            Ok(Done::Picked(Some(image))) => {
                if image.digest() == self.source {
                    self.error = "新旧图片内容相同，请重新选择。".into();
                } else {
                    self.candidate = Some(image);
                }
            }
            Ok(Done::Picked(None)) => {}
            Ok(Done::Checked(before, after)) => {
                let textures = |pair: Pair| {
                    pair.map(|v| {
                        ctx.load_texture("room-image-check", v, egui::TextureOptions::LINEAR)
                    })
                };
                self.preview = Some(Review {
                    before: before.map(textures),
                    after: textures(after),
                });
            }
            Ok(Done::Saved) => match self.proposal() {
                Ok(deck) => return Some(Action::Apply(deck)),
                Err(reason) => self.error = reason,
            },
        }
        None
    }
    fn choose(&mut self, ui: &mut egui::Ui, store: &ImageStore) {
        let old = self.source.clone();
        egui::ComboBox::from_id_salt("room-image-source")
            .selected_text(format!(
                "原图 · {} · {} 处",
                self.images[&old][0].label,
                self.images[&old].len()
            ))
            .show_ui(ui, |ui| {
                for (key, rows) in &self.images {
                    ui.selectable_value(
                        &mut self.source,
                        key.clone(),
                        format!("{} · {} 处 · {}", rows[0].label, rows.len(), &key[..8]),
                    );
                }
            });
        if old != self.source {
            self.chosen.clear();
            self.focus = None;
            self.preview = None;
            self.candidate = None;
            self.error.clear();
        }
        let rows = &self.images[&self.source];
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("选中全部未锁定引用").clicked() {
                self.chosen = rows.iter().filter(|r| !r.locked).map(|r| r.key).collect();
                changed = true;
            }
            if ui.button("仅选当前场景").clicked() {
                self.chosen = rows
                    .iter()
                    .filter(|r| !r.locked && r.key.scene == self.base.selected)
                    .map(|r| r.key)
                    .collect();
                changed = true;
            }
            if ui.button("清空换图选择").clicked() {
                self.chosen.clear();
                changed = true;
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("image-uses")
            .max_height(190.)
            .show(ui, |ui| {
                for r in rows {
                    ui.push_id((r.key.scene, r.key.layer, r.key.page), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut selected = self.chosen.contains(&r.key);
                            if ui
                                .add_enabled(
                                    !r.locked,
                                    egui::Checkbox::new(&mut selected, &r.label),
                                )
                                .changed()
                            {
                                if selected {
                                    self.chosen.insert(r.key);
                                    self.focus = Some(r.key);
                                } else {
                                    self.chosen.remove(&r.key);
                                }
                                changed = true;
                            }
                            if selected && ui.radio(self.focus == Some(r.key), "预览此处").clicked()
                            {
                                self.focus = Some(r.key);
                                changed = true;
                            }
                            if r.locked {
                                ui.weak("已锁定");
                            }
                            if r.hidden {
                                ui.weak("两画幅隐藏");
                            }
                            if r.overlay {
                                ui.weak("净版隐藏");
                            }
                            if r.mask {
                                ui.weak("含遮挡");
                            }
                        })
                    });
                }
            });
        if changed {
            if !self.focus.is_some_and(|k| self.chosen.contains(&k)) {
                self.focus = self.chosen.first().copied();
            }
            self.preview = None;
            self.error.clear();
        }
        let scenes = self.chosen.iter().map(|k| k.scene).collect::<BTreeSet<_>>();
        let hidden = rows
            .iter()
            .filter(|r| r.hidden && self.chosen.contains(&r.key))
            .count();
        ui.strong(format!(
            "选中 {} 个场景 · {} 处 · 含 {hidden} 处两画幅隐藏",
            scenes.len(),
            self.chosen.len()
        ));
        let mut file = false;
        let mut local = None;
        ui.horizontal_wrapped(|ui| {
            file = ui.button("选择新图片…").clicked();
            if self.images.len() > 1 {
                ui.menu_button("使用房间图片", |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("replacement-options")
                        .max_height(260.)
                        .show(ui, |ui| {
                            for (key, items) in &self.images {
                                if key != &self.source && ui.button(&items[0].label).clicked() {
                                    local = Some(key.clone());
                                    ui.close();
                                }
                            }
                        });
                });
            }
        });
        if file || local.is_some() {
            self.preview = None;
            self.candidate = None;
            let store = store.clone();
            self.start(ui.ctx(), move || {
                let staged = if let Some(key) = local {
                    Some(store.stage_existing(&key)?)
                } else {
                    rfd::FileDialog::new()
                        .add_filter("PNG / JPEG", &["png", "jpg", "jpeg"])
                        .pick_file()
                        .map(|path| StagedImage::read(&path))
                        .transpose()?
                };
                Ok(Done::Picked(staged))
            });
        }
        if let Some(image) = &self.candidate {
            let (w, h) = image.size();
            ui.label(format!("新图 · {w} × {h} · {}", &image.digest()[..8]));
        }
        if ui
            .add_enabled(
                self.job.is_none() && self.candidate.is_some() && !self.chosen.is_empty(),
                egui::Button::new("检查并预览换图"),
            )
            .clicked()
            && let Err(reason) = self.check(ui.ctx(), store.clone())
        {
            self.error = reason;
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        deck: &Deck,
        store: std::result::Result<ImageStore, &'static str>,
    ) -> Action {
        if deck != &self.base {
            return Action::Cancel;
        }
        if let Some(done) = self.receive(ui.ctx()) {
            return done;
        }
        ui.heading("批量换图");
        ui.weak("仅修改本房间草稿。锁定项不参与。应用后请重新核对裁剪和遮挡。");
        if !self.saving
            && (ui.button("取消换图").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            return Action::Cancel;
        }
        let Ok(store) = store else {
            ui.colored_label(ui.visuals().error_fg_color, "无法访问本机图片库。");
            return Action::Review;
        };
        ui.add_enabled_ui(self.job.is_none(), |ui| self.choose(ui, &store));
        if let Some(review) = &self.preview {
            ui.weak("静态起始布局 · 轮播定位到所选页。采集、视频和角色使用占位色块。");
            ui.columns(2, |cols| {
                cols[0].strong("替换前");
                cols[1].strong("替换后");
                let width = cols[0].available_width().max(1.);
                if let Some(before) = &review.before {
                    pictures(&mut cols[0], before, width);
                } else {
                    cols[0].weak("原布局无法读取，可检查替换后的结果。");
                }
                pictures(&mut cols[1], &review.after, width);
            });
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new("确认应用换图"))
                .clicked()
                && let Some(image) = self.candidate.clone()
            {
                self.saving = true;
                self.start(ui.ctx(), move || {
                    image.save(&store)?;
                    Ok(Done::Saved)
                });
            }
        }
        if self.job.is_some() {
            ui.spinner();
            ui.label(if self.saving {
                "正在保存新图片…"
            } else {
                "正在读取并核对图片…"
            });
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.separator();
        Action::Review
    }
}
