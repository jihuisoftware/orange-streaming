mod fade;
mod review;
mod seek;
mod slides;
mod trim;
use eframe::egui;
use orange_capture::player::Players;
use orange_program::canvas::Canvas;
use orange_program::scene::media::{Clip, Format, MediaFile, Playback, Sends, Transport};
use orange_program::scene::subtitles::{MAX_SHIFT, Subtitles};
use orange_program::scene::{Deck, ImageStore, Input, Layer, MAX_SCENES, Pictures, Rect, Scene};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

type Load<T> = Result<T, &'static str>;
struct Import {
    scene: u32,
    layer: Option<u32>,
    result: Receiver<Load<Option<Imported>>>,
}
enum Imported {
    Image(String),
    Slides(slides::Batch),
    Media(MediaFile),
    Subtitles {
        video: MediaFile,
        previous: Option<MediaFile>,
        file: MediaFile,
    },
}
enum Transfer {
    Exported(PathBuf),
    Imported(Scene),
}

/// At most one decode at a time. A slow load for the previous selection
/// cannot attach a texture to a different scene.
pub(super) struct Media {
    pub(super) layouts: super::layouts::Panel,
    players: Players,
    review: review::Review,
    trim: trim::Editor,
    trial: Option<(u32, orange_program::scene::media::Trim)>,
    seek: seek::Panel,
    slide_selection: Option<(u32, u32, usize)>,
    redraw: bool,
    pub audition: super::audition::Audition,
    pub independent: bool,
    scene: Option<u32>,
    unavailable: bool,
    store: Load<ImageStore>,
    import: Option<Import>,
    import_error: Option<&'static str>,
    loading: Option<Receiver<Load<Pictures>>>,
    keys: Vec<String>,
    pictures: Load<Pictures>,
    reload: bool,
    transfer: Option<Receiver<Load<Option<Transfer>>>>,
    notice: String,
}
impl Media {
    pub fn new(store: Load<ImageStore>) -> Self {
        Self {
            layouts: Default::default(),
            players: Players::default(),
            review: Default::default(),
            trim: Default::default(),
            trial: None,
            seek: Default::default(),
            slide_selection: None,
            redraw: false,
            audition: Default::default(),
            independent: false,
            scene: None,
            unavailable: false,
            store,
            import: None,
            import_error: None,
            loading: None,
            keys: vec![],
            pictures: Ok(Pictures::default()),
            reload: false,
            transfer: None,
            notice: String::new(),
        }
    }
    pub fn transferring(&self) -> bool {
        self.import.is_some() || self.transfer.is_some() || self.layouts.active()
    }
    pub fn busy(&self) -> bool {
        self.transferring() || self.loading.is_some()
    }
    pub(super) fn transfer_with(
        &mut self,
        ctx: &egui::Context,
        export: Option<Scene>,
        select: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        self.transfer_task(ctx, move |store| {
            select()
                .map(|path| match export {
                    Some(scene) => store?
                        .export_scene(&scene, &path)
                        .map(|_| Transfer::Exported(path)),
                    None => store?.import_scene(&path).map(Transfer::Imported),
                })
                .transpose()
        });
    }
    fn transfer_task(
        &mut self,
        ctx: &egui::Context,
        task: impl FnOnce(Load<ImageStore>) -> Load<Option<Transfer>> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let store = self.store.clone();
        let (tx, rx) = mpsc::channel();
        self.transfer = Some(rx);
        self.notice.clear();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(task(store));
            ctx.request_repaint();
        });
    }
    pub fn bundles(
        &mut self,
        ui: &mut egui::Ui,
        deck: &mut Deck,
        exportable: bool,
        ready: bool,
        host: &super::host::Host,
    ) {
        if let Some(rx) = &self.transfer {
            let result = match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Disconnected) => Err("场景包处理已中断"),
                Err(TryRecvError::Empty) => {
                    ui.label("正在处理场景包…");
                    return;
                }
            };
            self.transfer = None;
            match result {
                Ok(Some(Transfer::Exported(path))) => {
                    self.notice = format!("已导出：{}", path.display())
                }
                Ok(Some(Transfer::Imported(scene))) => match deck.append(scene) {
                    Ok(()) => {
                        self.reload = true;
                        self.notice = "已追加为新场景，未切换当前直播。请预览并核对提示音。".into();
                    }
                    Err(e) => self.import_error = Some(e),
                },
                Err(e) => self.import_error = Some(e),
                Ok(None) => {}
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.busy() && deck.scenes.len() < MAX_SCENES,
                    egui::Button::new("添加绿幕示例"),
                )
                .on_hover_text(
                    "追加一个带小橘循环视频、抠像、图文和横竖屏布局的新场景。无需摄像头或模型。",
                )
                .clicked()
            {
                self.transfer_task(ui.ctx(), |store| {
                    let data = include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../assets/templates/OrangeLive.orange-scene"
                    ));
                    store?
                        .import_scene_from(&data[..])
                        .map(Transfer::Imported)
                        .map(Some)
                });
            }
            let dawn: &[u8] = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/templates/OrangeDawn.orange-scene"
            ));
            let moon: &[u8] = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/templates/Moonlight.orange-scene"
            ));
            for (timer, title, hint, data) in [
                (
                    false,
                    "添加动效示例",
                    "橘色日出 · 静音暖场，分别设置横竖屏动效，无需摄像头。",
                    dawn,
                ),
                (
                    true,
                    "添加倒计时暖场",
                    "橘色日出与 60 秒画面倒计时。可改时长，默认不会切场或下播。",
                    dawn,
                ),
                (
                    false,
                    "添加光影暖场",
                    "月光电台 · 可编辑的发光月亮、浮云和标题。静音，不自动切场。",
                    moon,
                ),
            ] {
                if ui
                    .add_enabled(
                        !self.busy() && deck.scenes.len() < MAX_SCENES,
                        egui::Button::new(title),
                    )
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.transfer_task(ui.ctx(), move |store| {
                        let mut scene = store?.import_scene_from(data)?;
                        if timer {
                            scene.name = "橘色日出 · 倒计时".into();
                            let layer = scene.layers.last_mut().ok_or("暖场示例缺少标题图层")?;
                            layer.input = Input::Timer {
                                timer: Default::default(),
                            };
                            layer.motion = Default::default();
                            layer.ticker = None;
                            super::timer::place(layer, true);
                        }
                        Ok(Some(Transfer::Imported(scene)))
                    });
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && deck.scenes.len() < MAX_SCENES,
                    egui::Button::new("导入场景包"),
                )
                .clicked()
            {
                self.transfer_with(ui.ctx(), None, || {
                    rfd::FileDialog::new()
                        .add_filter("Orange 场景", &["orange-scene"])
                        .pick_file()
                });
            }
            if ui
                .add_enabled(
                    exportable && !self.busy(),
                    egui::Button::new(if ready {
                        "导出当前场景"
                    } else {
                        "导出场景模板"
                    }),
                )
                .on_hover_text("包含全部文字、图片、原始音视频文件和隐藏图层，不含推流地址与凭据")
                .clicked()
            {
                self.transfer_with(ui.ctx(), Some(deck.current().clone()), || {
                    rfd::FileDialog::new()
                        .add_filter("Orange 场景", &["orange-scene"])
                        .set_file_name("scene.orange-scene")
                        .save_file()
                });
            }
            if !self.layouts.active() {
                ui.add_enabled_ui(!self.busy(), |ui| {
                    ui.toggle_value(&mut self.layouts.open, "纯布局…")
                        .on_hover_text("只分享排版，不带原始素材和文案。可用本机内容填入。");
                });
            }
            if deck.current().mask_count() > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "本场景含 {} 个局部遮挡。场景包会包含未遮挡的原始素材。",
                        deck.current().mask_count()
                    ),
                );
            }
            if exportable && !ready && !self.busy() {
                ui.weak(
                    "导出场景模板仍包含原始素材。只需排版请选「纯布局…」。移交后请核对来源和角色。",
                );
            }
            if !self.notice.is_empty() {
                ui.weak(&self.notice);
                if ui.small_button("关闭提示").clicked() {
                    self.notice.clear();
                }
            }
        });
        if self.layouts.show(
            ui,
            deck,
            exportable
                && self.import.is_none()
                && self.transfer.is_none()
                && self.loading.is_none(),
            self.store.clone(),
            host,
        ) {
            self.reload = true;
            self.import_error = None;
            self.notice.clear();
        }
    }
    pub fn pick(&mut self, ctx: &egui::Context, scene: u32, layer: Option<u32>) {
        self.import_with(ctx, scene, layer, || {
            rfd::FileDialog::new()
                .add_filter("PNG / JPEG", &["png", "jpg", "jpeg"])
                .pick_file()
        });
    }
    pub fn pick_clip(&mut self, ctx: &egui::Context, scene: u32, layer: Option<u32>) {
        self.import_with(ctx, scene, layer, || {
            rfd::FileDialog::new()
                .add_filter("视频和音乐", &["mp4", "wav", "mp3", "m4a"])
                .pick_file()
        });
    }
    pub(super) fn import_with(
        &mut self,
        ctx: &egui::Context,
        scene: u32,
        layer: Option<u32>,
        pick: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        self.start_import(ctx, scene, layer, move |store| {
            pick()
                .map(|path| {
                    if Format::from_path(&path).is_ok() {
                        store?.import_clip(&path).map(Imported::Media)
                    } else {
                        store?.import_file(&path).map(Imported::Image)
                    }
                })
                .transpose()
        });
    }

    pub(super) fn subtitles_with(
        &mut self,
        ctx: &egui::Context,
        scene: u32,
        layer: u32,
        clip: &Clip,
        pick: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        let video = clip.file.clone();
        let previous = clip.subtitles.as_ref().map(|t| t.file.clone());
        self.start_import(ctx, scene, Some(layer), move |store| {
            pick()
                .map(|path| {
                    let file = store?.import_subtitles(&path)?;
                    Ok(Imported::Subtitles {
                        video,
                        previous,
                        file,
                    })
                })
                .transpose()
        });
    }

    fn start_import(
        &mut self,
        ctx: &egui::Context,
        scene: u32,
        layer: Option<u32>,
        task: impl FnOnce(Load<ImageStore>) -> Load<Option<Imported>> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let (tx, result) = mpsc::channel();
        let store = self.store.clone();
        let ctx = ctx.clone();
        self.import_error = None;
        self.import = Some(Import {
            scene,
            layer,
            result,
        });
        std::thread::spawn(move || {
            let _ = tx.send(task(store));
            ctx.request_repaint();
        });
    }
    pub fn poll_import(
        &mut self,
        ui: &mut egui::Ui,
        scene: &mut Scene,
        time: &mut super::motion::Timeline,
    ) -> Option<u32> {
        if let Some(e) = self.import_error {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, e);
                if ui.small_button("知道了").clicked() {
                    self.import_error = None;
                }
            });
        }
        let pending = self.import.as_ref()?;
        let result = match pending.result.try_recv() {
            Ok(out) => out,
            Err(TryRecvError::Empty) => {
                ui.label("正在选择或导入素材…");
                return None;
            }
            Err(TryRecvError::Disconnected) => Err("素材导入中断"),
        };
        let pending = self.import.take().unwrap();
        let imported = match result {
            Ok(d) => d?,
            Err(e) => {
                self.import_error = Some(e);
                ui.ctx().request_repaint();
                return None;
            }
        };
        self.reload = true;
        if scene.id != pending.scene {
            self.import_error = Some("已切换场景，未添加素材");
            return None;
        }
        let digest = match imported {
            Imported::Image(digest) => digest,
            Imported::Slides(batch) => {
                return match batch.apply(scene, pending.layer) {
                    Ok((id, index, at)) => {
                        self.slide_selection = Some((scene.id, id, index));
                        if let Some(ms) = at {
                            time.inspect(ms);
                        } else {
                            time.play(0);
                        }
                        if scene.mask_count() > 0 {
                            self.notice = "请逐张核对轮播图片的遮挡区域。".into();
                        }
                        Some(id)
                    }
                    Err(reason) => {
                        self.import_error = Some(reason);
                        None
                    }
                };
            }
            Imported::Subtitles {
                video,
                previous,
                file,
            } => {
                if let Some(id) = pending.layer
                    && let Some(layer) = scene.layers.iter_mut().find(|l| l.id == id && !l.locked)
                    && let Input::Media { clip } = &mut layer.input
                    && clip.file == video
                    && clip.file.format.video()
                    && clip.subtitles.as_ref().map(|t| &t.file) == previous.as_ref()
                {
                    if let Some(track) = &mut clip.subtitles {
                        track.file = file;
                    } else {
                        clip.subtitles = Some(Box::new(Subtitles::new(file)));
                    }
                    return Some(id);
                }
                self.import_error = Some("原视频、字幕或图层锁定状态已更改，未添加字幕");
                return None;
            }
            Imported::Media(file) => {
                self.players = Players::default();
                if let Some(id) = pending.layer {
                    if let Some(l) = scene.layers.iter_mut().find(|l| l.id == id && !l.locked)
                        && let Input::Media { clip } = &mut l.input
                    {
                        if clip.file != file
                            && (!clip.trim.full() || clip.subtitles.is_some() || !clip.fades.off())
                        {
                            clip.trim = Default::default();
                            clip.subtitles = None;
                            clip.fades = Default::default();
                            self.notice = "已更换媒体，原有播放区间、淡入淡出和字幕已移除。".into();
                        }
                        if !file.format.video() {
                            l.overlay = false;
                        }
                        if !file.format.video() && !l.motion.empty() {
                            self.notice =
                                "已换成音频，原有选段、字幕、淡化和画面动效已移除。".into();
                            l.motion = Default::default();
                        }
                        if !file.format.video() && !l.masks.is_empty() {
                            l.masks.clear();
                            self.notice = "已换成音频，原有画面遮挡已移除。".into();
                        } else if clip.file != file && !l.masks.is_empty() {
                            self.notice.push_str("遮挡位置已保留，请核对新视频。");
                        }
                        clip.file = file;
                        return Some(id);
                    }
                    self.import_error = Some("原图层已更改或锁定，未替换媒体");
                    return None;
                }
                return match scene.add(Input::Media {
                    clip: Clip::new(file),
                }) {
                    Ok(id) => Some(id),
                    Err(e) => {
                        self.import_error = Some(e);
                        None
                    }
                };
            }
        };
        if let Some(id) = pending.layer {
            if let Some(layer) = scene.layers.iter_mut().find(|l| l.id == id && !l.locked)
                && let Input::Image { digest: key, .. } = &mut layer.input
            {
                if *key != digest && !layer.masks.is_empty() {
                    self.notice = "遮挡位置已保留，请核对新图片。".into();
                }
                *key = digest;
                return Some(id);
            }
            self.import_error = Some("原图层已删除或锁定，未替换图片");
            return None;
        }
        match scene.add(Input::Image {
            digest,
            stretch: false,
        }) {
            Ok(id) => {
                let layer = scene.layers.last_mut().unwrap();
                for view in [&mut layer.landscape, &mut layer.portrait] {
                    view.bounds = Rect {
                        x: 100,
                        y: 100,
                        w: 800,
                        h: 800,
                    };
                }
                Some(id)
            }
            Err(e) => {
                self.import_error = Some(e);
                None
            }
        }
    }
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }
    fn seek_to(&mut self, scene: u32, id: u32, clip: &Clip, at: u64) -> bool {
        if self.scene != Some(scene) || self.trial.is_some_and(|(trial, _)| trial == id) {
            return false;
        }
        if let Err(error) = self.players.seek_preview(id, clip, at) {
            self.import_error = Some(error);
            return false;
        }
        self.audition.invalidate_seek(id);
        self.redraw = true;
        true
    }
    pub fn presentation(&self, id: u32) -> (Option<u64>, u32) {
        self.players.presentation(id)
    }
    #[cfg(test)]
    pub fn displayed_sample(&self, id: u32) -> Option<u64> {
        self.players.displayed_sample(id)
    }
    fn subtitle_controls(
        &mut self,
        ui: &mut egui::Ui,
        scene: u32,
        id: u32,
        clip: &mut Clip,
        canvas: Canvas,
    ) {
        ui.horizontal_wrapped(|ui| {
            let title = if clip.subtitles.is_some() {
                "更换 SRT 字幕"
            } else {
                "添加 SRT 字幕"
            };
            if ui
                .add_enabled(!self.busy(), egui::Button::new(title))
                .on_hover_text("选择 UTF-8 字幕，最多 1 MiB。会随场景和房间包一同移交。")
                .clicked()
            {
                self.subtitles_with(ui.ctx(), scene, id, clip, || {
                    rfd::FileDialog::new()
                        .add_filter("SRT 字幕", &["srt"])
                        .pick_file()
                });
            }
            if let Some(t) = &clip.subtitles {
                if let Some(count) = self
                    .pictures
                    .as_ref()
                    .ok()
                    .and_then(|p| p.subtitle_count(&t.file.digest))
                {
                    ui.label(format!("{count} 条 · {}", &t.file.digest[..8]));
                }
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("移除字幕"))
                    .clicked()
                {
                    clip.subtitles = None;
                }
            }
        });
        let Some(track) = &mut clip.subtitles else {
            return;
        };
        let view = match canvas {
            Canvas::Landscape => &mut track.landscape,
            Canvas::Portrait => &mut track.portrait,
        };
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut view.visible, "当前画幅显示字幕");
            ui.add_enabled_ui(view.visible, |ui| {
                ui.label("字号");
                ui.add(egui::DragValue::new(&mut view.size).range(16..=80));
                ui.label("中心距顶部");
                ui.add(
                    egui::DragValue::new(&mut view.centre)
                        .range(0..=100)
                        .suffix("%"),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("字幕偏移");
            ui.add(
                egui::DragValue::new(&mut track.shift_ms)
                    .speed(10)
                    .range(-MAX_SHIFT..=MAX_SHIFT)
                    .suffix(" ms"),
            );
            if ui.small_button("归零").clicked() {
                track.shift_ms = 0;
            }
            ui.weak("负值提前，正值延后。横竖屏共用。");
        });
        if let Some(cues) = self
            .pictures
            .as_ref()
            .ok()
            .and_then(|p| p.subtitle_cues(&track.file.digest))
            && let Some(at) = self
                .review
                .show(ui, (scene, id), track, cues, &self.players)
            && self.seek_to(scene, id, clip, at)
        {
            self.seek = Default::default();
            ui.ctx().request_repaint();
        }
        ui.weak("字幕跟随视频播放并随场景包移交。更换视频会移除原字幕。");
    }

    pub fn properties(&mut self, ui: &mut egui::Ui, scene: u32, layer: &mut Layer, canvas: Canvas) {
        match &mut layer.input {
            Input::Media { clip } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · {}",
                        clip.file.format.extension().to_ascii_uppercase(),
                        &clip.file.digest[..8]
                    ));
                    if ui
                        .add_enabled(!self.busy(), egui::Button::new("重新选择媒体"))
                        .clicked()
                    {
                        self.pick_clip(ui.ctx(), scene, Some(layer.id));
                    }
                    ui.checkbox(&mut clip.repeat, "循环");
                    if clip.file.format.video() {
                        ui.checkbox(&mut clip.hide_at_end, "播完隐藏");
                        ui.checkbox(&mut clip.stretch, "拉伸填满");
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::Slider::new(&mut clip.audio.percent, 0..=150)
                            .suffix(" %")
                            .text("素材音量"),
                    );
                    ui.checkbox(&mut clip.audio.muted, "素材静音");
                });
                clip_sends(ui, &mut clip.sends);
                let reading = if let Some((_, range)) = self.trial.filter(|(id, _)| *id == layer.id)
                {
                    let mut selected = clip.clone();
                    selected.trim = range;
                    self.players.status_for(layer.id, &selected)
                } else {
                    self.players.status_for(layer.id, clip)
                };
                ui.push_id(("media-fades", scene, layer.id), |ui| {
                    fade::controls(ui, clip, reading.as_ref())
                });
                self.trim.show(ui, (scene, layer.id), clip, reading);
                if clip.file.format.video() && self.trim.active().is_none() {
                    self.subtitle_controls(ui, scene, layer.id, clip, canvas)
                }
            }
            Input::Image { digest, stretch } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("图片 · {}", &digest[..8]));
                    ui.checkbox(stretch, "拉伸填满（默认等比）");
                    if ui
                        .add_enabled(!self.busy(), egui::Button::new("重新选择图片"))
                        .clicked()
                    {
                        self.pick(ui.ctx(), scene, Some(layer.id));
                    }
                });
            }
            Input::Text { text, rgb, size } => {
                ui.horizontal_wrapped(|ui| {
                    ui.color_edit_button_srgb(rgb);
                    ui.add(egui::DragValue::new(size).range(12..=160).prefix("字号 "));
                    ui.weak(if layer.ticker.is_some() {
                        "最多 4 行，换行按空格滚动，字号随高度调整"
                    } else {
                        "最多 4 行，超出图层时等比缩小"
                    });
                });
                ui.add(
                    egui::TextEdit::multiline(text)
                        .char_limit(120)
                        .desired_rows(2)
                        .hint_text("输入标题或说明"),
                );
            }
            _ => {}
        }
    }
    pub fn demo_audio(&mut self, scene: u32) {
        self.scene = Some(scene);
        self.audition.demo();
    }
    pub fn stop(&mut self) {
        self.audition.disconnect();
        self.seek = Default::default();
        self.trim = Default::default();
        self.trial = None;
        self.players = Players::default();
        self.scene = None;
    }
    pub fn playable(&self, scene: &Scene) -> bool {
        if self.trim.active().is_some() || self.trial.is_some() {
            return false;
        }
        scene.clips().next().is_none()
            || (self.scene == Some(scene.id)
                && !self.unavailable
                && self.players.ready()
                && self.players.statuses().len() == scene.clips().count()
                && scene
                    .clips()
                    .all(|(id, clip)| self.players.status_for(id, clip).is_some()))
    }
    pub fn preview(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Scene,
        clock: u64,
        frames: &mut orange_program::scene::capture::Frames,
    ) {
        self.unavailable = false;
        self.seek.retain(scene);
        let mut trial = self.trim.trial_clip(scene);
        if let Some((id, clip)) = &trial {
            let stop = ui
                .horizontal_wrapped(|ui| {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "试播中 · 图层 #{id} · {} · 暂停手动切入",
                            trim::label(clip.trim)
                        ),
                    );
                    ui.button("返回草稿预览").clicked()
                })
                .inner;
            if stop || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                if stop {
                    self.trim.stop_trial();
                } else {
                    self.trim = Default::default();
                }
                trial = None;
            }
        }
        let wanted = trial.as_ref().map(|(id, clip)| (*id, clip.trim));
        if self.trial != wanted {
            // Never reuse queued audio, a held texture or the loop cursor
            // across the boundary between an audition and a saved edit.
            self.audition.stop();
            self.seek = Default::default();
            for (id, _) in self.trial.into_iter().chain(wanted) {
                self.players.discard_preview(id);
                frames.remove(&id);
            }
            self.trial = wanted;
            self.redraw = true;
            ui.ctx().request_repaint();
        }
        if scene.clips().next().is_none() && !self.audition.active() {
            self.audition.stop();
            self.players = Players::default();
            return;
        }
        if let Err(e) = self.store.as_ref().map_err(|e| *e).and_then(|s| {
            self.players
                .sync_preview(s, scene, trial.as_ref().map(|(id, c)| (*id, c)))
        }) {
            self.audition.stop();
            self.unavailable = true;
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        if self.independent {
            self.audition.controls(ui, scene);
            self.audition.render(&mut self.players, frames, clock);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            ui.weak("本地预览静音。定位只影响预览，直接切入仍从入点播放。");
            self.players.sample(
                clock,
                frames,
                &mut [0; orange_program::monitor_feed::SAMPLES],
            );
        }
        for status in self.players.statuses() {
            if let Some(op) = transport(ui, &status, false) {
                self.audition.reset();
                self.players.control(status.layer, op);
            } else if !self.trial.is_some_and(|(id, _)| id == status.layer)
                && let Some((_, clip)) = scene.clips().find(|(id, _)| *id == status.layer)
                && let Some(at) = self.seek.show(ui, scene.id, clip, &status)
                && self.seek_to(scene.id, status.layer, clip, at)
            {
                frames.remove(&status.layer);
                ui.ctx().request_repaint();
            }
        }
        if scene.clips().next().is_some() && ui.small_button("重新载入媒体").clicked() {
            self.stop();
        }
    }
    pub fn resolve(&mut self, ui: &mut egui::Ui, scene: &Scene) -> bool {
        if self.scene != Some(scene.id) {
            self.stop();
            self.scene = Some(scene.id);
        }
        if self.independent {
            self.audition.sync_clips(scene);
        }
        if let Some(rx) = &self.loading {
            self.pictures = match rx.try_recv() {
                Ok(p) => p,
                Err(TryRecvError::Disconnected) => Err("图片读取中断"),
                Err(TryRecvError::Empty) => {
                    ui.label("正在读取场景图片和字幕…");
                    return false;
                }
            };
            self.loading = None;
        }
        let mut keys: Vec<_> = scene
            .layers
            .iter()
            .filter(|layer| layer.landscape.visible || layer.portrait.visible)
            .flat_map(|layer| layer.image_digests().map(str::to_owned))
            .collect();
        keys.extend(scene.clips().filter_map(|(_, clip)| {
            clip.subtitles
                .as_ref()
                .map(|s| format!("srt:{}", s.file.digest))
        }));
        keys.sort_unstable();
        keys.dedup();
        let verify = if keys.iter().any(|key| key.starts_with("srt:")) {
            "重新校验图片和字幕"
        } else {
            "重新校验图片"
        };
        if !keys.is_empty() && ui.small_button(verify).clicked() {
            self.reload = true;
        }
        if self.keys != keys || self.reload {
            if let Err(e) = scene.validate() {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return false;
            }
            self.reload = false;
            self.keys = keys;
            self.pictures = Ok(Pictures::default());
            if !self.keys.is_empty() {
                let store = self.store.clone();
                let draft = scene.clone();
                let ctx = ui.ctx().clone();
                let (tx, rx) = mpsc::channel();
                self.loading = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(store.and_then(|s| s.load(&draft)));
                    ctx.request_repaint();
                });
                return false;
            }
        }
        if let Err(e) = self.pictures {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("预览不可用 · {e}。可重新选择图片或字幕，或删除相应图层。"),
            );
            return false;
        }
        true
    }
    pub(super) fn reload_pictures(&mut self) {
        self.reload = true;
    }
    pub(super) fn image_store(&self) -> Load<ImageStore> {
        self.store.clone()
    }
    pub fn pictures(&self) -> &Pictures {
        self.pictures.as_ref().expect("resolved scene pictures")
    }

    #[cfg(all(test, windows))]
    pub(super) fn use_store(&mut self, store: ImageStore) {
        self.store = Ok(store);
    }
}

fn clip_sends(ui: &mut egui::Ui, sends: &mut Sends) {
    ui.horizontal_wrapped(|ui| {
        ui.label("素材声音");
        ui.checkbox(&mut sends.stream, "送入推流");
        ui.checkbox(&mut sends.recording, "送入录像");
        ui.checkbox(&mut sends.monitor, "送入监听");
        ui.weak("还需在节目混音中允许该去向。");
    });
}

pub(crate) fn transport(ui: &mut egui::Ui, p: &Playback, live: bool) -> Option<Transport> {
    let mut action = None;
    ui.push_id(("clip", live, p.layer), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} #{} · {}",
                if live { "播出素材" } else { "预览素材" },
                p.layer,
                p.format.extension().to_ascii_uppercase()
            ));
            if let Some(e) = &p.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
            if p.duration == 0 {
                if p.buffering {
                    ui.label("读取中…");
                }
                return;
            }
            // A time label, loop count or buffering hint can change between
            // press and release. Keep both transport buttons ahead of them.
            if ui
                .add_enabled(
                    !p.finished,
                    egui::Button::new(if p.paused { "继续" } else { "暂停" }),
                )
                .clicked()
            {
                action = Some(if p.paused {
                    Transport::Play
                } else {
                    Transport::Pause
                });
            }
            if ui.button("从头播放").clicked() {
                action = Some(Transport::Restart);
            }
            if p.buffering {
                ui.label("读取中…");
            }
            ui.label(format!(
                "{:.1} / {:.1} 秒",
                p.position as f64 / 48000.,
                p.duration as f64 / 48000.
            ));
            fade::status(ui, p);
            if !p.trim.full() {
                ui.label(format!(
                    "选段 {} · 原片 {}",
                    trim::label(p.trim),
                    crate::timecode::timestamp(p.source_position() / 48)
                ));
            }
            if p.finished {
                ui.label("已播完");
            }
            if p.loops > 0 {
                ui.label(format!("循环 {} 次", p.loops));
            }
            if live {
                let db = 20. * (f32::from(p.peak.max(1)) / 32768.).log10();
                ui.add(
                    egui::ProgressBar::new(((db + 60.) / 60.).clamp(0., 1.))
                        .desired_width(94.)
                        .text(if p.peak == 0 {
                            "静音".into()
                        } else {
                            format!("{db:.1} dBFS")
                        }),
                );
                if p.peak > 32768 {
                    ui.colored_label(ui.visuals().warn_fg_color, "请降低音量");
                }
                if ui
                    .button(if p.repeat {
                        "关闭循环"
                    } else {
                        "开启循环"
                    })
                    .clicked()
                {
                    action = Some(Transport::Repeat { enabled: !p.repeat });
                }
                let mut fader = p.audio;
                if ui
                    .button(if fader.muted {
                        "取消素材静音"
                    } else {
                        "素材静音"
                    })
                    .clicked()
                {
                    fader.muted = !fader.muted;
                    action = Some(Transport::Volume { fader });
                }
                if ui.button("−10%").clicked() {
                    fader.percent = fader.percent.saturating_sub(10);
                    action = Some(Transport::Volume { fader });
                }
                ui.label(format!("{}%", p.audio.percent));
                if ui.button("+10%").clicked() {
                    fader.percent = (fader.percent + 10).min(150);
                    action = Some(Transport::Volume { fader });
                }
            }
        });
        if live && let Some(mut sends) = p.sends {
            clip_sends(ui, &mut sends);
            if Some(sends) != p.sends {
                action = Some(Transport::Route { sends });
            }
        }
    });
    action
}

/// The decoder may catch up between pointer down and release. Even the
/// final frame must not replace the pause button with a clickable restart.
#[test]
fn transport_holds_the_pause_button_in_place_when_progress_changes() {
    let mut p: Playback = serde_json::from_value(serde_json::json!({
        "layer":1,"format":"mp4","peak":0,"position":0,"duration":4800000,
        "paused":false,"finished":false,"loops":0,"buffering":false,
        "audio":{"percent":100,"muted":false},"repeat":false,"error":null
    }))
    .unwrap();
    for live in [false, true] {
        let ctx = egui::Context::default();
        let buttons = |s: &Playback| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transport(ui, s, live);
                    });
                },
            );
            let mut positions = vec![];
            for item in output.shapes {
                if let egui::Shape::Text(t) = item.shape
                    && matches!(t.galley.job.text.as_str(), "暂停" | "从头播放")
                {
                    positions.push(t.visual_bounding_rect().center());
                }
            }
            positions
        };
        p.buffering = false;
        p.finished = false;
        p.position = 0;
        p.loops = 0;
        let base = buttons(&p);
        assert_eq!(base.len(), 2);
        p.buffering = true;
        p.position = 4_300_000;
        p.loops = 10;
        assert_eq!(
            buttons(&p),
            base,
            "a progress label displaced the transport"
        );
        p.buffering = false;
        p.finished = true;
        assert_eq!(buttons(&p), base, "a finished clip displaced the transport");
    }
}
