//! Asset-free scene layouts. Files are selected locally and imported by the
//! existing immutable store. Nothing is appended until the operator confirms.
use super::{Canvas, Deck, Input, MAX_SCENES, Scene, egui, host::Host};
use orange_program::scene::ImageStore;
use orange_program::scene::{
    blueprint::{Binding, Blueprint, Page, Role},
    media::Format,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[cfg(test)]
mod tests;

type Load<T> = Result<T, &'static str>;

enum Done {
    Loaded(Blueprint),
    Saved(PathBuf),
    Picked(usize, PathBuf),
    Resolved(Vec<Option<Binding>>),
}

struct Choice {
    enabled: bool,
    name: String,
}

struct Draft {
    layout: Blueprint,
    scenes: Vec<Choice>,
    selected: usize,
    values: Vec<Option<Binding>>,
    labels: Vec<String>,
    paths: Vec<Option<PathBuf>>,
}

impl Draft {
    fn new(layout: Blueprint, space: usize) -> Self {
        let scenes = (0..layout.pages().len())
            .map(|i| Choice {
                enabled: i < space,
                name: format!("布局场景 {}", i + 1),
            })
            .collect();
        let values = layout
            .roles()
            .iter()
            .map(|role| {
                matches!(role, Role::Text | Role::EndMessage).then(|| Binding::Text(String::new()))
            })
            .collect();
        Self {
            labels: vec![String::new(); layout.roles().len()],
            paths: vec![None; layout.roles().len()],
            layout,
            scenes,
            selected: 0,
            values,
        }
    }

    fn chosen(&self) -> Vec<Option<String>> {
        self.scenes
            .iter()
            .map(|s| s.enabled.then(|| s.name.clone()))
            .collect()
    }

    fn check(&self, space: usize) -> Load<usize> {
        let mut n = 0;
        for (item, page) in self.scenes.iter().zip(self.layout.pages()) {
            if item.enabled {
                n += 1;
                Scene::new(1, item.name.clone()).validate()?;
                if page
                    .uses(&self.values)
                    .all(|(_, slot)| self.paths[slot as usize - 1].is_none())
                {
                    page.instantiate(item.name.clone(), &self.values)?;
                }
            }
        }
        if n == 0 {
            return Err("请勾选要追加的场景");
        }
        if n > space {
            return Err("超过当前房间的剩余场景数量，请减少选择");
        }
        for (i, uses) in self.slots().iter().enumerate() {
            if !uses.is_empty() && self.paths[i].is_none() {
                match &self.values[i] {
                    None => return Err("请为所有选中场景填入素材或明确跳过"),
                    Some(Binding::Text(text)) if text.trim().is_empty() => {
                        return Err("请填写本机文字或跳过该项");
                    }
                    _ => (),
                }
            }
        }
        Ok(n)
    }

    fn files(&self) -> Vec<(usize, Role, PathBuf)> {
        self.slots()
            .into_iter()
            .enumerate()
            .filter_map(|(i, uses)| {
                if uses.is_empty() {
                    return None;
                }
                Some((i, self.layout.roles()[i], self.paths[i].clone()?))
            })
            .collect()
    }

    fn slots(&self) -> Vec<Vec<(usize, usize)>> {
        let mut slots = vec![vec![]; self.layout.roles().len()];
        for (i, (choice, page)) in self.scenes.iter().zip(self.layout.pages()).enumerate() {
            if choice.enabled {
                for (layer, n) in page.uses(&self.values) {
                    slots[n as usize - 1].push((i + 1, layer));
                }
            }
        }
        slots
    }

    fn selection(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("选择布局");
            if ui.small_button("全选场景").clicked() {
                for c in &mut self.scenes {
                    c.enabled = true;
                }
            }
            if ui.small_button("清空选择").clicked() {
                for c in &mut self.scenes {
                    c.enabled = false;
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("layout-pages")
            .max_height(132.)
            .show(ui, |ui| {
                for (i, (c, p)) in self.scenes.iter_mut().zip(self.layout.pages()).enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut c.enabled, format!("场景 {}", i + 1));
                            ui.add(
                                egui::TextEdit::singleline(&mut c.name)
                                    .desired_width(140.)
                                    .char_limit(40),
                            );
                            ui.selectable_value(&mut self.selected, i, "看排版");
                            ui.weak(format!(
                                "{} 层 · 待绑定采集 {} · 遮挡 {}",
                                p.layer_count(),
                                p.capture_count(),
                                p.masks()
                            ));
                        });
                    });
                }
            });
        let page = &self.layout.pages()[self.selected];
        ui.weak(format!(
            "场景 {} · 起始位置示意，数字为填入项编号。隐藏层也要核对。",
            self.selected + 1
        ));
        let width = (ui.available_width() - 12.).clamp(200., 480.);
        ui.horizontal(|ui| {
            diagram(ui, page, Canvas::Landscape, width * 0.742);
            diagram(ui, page, Canvas::Portrait, width * 0.235);
        });
    }

    fn fields(&mut self, ui: &mut egui::Ui, deck: &Deck, host: &Host) -> Option<(usize, Role)> {
        let mut pick = None;
        let slots = self.slots();
        ui.strong("填入本机内容");
        egui::ScrollArea::vertical()
            .id_salt("layout-inputs")
            .max_height(305.)
            .show(ui, |ui| {
                for (i, uses) in slots.iter().enumerate() {
                    if uses.is_empty() {
                        continue;
                    }
                    let role = self.layout.roles()[i];
                    let value = &mut self.values[i];
                    let label = &mut self.labels[i];
                    let path = &mut self.paths[i];
                    ui.push_id(i, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("#{} {}", i + 1, role.label()));
                            let (page, layer) = uses[0];
                            ui.weak(format!("场景 {page} 第 {layer} 层 · 共 {} 处", uses.len()))
                                .on_hover_text(
                                    uses.iter()
                                        .map(|(p, n)| format!("场景 {p} 第 {n} 层"))
                                        .collect::<Vec<_>>()
                                        .join(" / "),
                                );
                            if matches!(value, Some(Binding::Omit)) {
                                ui.weak("已跳过");
                                if ui.small_button("恢复填入").clicked() {
                                    *value = if matches!(role, Role::Text | Role::EndMessage) {
                                        Some(Binding::Text(String::new()))
                                    } else {
                                        None
                                    };
                                }
                            } else if ui.small_button("跳过此项").clicked() {
                                *value = Some(Binding::Omit);
                                label.clear();
                                *path = None;
                            }
                        });
                        if matches!(value, Some(Binding::Omit)) {
                            return;
                        }
                        ui.horizontal_wrapped(|ui| {
                            if let Some(Binding::Text(text)) = value {
                                if role == Role::EndMessage {
                                    ui.add(
                                        egui::TextEdit::singleline(text)
                                            .char_limit(32)
                                            .hint_text("输入到时文字，跳过则显示零"),
                                    );
                                } else {
                                    ui.add(
                                        egui::TextEdit::multiline(text)
                                            .desired_rows(1)
                                            .char_limit(120)
                                            .hint_text("输入本地文字，最多 4 行"),
                                    );
                                }
                            } else if role == Role::Presenter {
                                if let Some((digest, name)) = host.layout_choice() {
                                    if ui.button(format!("使用当前形象 · {name}")).clicked()
                                    {
                                        *value = Some(Binding::Presenter(digest.to_owned()));
                                        *label = name.to_owned();
                                    }
                                } else {
                                    ui.weak("请先选择本机形象，或跳过此项。");
                                }
                            } else {
                                if ui.button(format!("选择{}…", role.label())).clicked() {
                                    pick = Some((i, role));
                                }
                                ui.menu_button("沿用房间素材", |ui| {
                                    for s in &deck.scenes {
                                        for l in &s.layers {
                                            if role == Role::Image
                                                && let Some(show) = l.slideshow()
                                            {
                                                for (n, page) in show.slides.iter().enumerate() {
                                                    let title = format!(
                                                        "{} · 图片轮播 #{} · 图 {}",
                                                        s.name,
                                                        l.id,
                                                        n + 1
                                                    );
                                                    if ui.button(&title).clicked() {
                                                        *path = None;
                                                        *label = title;
                                                        *value = Some(Binding::Image(
                                                            page.digest.clone(),
                                                        ));
                                                        ui.close();
                                                    }
                                                }
                                                continue;
                                            }
                                            let binding = match &l.input {
                                                Input::Media { clip }
                                                    if role == Role::Subtitles =>
                                                {
                                                    let Some(t) = &clip.subtitles else { continue };
                                                    Binding::Media(t.file.clone())
                                                }
                                                Input::Media { clip } => {
                                                    Binding::Media(clip.file.clone())
                                                }
                                                Input::Image { digest, .. } => {
                                                    Binding::Image(digest.clone())
                                                }
                                                _ => continue,
                                            };
                                            if !binding.fits(role) {
                                                continue;
                                            }
                                            let title = format!("{} · 图层 #{}", s.name, l.id);
                                            if ui.button(&title).clicked() {
                                                *path = None;
                                                *label = title;
                                                *value = Some(binding);
                                                ui.close();
                                            }
                                        }
                                    }
                                    ui.weak("只列出当前房间内格式匹配的引用。");
                                });
                            }
                            if !label.is_empty() {
                                ui.label(label.as_str());
                            }
                        });
                    });
                }
            });
        pick
    }
}

fn diagram(ui: &mut egui::Ui, page: &Page, canvas: Canvas, w: f32) {
    let (cw, ch) = canvas.size();
    let size = egui::vec2(w, w * ch as f32 / cw as f32);
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(area);
    let [r, g, b] = page.background();
    painter.rect_filled(area, 2., egui::Color32::from_rgb(r, g, b));
    for (index, layout, name, slot) in page.outlines(canvas) {
        if !layout.visible || layout.opacity == 0 {
            continue;
        }
        let bounds = layout.bounds;
        let point =
            |x: u16, y: u16| area.min + size * egui::vec2(f32::from(x), f32::from(y)) / 1000.;
        let rect = egui::Rect::from_min_max(
            point(bounds.x, bounds.y),
            point(bounds.x + bounds.w, bounds.y + bounds.h),
        );
        let colour = if slot.is_some() {
            egui::Color32::from_rgb(255, 175, 86)
        } else {
            egui::Color32::from_rgb(99, 178, 218)
        };
        painter.rect_filled(rect, 0., colour.gamma_multiply(0.15));
        painter.rect_stroke(rect, 0., (1.0, colour), egui::StrokeKind::Inside);
        if rect.height() > 14. && rect.width() > 22. {
            let text = slot.map_or_else(|| format!("{index} {name}"), |n| format!("#{n} {name}"));
            let label = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width().min(78.), 17.));
            let pen = painter.with_clip_rect(rect.intersect(area));
            pen.rect_filled(label, 0., egui::Color32::from_black_alpha(210));
            pen.text(
                label.left_center() + egui::vec2(3., 0.),
                egui::Align2::LEFT_CENTER,
                text,
                egui::FontId::proportional(12.),
                colour,
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    draft: Option<Draft>,
    pending: Option<mpsc::Receiver<Load<Option<Done>>>>,
    status: String,
}

fn import(store: &ImageStore, role: Role, path: &Path) -> Load<Binding> {
    match role {
        Role::Image => store.import_file(path).map(Binding::Image),
        Role::Subtitles => store.import_subtitles(path).map(Binding::Media),
        Role::Audio | Role::Video => {
            if Format::from_path(path)?.video() != (role == Role::Video) {
                return Err("请选择匹配的媒体文件");
            }
            store.import_clip(path).map(Binding::Media)
        }
        _ => Err("请选择对应的本地素材"),
    }
}

impl Panel {
    pub(super) fn active(&self) -> bool {
        self.pending.is_some() || self.draft.is_some()
    }

    fn task(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Load<Option<Done>> + Send + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status.clear();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn pick(&mut self, ctx: &egui::Context, slot: usize, role: Role) {
        self.task(ctx, move || {
            let extensions: &[&str] = match role {
                Role::Image => &["png", "jpg", "jpeg"],
                Role::Video => &["mp4"],
                Role::Audio => &["wav", "m4a", "mp3"],
                Role::Subtitles => &["srt"],
                _ => return Ok(None),
            };
            let Some(file) = rfd::FileDialog::new()
                .add_filter(role.label(), extensions)
                .pick_file()
            else {
                return Ok(None);
            };
            Ok(Some(Done::Picked(slot, file)))
        });
    }

    fn save(&mut self, ctx: &egui::Context, scenes: Vec<Scene>) {
        self.task(ctx, move || {
            let layout = Blueprint::from_scenes(&scenes)?;
            let Some(path) = rfd::FileDialog::new()
                .add_filter("纯布局", &["orange-layout"])
                .set_file_name("studio.orange-layout")
                .save_file()
            else {
                return Ok(None);
            };
            layout.save(&path)?;
            Ok(Some(Done::Saved(path)))
        });
    }

    fn commit(&mut self, deck: &mut Deck, values: Vec<Option<Binding>>) -> bool {
        let Some(d) = &self.draft else { return false };
        match d.layout.append(deck, &d.chosen(), &values) {
            Ok(count) => {
                self.draft = None;
                self.status = format!("已追加 {count} 个场景，请预览并核对素材。");
                true
            }
            Err(why) => {
                self.status = why.into();
                false
            }
        }
    }

    fn confirm(&mut self, ctx: &egui::Context, deck: &mut Deck, store: Load<ImageStore>) -> bool {
        let Some(d) = &self.draft else {
            return false;
        };
        let jobs = d.files();
        let mut values = d.values.clone();
        if jobs.is_empty() {
            return self.commit(deck, values);
        }
        // The picker records a path only. Cancelling the form or omitting a
        // page never copies its selected files into the local media store.
        self.task(ctx, move || {
            let store = store?;
            for (i, role, path) in jobs {
                values[i] = Some(import(&store, role, &path)?);
            }
            Ok(Some(Done::Resolved(values)))
        });
        false
    }

    fn poll(&mut self, deck: &mut Deck) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("纯布局任务中断"),
            Err(mpsc::TryRecvError::Empty) => return false,
        };
        self.pending = None;
        match result {
            Ok(Some(Done::Loaded(layout))) => {
                self.draft = Some(Draft::new(
                    layout,
                    MAX_SCENES.saturating_sub(deck.scenes.len()),
                ))
            }
            Ok(Some(Done::Saved(path))) => {
                self.status = format!("已保存纯布局 · {}", path.display())
            }
            Ok(Some(Done::Picked(i, file))) => {
                if let Some(d) = &mut self.draft
                    && i < d.values.len()
                {
                    d.labels[i] = file
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    d.values[i] = None;
                    d.paths[i] = Some(file);
                }
            }
            Ok(Some(Done::Resolved(values))) => return self.commit(deck, values),
            Ok(None) => (),
            Err(e) => self.status = e.into(),
        }
        false
    }

    fn buttons(&mut self, ui: &mut egui::Ui, deck: &Deck, space: usize) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("导出当前纯布局").clicked() {
                self.save(ui.ctx(), vec![deck.current().clone()]);
            }
            if ui.button("导出全部纯布局").clicked() {
                self.save(ui.ctx(), deck.scenes.clone());
            }
            if ui.button("导入纯布局…").clicked() {
                self.task(ui.ctx(), || {
                    let selected = rfd::FileDialog::new()
                        .add_filter("纯布局", &["orange-layout"])
                        .pick_file();
                    selected
                        .map(|file| Blueprint::open(&file).map(Done::Loaded))
                        .transpose()
                });
            }
            let current = ui.button("套用当前布局…").clicked();
            let sample = ui.button("试用三场布局").clicked();
            if current || sample {
                self.status.clear();
                let result = if current {
                    Blueprint::from_scenes(std::slice::from_ref(deck.current()))
                } else {
                    Blueprint::parse(include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../assets/templates/StudioSet.orange-layout"
                    )))
                };
                match result {
                    Ok(t) => self.draft = Some(Draft::new(t, space)),
                    Err(e) => self.status = e.into(),
                }
            }
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        deck: &mut Deck,
        enabled: bool,
        store: Load<ImageStore>,
        host: &Host,
    ) -> bool {
        if !self.open {
            return false;
        }
        let mut appended = self.poll(deck);
        let space = MAX_SCENES.saturating_sub(deck.scenes.len());
        ui.group(|ui| {
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            if self.pending.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("正在处理纯布局或本机素材…");
                });
            } else if self.draft.is_some() {
                appended = self.review(ui, deck, enabled, store, host);
            } else {
                ui.weak("只保存排版、颜色、效果和播放设置。隐藏图层也保留排版。");
                ui.weak("不含素材、场景名、文案、形象版本、采集绑定和字幕文件。");
                ui.add_enabled_ui(enabled, |ui| self.buttons(ui, deck, space));
            }
        });
        appended
    }

    fn review(
        &mut self,
        ui: &mut egui::Ui,
        deck: &mut Deck,
        enabled: bool,
        store: Load<ImageStore>,
        host: &Host,
    ) -> bool {
        let Some(d) = &mut self.draft else {
            return false;
        };
        d.selection(ui);
        let pick = d.fields(ui, deck, host);
        ui.weak("同一编号只填一次。跳过会移除对应图层或字幕。");
        ui.weak("媒体从头播放，默认静音。采集需重新绑定，请复核遮挡和动效。");
        let result = d.check(MAX_SCENES.saturating_sub(deck.scenes.len()));
        if let Err(why) = result {
            ui.weak(why);
        }
        let (accept, cancel) = ui
            .horizontal_wrapped(|ui| {
                let button = egui::Button::new("确认追加所选场景");
                let accept = ui.add_enabled(enabled && result.is_ok(), button).clicked();
                (accept, ui.button("取消套用").clicked())
            })
            .inner;
        if accept {
            return self.confirm(ui.ctx(), deck, store);
        }
        if cancel {
            self.draft = None;
            self.status.clear();
        } else if let Some((i, r)) = pick {
            self.pick(ui.ctx(), i, r);
        }
        false
    }
}
