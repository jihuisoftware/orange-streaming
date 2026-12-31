use crate::production::chat::cards::poll::Library as PollLibrary;
#[cfg(windows)]
use crate::room::{Room, RoomStore};
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    scene::{Compositor, Deck, Input, Layer, MAX_LAYERS, MAX_SCENES, Rect, SCALE, Scene},
    signal::SAMPLE_RATE,
};
use std::time::{Duration, Instant};
mod audition;
mod capture;
#[cfg(windows)]
pub(super) use capture::timing_status;
pub(crate) use capture::{on_air_health, size_warning};
mod balance;
mod board;
#[cfg(test)]
pub(crate) use board::tests::press as choose_in_editor;
mod effects;
mod host;
pub(crate) mod layout;
mod layouts;
mod masks;
mod media;
mod motion;
mod placement;
use placement::arrange::{Group, Outcome};
pub(crate) use placement::live::Diagram;
mod rebind;
mod recall;
pub(crate) use rebind::inventory as capture_inventory;
mod replace;
mod reuse;
#[cfg(test)]
pub(crate) use placement::tests::Desk as PlacementDesk;
mod ticker;
mod timer;
pub(crate) use media::transport;
use orange_program::scene::capture::Kind;
#[cfg(all(test, windows))]
mod tests;

struct Preview {
    mixer: Compositor,
    pixels: Vec<u8>,
    texture: egui::TextureHandle,
    clean: Option<egui::TextureHandle>,
    tick: u64,
    motion_clock: orange_program::scene::motion::Clock,
}

pub(crate) struct Editor {
    board: board::Board,
    polls: Box<PollLibrary>,
    recent_session: Option<String>,
    deck: Deck,
    saved: Deck,
    undo: Vec<Deck>,
    redo: Vec<Deck>,
    layer: Option<u32>,
    canvas: Canvas,
    compare_clean: bool,
    preview: Option<Preview>,
    media: media::Media,
    capture: capture::Panel,
    host: host::Host,
    render_error: Option<&'static str>,
    placement: placement::Tools,
    arrange: Option<Group>,
    crop: placement::crop::Panel,
    reuse: Option<orange_program::scene::reuse::Selection>,
    replacement: Option<replace::Panel>,
    bindings: Option<rebind::Panel>,
    motion: motion::Timeline,
    balance: balance::Picker,
    masks: masks::Panel,
    start: Instant,
    error: String,
}
impl Editor {
    #[cfg(windows)]
    pub fn new(deck: Deck) -> Self {
        let store = orange_sessions::user_data()
            .map(|root| orange_program::scene::ImageStore::new(&root))
            .map_err(|_| "无法定位图片库");
        Self::with_assets(deck, store)
    }
    pub fn with_assets(
        deck: Deck,
        store: Result<orange_program::scene::ImageStore, &'static str>,
    ) -> Self {
        let layer = deck.current().layers.last().map(|l| l.id);
        let motion = motion::Timeline::for_scene(deck.current());
        Self {
            board: Default::default(),
            polls: Default::default(),
            recent_session: None,
            saved: deck.clone(),
            deck,
            undo: vec![],
            redo: vec![],
            layer,
            canvas: Canvas::Landscape,
            compare_clean: false,
            preview: None,
            media: media::Media::new(store),
            capture: Default::default(),
            host: Default::default(),
            render_error: None,
            placement: Default::default(),
            arrange: None,
            crop: Default::default(),
            reuse: None,
            replacement: None,
            bindings: None,
            balance: Default::default(),
            masks: Default::default(),
            motion,
            start: Instant::now(),
            error: String::new(),
        }
    }

    pub(crate) fn transition_assets(
        &self,
    ) -> (
        &Deck,
        Result<orange_program::scene::ImageStore, &'static str>,
    ) {
        (&self.saved, self.media.image_store())
    }
    #[cfg(test)]
    pub(crate) fn preview_samples(&self, id: u32) -> Option<(u64, &[[u8; 4]])> {
        Some((
            self.media.displayed_sample(id)?,
            self.preview.as_ref()?.pixels.as_chunks::<4>().0,
        ))
    }
    pub(crate) fn prepare_polls(&mut self, ui: &mut egui::Ui) {
        self.polls.prepare(ui, &self.saved.scenes);
    }
    pub(crate) fn poll_collection(&mut self) -> (&mut PollLibrary, &[Scene]) {
        (&mut self.polls, &self.saved.scenes)
    }
    pub(crate) fn saved_layouts(&self) -> &[Scene] {
        &self.saved.scenes
    }
    pub fn saved_scenes(&self) -> Vec<Scene> {
        self.saved.scenes.clone()
    }
    /// Select an operator-reviewed saved scene. The ordinary editor still
    /// saves and renders the draft before it is eligible for a separate take.
    pub(crate) fn preview_saved(&mut self, expected: &Scene) -> Result<(), &'static str> {
        if self.pending() || self.media.busy() || !self.error.is_empty() {
            return Err("请先完成当前场景的编辑、保存或文件操作。");
        }
        if !self.saved.scenes.contains(expected) {
            return Err("关联场景已修改或删除，请在左侧自行核对并选择场景。");
        }
        if self.deck.selected != expected.id {
            self.deck.selected = expected.id;
            self.select_top();
            self.capture.cancel();
            self.preview = None;
            self.render_error = None;
        }
        Ok(())
    }

    /// Use the current draft texture only while it belongs to a ready scene.
    pub(crate) fn opening_picture(&self) -> Option<(Canvas, egui::TextureId)> {
        self.ready()?;
        Some((self.canvas, self.preview.as_ref()?.texture.id()))
    }
    pub fn ready(&self) -> Option<&Scene> {
        (self.error.is_empty()
            && !self.masks.active()
            && !self.balance.active()
            && !self.placement.active()
            && self.arrange.is_none()
            && !self.crop.active()
            && self.reuse.is_none()
            && self.replacement.is_none()
            && self.bindings.is_none()
            && (self.preview.is_some() || self.deck.current().mask_count() == 0)
            && self.capture.frames.issues.is_empty()
            && self
                .deck
                .current()
                .layers
                .iter()
                .filter(|l| l.needs_capture())
                .all(|l| self.capture.frames.frames.contains_key(&l.id))
            && self.render_error.is_none()
            && self.saved == self.deck
            && !self.media.busy()
            && self.media.playable(self.deck.current())
            && self.host.ready(self.deck.current())
            && (self.preview.is_some()
                || !self.deck.current().layers.iter().any(|l| {
                    matches!(
                        l.input,
                        Input::Text { .. }
                            | Input::Image { .. }
                            | Input::Timer { .. }
                            | Input::Slideshow { .. }
                    ) || matches!(&l.input,Input::Media{clip} if clip.subtitles.is_some())
                })))
        .then(|| self.saved.current())
    }

    #[cfg(windows)]
    pub fn stop_preview(&mut self) {
        self.arrange = None;
        self.board.close();
        self.recent_session = None;
        self.balance = Default::default();
        self.masks = Default::default();
        self.placement.cancel();
        self.crop = Default::default();
        self.reuse = None;
        self.replacement = None;
        self.bindings = None;
        self.media.stop();
        self.host.stop();
        self.capture = Default::default();
        self.preview = None;
    }
    #[cfg(any(windows, unix))]
    pub fn use_capture_scope(&mut self, scope: &orange_capture::Scope) {
        if self.capture.scope.as_ref() != Some(scope) {
            self.capture.scope = Some(scope.clone());
        }
    }
    pub fn uses_audio(&self, instance: u64) -> bool {
        self.media.audition.uses_audio(instance)
    }
    pub fn uses_capture(&self, instance: u64) -> bool {
        self.capture.frames.instances.iter().any(|(layer, &id)| {
            id == instance
                && !self.capture.frames.issues.contains_key(layer)
                && self.capture.frames.frames.contains_key(layer)
        })
    }
    pub fn select_actor(&mut self, asset: &orange_avatar::Asset, name: &str) {
        self.host.select(asset, name);
    }
    #[cfg(windows)]
    pub fn uses_actor(&self, asset: &orange_avatar::Asset) -> bool {
        self.deck.scenes.iter().any(|s| {
            s.host()
                .is_some_and(|key| Some(key) == asset.content_digest().ok())
        })
    }

    fn release_bindings(&mut self) {
        self.reuse = None;
        self.replacement = None;
        self.bindings = None;
        for deck in std::iter::once(&mut self.deck)
            .chain(std::iter::once(&mut self.saved))
            .chain(self.undo.iter_mut())
            .chain(self.redo.iter_mut())
        {
            for layer in deck.scenes.iter_mut().flat_map(|s| &mut s.layers) {
                if let Input::Capture { target, .. } = &mut layer.input {
                    *target = None;
                }
            }
        }
        self.capture.release();
        self.preview = None;
    }
    /// Undo restores the layout, never the revoked identity of a device.
    fn forget_revoked(&mut self, before: &Deck) {
        for scene in &before.scenes {
            let after = self.deck.scenes.iter().find(|s| s.id == scene.id);
            for old in &scene.layers {
                let Input::Capture {
                    source,
                    target: Some(previous),
                    ..
                } = &old.input
                else {
                    continue;
                };
                let retained=after.and_then(|s|s.layers.iter().find(|l|l.id==old.id))
                    .is_some_and(|l|matches!(&l.input,Input::Capture{target:Some(next),source:kind,..} if source==kind && previous.same_source(next)));
                if retained {
                    continue;
                }
                for history in std::iter::once(&mut self.saved)
                    .chain(self.undo.iter_mut())
                    .chain(self.redo.iter_mut())
                {
                    if let Some(layer) = history
                        .scenes
                        .iter_mut()
                        .find(|s| s.id == scene.id)
                        .and_then(|s| s.layers.iter_mut().find(|l| l.id == old.id))
                        && let Input::Capture { target, .. } = &mut layer.input
                    {
                        *target = None;
                    }
                }
            }
        }
    }

    fn select_top(&mut self) {
        self.arrange = None;
        self.motion = motion::Timeline::for_scene(self.deck.current());
        self.balance = Default::default();
        self.masks = Default::default();
        self.layer = self.deck.current().layers.last().map(|l| l.id);
        self.placement.cancel();
        self.crop = Default::default();
        self.reuse = None;
        self.replacement = None;
        self.bindings = None;
    }

    #[cfg(windows)]
    pub fn show(&mut self, ui: &mut egui::Ui, store: &mut RoomStore, room: &mut Room) {
        self.edit(ui, |deck| store.save_scenes(room, deck));
    }
    pub fn independent(mut self) -> Self {
        self.host.independent = true;
        self.media.independent = true;
        self
    }
    pub(crate) fn browsing(&self, ctx: &egui::Context) -> bool {
        self.board.active(ctx) || self.bindings.is_some() || self.balance.active()
    }
    pub fn pending(&self) -> bool {
        self.saved != self.deck
            || self.masks.active()
            || self.balance.active()
            || self.placement.active()
            || self.arrange.is_some()
            || self.crop.active()
            || self.reuse.is_some()
            || self.replacement.is_some()
            || self.bindings.is_some()
            || self.media.transferring()
            || self.media.audition.pending()
    }
    pub fn device_choices(&self) -> [Option<(String, String)>; 2] {
        self.media.audition.device_choices()
    }
    pub fn studio_mix(&self) -> Result<orange_program::mix::Mix, &'static str> {
        self.media.audition.freeze_mix()
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn scene_actor_digest(&self) -> Option<&str> {
        self.deck.current().host()
    }
    pub fn programme_host(&self) -> Option<&orange_avatar::Asset> {
        self.host.selected.as_ref()
    }
    pub fn live_output(&mut self, active: bool) {
        self.media.audition.set_on_air(active)
    }
    pub fn demo_audio(&mut self) {
        self.media.demo_audio(self.deck.selected);
    }
    pub fn sound_toolbar(&mut self, ui: &mut egui::Ui) {
        self.media.audition.toolbar(ui);
    }
    pub fn edit(
        &mut self,
        ui: &mut egui::Ui,
        save: impl FnOnce(&Deck) -> Result<(), Box<dyn std::error::Error>>,
    ) {
        let origin = ui.next_widget_position();
        // Anchor to the editor's content origin so scrolling cannot resize
        // the canvas under a pointer. Account for the actual dock viewport.
        let bottom = origin.y + ui.clip_rect().height() - ui.spacing().item_spacing.y * 2.;
        let before = self.deck.clone();
        if self.host.independent {
            self.media.audition.desk_controls(
                ui,
                (self.start.elapsed().as_millis() as u64) * 48,
                self.deck.current(),
                self.capture.scope.as_ref(),
            );
        }
        let canvas_before = self.canvas;
        if let Some(group) = &mut self.arrange {
            let outcome = if group.matches(self.deck.current(), self.canvas) {
                group.toolbar(
                    ui,
                    &mut self.placement,
                    self.preview.is_some() && self.render_error.is_none(),
                )
            } else {
                Outcome::Cancel
            };
            match outcome {
                Outcome::Apply | Outcome::Cancel => {
                    if matches!(outcome, Outcome::Apply) {
                        let index = self.deck.selected_index();
                        self.deck.scenes[index] = group.view().clone();
                    }
                    self.arrange = None;
                    self.preview = None;
                    self.render_error = None;
                    ui.ctx().request_repaint();
                    self.save_draft(ui, &before, false, save);
                    return;
                }
                Outcome::Changed => {
                    self.preview = None;
                    self.render_error = None;
                    ui.ctx().request_repaint();
                }
                Outcome::Stay => {}
            }
            self.preview_scene(ui, &before, canvas_before, bottom);
            return;
        }
        let mut restoring = false;
        let ready = self.ready().is_some();
        // An offline template can travel without local devices or a matching actor.
        // ImageStore rechecks all assets on export. Airing still requires ready().
        let exportable = !self.crop.active()
            && !self.placement.active()
            && self.saved == self.deck
            && self.deck.current().validate().is_ok();
        if self.reuse.is_none() && self.replacement.is_none() && self.bindings.is_none() {
            self.media
                .bundles(ui, &mut self.deck, exportable, ready, &self.host);
        }
        let count = self
            .deck
            .scenes
            .iter()
            .flat_map(|s| &s.layers)
            .filter(|l| {
                matches!(
                    l.input,
                    Input::Capture {
                        target: Some(_),
                        ..
                    }
                )
            })
            .count();
        if count > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("草稿共绑定 {count} 个采集图层"));
                if ui
                    .button("解除全部预览绑定")
                    .on_hover_text("包括其他场景、隐藏和锁定图层。撤销不会重新打开设备。")
                    .clicked()
                {
                    self.release_bindings();
                }
                if !self.host.independent {
                    ui.weak("仅影响预览，正在播出的画面保持不变。");
                }
            });
        }
        if let Some(panel) = &mut self.bindings {
            match panel.show(ui, &self.deck, self.layer, &self.capture) {
                rebind::Action::Stay => {
                    ui.add_enabled_ui(false, |ui| {
                        self.preview_scene(ui, &before, canvas_before, bottom)
                    });
                    return;
                }
                rebind::Action::Close => self.bindings = None,
                rebind::Action::Locate((scene, id)) => {
                    self.deck.selected = scene;
                    self.select_top();
                    self.layer = Some(id);
                    self.capture.cancel();
                    // Layer numbers are local to each scene. Never mark
                    // the new preview ready with a previous scene's frame.
                    self.capture.frames = Default::default();
                    self.preview = None;
                    self.render_error = None;
                }
                rebind::Action::Apply(next) => {
                    self.bindings = None;
                    self.deck = next;
                }
            }
            self.save_draft(ui, &before, false, save);
            ui.ctx().request_repaint();
            return;
        }
        if let Some(panel) = &mut self.replacement {
            match panel.show(ui, &self.deck, self.media.image_store()) {
                replace::Action::Review => {
                    ui.add_enabled_ui(false, |ui| {
                        self.preview_scene(ui, &before, canvas_before, bottom)
                    });
                    return;
                }
                replace::Action::Cancel => self.replacement = None,
                replace::Action::Apply(deck) => {
                    self.replacement = None;
                    self.bindings = None;
                    self.deck = deck;
                    if self.deck.current() != before.current() {
                        self.preview = None;
                        self.render_error = None;
                        self.media.reload_pictures();
                    }
                    self.save_draft(ui, &before, false, save);
                }
            }
            ui.ctx().request_repaint();
            return;
        }
        if let Some(pick) = &mut self.reuse {
            match reuse::show(ui, &self.deck, pick) {
                reuse::Action::Review => {
                    ui.add_enabled_ui(false, |ui| {
                        self.preview_scene(ui, &before, canvas_before, bottom)
                    });
                    return;
                }
                reuse::Action::Cancel => {
                    self.reuse = None;
                    ui.ctx().request_repaint();
                    return;
                }
                reuse::Action::Apply(p) => {
                    let destination = self.deck.selected_index();
                    self.deck.scenes[destination] = p.scene;
                    self.select_top();
                    self.capture.cancel();
                    self.preview = None;
                    self.render_error = None;
                    ui.ctx().request_repaint();
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong("场景草稿");
            if self
                .deck
                .scenes
                .iter()
                .flat_map(|s| &s.layers)
                .any(|l| matches!(l.input, Input::Capture { .. }))
                && ui
                    .add_enabled(
                        !self.pending() && !self.media.busy() && self.error.is_empty(),
                        egui::Button::new("采集绑定清单…"),
                    )
                    .clicked()
            {
                self.board.close();
                self.capture.cancel();
                self.bindings = Some(rebind::Panel::open(&self.deck, self.layer, &self.capture));
                ui.ctx().request_repaint();
            }
            if replace::available(&self.deck)
                && ui
                    .add_enabled(
                        !self.pending() && !self.media.busy() && self.error.is_empty(),
                        egui::Button::new("批量换图…"),
                    )
                    .on_hover_text("检查同一张图在房间内的所有引用，选择要更新的图层或轮播页。")
                    .clicked()
            {
                self.board.close();
                self.capture.cancel();
                self.replacement = replace::Panel::new(&self.deck, self.layer);
                ui.ctx().request_repaint();
            }
            if ui
                .button("场景速览…")
                .on_hover_text("并排查看已保存场景的横竖屏布局。选择只更新预览。")
                .clicked()
            {
                self.board.open(&self.saved);
            }
            for scene in &self.deck.scenes {
                ui.push_id(scene.id, |ui| {
                    ui.selectable_value(&mut self.deck.selected, scene.id, &scene.name);
                });
            }
        });
        let can_select =
            ui.is_enabled() && !self.pending() && !self.media.busy() && self.error.is_empty();
        if let Some(scene) =
            self.board
                .show(ui.ctx(), &self.saved, self.media.image_store(), can_select)
        {
            match self.preview_saved(&scene) {
                Ok(()) => self.board.close(),
                Err(e) => self.board.note = Some(e),
            }
            ui.ctx().request_repaint();
        }
        ui.horizontal_wrapped(|ui| {
            let i = self.deck.selected_index();
            ui.add(
                egui::TextEdit::singleline(&mut self.deck.scenes[i].name)
                    .desired_width(135.)
                    .char_limit(40)
                    .hint_text("场景名称"),
            );
            if ui
                .add_enabled(
                    !self.pending() && !self.media.busy() && self.error.is_empty(),
                    egui::Button::new("复用图层"),
                )
                .on_hover_text("复制当前场景或同一房间其他场景的图层，可同时选择多层。")
                .clicked()
            {
                self.reuse = Some(orange_program::scene::reuse::Selection {
                    source: self.deck.selected,
                    layers: self.layer.into_iter().collect(),
                    ..Default::default()
                });
                self.capture.cancel();
                ui.ctx().request_repaint();
            }
            if ui
                .add_enabled(
                    !self.pending()
                        && !self.media.busy()
                        && self.error.is_empty()
                        && self.deck.current().layers.len() >= 2,
                    egui::Button::new("多选排版"),
                )
                .on_hover_text("在当前画幅上移动、缩放、对齐或等距排列多个图层。")
                .clicked()
            {
                self.board.close();
                self.capture.cancel();
                self.arrange = Some(Group::new(
                    self.deck.current(),
                    self.canvas,
                    self.motion.clock(),
                    self.layer,
                ));
                self.preview = None;
                self.render_error = None;
                ui.ctx().request_repaint();
            }
            let can_add = self.deck.scenes.len() < MAX_SCENES;
            for (label, copy) in [("新建场景", false), ("复制场景", true)] {
                if ui.add_enabled(can_add, egui::Button::new(label)).clicked()
                    && let Err(e) = self.deck.create(copy)
                {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            }
            if ui
                .add_enabled(self.deck.scenes.len() > 1, egui::Button::new("删除场景"))
                .clicked()
            {
                self.deck.remove_selected().unwrap();
            }
            if ui.add_enabled(i > 0, egui::Button::new("前移")).clicked() {
                self.deck.scenes.swap(i, i - 1);
            }
            if ui
                .add_enabled(i + 1 < self.deck.scenes.len(), egui::Button::new("后移"))
                .clicked()
            {
                self.deck.scenes.swap(i, i + 1);
            }
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("撤销"))
                .clicked()
            {
                self.redo
                    .push(std::mem::replace(&mut self.deck, self.undo.pop().unwrap()));
                restoring = true;
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("重做"))
                .clicked()
            {
                self.undo
                    .push(std::mem::replace(&mut self.deck, self.redo.pop().unwrap()));
                restoring = true;
            }
        });
        if before.selected != self.deck.selected || restoring {
            self.select_top();
            self.capture.cancel();
        }
        let index = self.deck.selected_index();
        let scene = &mut self.deck.scenes[index];
        if let Some(id) = self.media.poll_import(ui, scene, &mut self.motion) {
            self.layer = Some(id);
            self.preview = None;
        }
        ui.horizontal_wrapped(|ui| {
            for c in [Canvas::Landscape, Canvas::Portrait] {
                ui.selectable_value(&mut self.canvas, c, c.label());
            }
            ui.label("背景");
            ui.color_edit_button_srgb(&mut scene.background);
            let compact = self.host.independent && ui.max_rect().width() < 865.;
            let mut add = |ui: &mut egui::Ui| {
                ui.add_enabled_ui(scene.layers.len() < MAX_LAYERS, |ui| {
                    if let Some(id) = self.host.add(ui, scene) {
                        self.layer = Some(id);
                    }
                    if ui
                        .add_enabled(!self.media.busy(), egui::Button::new("+ 视频 / 音乐"))
                        .clicked()
                    {
                        self.media.pick_clip(ui.ctx(), scene.id, None);
                    }
                    if ui
                        .add_enabled(!self.media.busy(), egui::Button::new("+ 图片"))
                        .clicked()
                    {
                        self.media.pick(ui.ctx(), scene.id, None);
                    }
                    if ui
                        .add_enabled(!self.media.busy(), egui::Button::new("+ 图片轮播"))
                        .on_hover_text("选择多张 PNG 或 JPEG，设置顺序和每张时长。")
                        .clicked()
                    {
                        self.media.pick_slides(ui.ctx(), scene.id, None, None);
                    }
                    if ui
                        .button("+ 计时器")
                        .on_hover_text("添加观众可见的倒计时或正计时，不会自动结束本场。")
                        .clicked()
                    {
                        self.layer = scene
                            .add(Input::Timer {
                                timer: Default::default(),
                            })
                            .ok();
                        if let Some(l) = scene.layers.last_mut()
                            && self.layer.is_some()
                        {
                            timer::place(l, false);
                            self.motion.play(0);
                        }
                    }
                    if ui.button("+ 文字").clicked() {
                        self.layer = scene
                            .add(Input::Text {
                                text: "直播标题".into(),
                                rgb: [255, 255, 255],
                                size: 64,
                            })
                            .ok();
                        if let Some(l) = scene.layers.last_mut()
                            && self.layer.is_some()
                        {
                            l.landscape.bounds = Rect {
                                x: 50,
                                y: 60,
                                w: 900,
                                h: 170,
                            };
                            l.portrait.bounds = Rect {
                                x: 60,
                                y: 70,
                                w: 880,
                                h: 140,
                            };
                        }
                    }
                    if ui
                        .button("+ 滚动文字")
                        .on_hover_text("添加可循环或只播放一次的横向公告条。")
                        .clicked()
                        && let Ok(id) = ticker::add(scene)
                    {
                        self.layer = Some(id);
                        self.motion.play(0);
                    }
                    for source in [Kind::Window, Kind::Display, Kind::Camera] {
                        if ui.button(format!("+ {}", capture::label(source))).clicked() {
                            self.layer = scene
                                .add(Input::Capture {
                                    standby_on_loss: false,
                                    source,
                                    stretch: false,
                                    target: None,
                                })
                                .ok();
                        }
                    }
                    if ui.button("+ 测试信号").clicked() {
                        self.layer = scene.add(Input::Pattern).ok();
                    }
                    if ui.button("+ 色块").clicked() {
                        self.layer = scene
                            .add(Input::Solid {
                                rgb: [235, 103, 35],
                            })
                            .ok();
                        if self.layer.is_some()
                            && let Some(l) = scene.layers.last_mut()
                        {
                            for view in [&mut l.landscape, &mut l.portrait] {
                                view.bounds = Rect {
                                    x: 100,
                                    y: 760,
                                    w: 800,
                                    h: 120,
                                };
                            }
                        }
                    }
                });
            };
            if compact {
                ui.menu_button("+ 添加图层", |ui| {
                    ui.set_min_width(145.);
                    add(ui);
                });
            } else {
                add(ui);
            }
        });
        self.balance
            .retain(self.deck.current(), self.canvas, self.layer, ui.ctx());
        if self.arrange.is_some() {
            self.balance = Default::default();
        }
        self.masks
            .retain(self.deck.current(), self.canvas, self.layer, ui.ctx());
        if self
            .crop
            .retain(self.deck.current(), self.canvas, self.layer, ui.ctx())
        {
            self.preview = None;
            self.render_error = None;
        }
        if self.host.independent {
            ui.add_space(6.);
            let card = egui::Frame::group(ui.style())
                .inner_margin(12)
                .corner_radius(9)
                .fill(if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(32, 40, 53)
                } else {
                    ui.visuals().faint_bg_color
                });
            if ui.available_width() >= 910. {
                let area = ui.available_rect_before_wrap();
                let mut right = area;
                right.min.x = right.max.x - 399.;
                let mut left = area;
                left.max.x = right.min.x - 14.;
                let panel = |ui: &mut egui::Ui, rect| {
                    ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    )
                };
                let mut details = panel(ui, right);
                let mut monitor = panel(ui, left);
                card.show(&mut details, |ui| self.details_card(ui, false));
                card.show(&mut monitor, |ui| {
                    self.canvas_card(ui, &before, canvas_before, false, bottom)
                });
                ui.advance_cursor_after_rect(details.min_rect().union(monitor.min_rect()));
            } else {
                // The output dock can narrow the edit area. Keep the draft
                // canvas above the expandable inspector even for tall forms.
                let jump = card
                    .show(ui, |ui| {
                        self.canvas_card(ui, &before, canvas_before, true, bottom)
                    })
                    .inner;
                ui.add_space(4.);
                let rendered = self.deck.current().clone();
                let details = card.show(ui, |ui| self.details_card(ui, true));
                if jump {
                    ui.scroll_to_rect(details.response.rect, Some(egui::Align::TOP));
                }
                if details.inner {
                    ui.scroll_to_rect(
                        egui::Rect::from_min_size(origin, egui::Vec2::ZERO),
                        Some(egui::Align::TOP),
                    );
                }
                if self.deck.current() != &rendered {
                    self.preview = None;
                    self.render_error = None;
                    ui.ctx().request_repaint();
                }
            }
        } else {
            self.inspector(ui);
            self.preview_scene(ui, &before, canvas_before, bottom);
        }
        // A missing image response (for example, a compositor failure)
        // must not leave an abandoned drag blocking future scene changes.
        if self.placement.active() && !ui.input(|i| i.pointer.primary_down()) {
            self.placement.cancel();
            self.preview = None;
            self.render_error = None;
            ui.ctx().request_repaint();
        }
        self.capture.focus(self.deck.current(), self.layer);
        self.save_draft(ui, &before, restoring, save);
    }
    fn save_draft(
        &mut self,
        ui: &mut egui::Ui,
        before: &Deck,
        restoring: bool,
        save: impl FnOnce(&Deck) -> Result<(), Box<dyn std::error::Error>>,
    ) {
        let changed = before != &self.deck;
        if changed {
            self.forget_revoked(before);
        }
        let retry = !self.error.is_empty() && ui.button("重试保存场景").clicked();
        if self.deck != self.saved
            && !ui.input(|i| i.pointer.primary_down())
            && (self.error.is_empty() || changed || retry)
        {
            match save(&self.deck) {
                Ok(()) => {
                    if !restoring {
                        if self.undo.len() >= 40 {
                            self.undo.remove(0);
                        }
                        self.undo.push(self.saved.clone());
                        self.redo.clear();
                    }
                    self.saved = self.deck.clone();
                    self.error.clear();
                }
                Err(e) => self.error = e.to_string(),
            }
        } else if self.deck == self.saved {
            self.error.clear();
        }
        if !self.error.is_empty() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("草稿未保存：{}", self.error),
            );
        } else if self.balance.active() {
            ui.weak("等待选择灰白参考 · Esc 取消");
        } else if self.crop.active() {
            ui.weak("裁剪尚未保存 · 预览后点「应用裁剪」 · Esc 取消");
        } else if self.placement.active() {
            ui.weak("松开保存到当前画幅 · Esc 取消 · Shift 拖角保持比例 · Alt 暂停吸附");
        } else if self.deck == self.saved {
            ui.weak(
                "本地预览 · 草稿已保存。拖动图层移动，拖动控制点缩放。位置和裁剪按各自画幅的千分比设置。",
            );
        }
    }

    fn details_card(&mut self, ui: &mut egui::Ui, stacked: bool) -> bool {
        ui.set_width(ui.available_width());
        let mut jump = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading("图层属性");
            if stacked {
                jump = ui.small_button("返回画布").clicked();
            }
            ui.weak(format!("{} 个图层", self.deck.current().layers.len()));
        });
        ui.separator();
        self.inspector(ui);
        jump
    }

    fn canvas_card(
        &mut self,
        ui: &mut egui::Ui,
        before: &Deck,
        canvas_before: Canvas,
        stacked: bool,
        bottom: f32,
    ) -> bool {
        let mut jump = false;
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.heading("场景预览");
            ui.weak(self.canvas.label());
            if self.media.audition.enabled() {
                ui.colored_label(egui::Color32::from_rgb(255, 184, 110), "试听中");
            } else {
                ui.weak("静音");
            }
            if stacked {
                jump = ui.small_button("转到图层属性").clicked();
            }
        });
        ui.add_space(4.);
        self.preview_scene(ui, before, canvas_before, bottom);
        jump
    }
    fn inspector(&mut self, ui: &mut egui::Ui) {
        if self.balance.active() {
            self.balance.controls(ui);
            return;
        }
        if self.crop.active() {
            ui.strong("画布裁剪");
            ui.label("拖出要保留的区域。拖动选区可平移，边角控制点可调整范围。按住 Shift 拖角保持选框比例。");
            ui.label("比例按钮按当前来源像素居中取景。选框外的黑边不参与裁剪。");
            ui.weak("只更改当前画幅的来源裁剪。应用后仍可撤销。需要扩大原区域时，请先在图层属性里重置裁剪。");
            return;
        }
        let index = self.deck.selected_index();
        let scene = &mut self.deck.scenes[index];
        ui.horizontal_wrapped(|ui| {
            ui.label("图层（上层在前）");
            for l in scene.layers.iter().rev() {
                let kind = layer_kind(l);
                ui.selectable_value(&mut self.layer, Some(l.id), format!("{kind} #{}", l.id));
            }
        });
        if let Some(i) = scene.layers.iter().position(|l| Some(l.id) == self.layer) {
            ui.horizontal_wrapped(|ui| {
                if self.host.independent {
                    ui.spacing_mut().slider_width = 65.;
                }
                ui.checkbox(&mut scene.layers[i].locked, "锁定");
                let unlocked = !scene.layers[i].locked;
                ui.add_enabled_ui(unlocked, |ui| {
                    let l = &mut scene.layers[i];
                    if !music(l) {
                        ui.checkbox(&mut l.layout_mut(self.canvas).visible, "显示");
                        ui.checkbox(&mut l.overlay,"净版录像隐藏").on_hover_text("只在本场选择净版录像时生效。图层下方内容会露出，声音去向仍由混音设置决定。");
                    }
                    if let Input::Solid { rgb } = &mut l.input {
                        ui.color_edit_button_srgb(rgb);
                    }
                    if !music(l) {
                        ui.add(
                            egui::Slider::new(&mut l.layout_mut(self.canvas).opacity, 0..=100)
                                .text("不透明度"),
                        );
                    }
                    if ui
                        .add_enabled(i + 1 < scene.layers.len(), egui::Button::new("上移"))
                        .clicked()
                    {
                        scene.layers.swap(i, i + 1);
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("下移")).clicked() {
                        scene.layers.swap(i, i - 1);
                    }
                    if ui.button("删除图层").clicked() {
                        scene.layers.remove(i);
                        self.layer = scene.layers.last().map(|l| l.id);
                    }
                });
            });
        }
        if let Some(layer) = scene.layers.iter_mut().find(|l| Some(l.id) == self.layer) {
            ui.add_enabled_ui(!layer.locked, |ui| {
                if let Input::Timer {timer}=&mut layer.input {
                    ui.push_id(("timer",scene.id,layer.id),|ui|timer::controls(ui,timer,&mut self.motion));
                }
                self.media.properties(ui, scene.id, layer, self.canvas);
                if let Input::Slideshow{show}=&mut layer.input{
                    self.media.slide_controls(ui,scene.id,layer.id,show,&mut self.motion);
                }
                if matches!(layer.input,Input::Text{..}) {
                    ui.push_id(("ticker",scene.id,layer.id),|ui|ticker::controls(ui,layer,&mut self.motion));
                }
                if music(layer) {
                    return;
                }
                self.capture
                    .controls(ui, (scene.id, layer.id), layer);
                if matches!(layer.input,Input::Capture{..}){
                    ui.horizontal_wrapped(|ui|{
                        ui.label("画面延迟");
                        ui.add(egui::DragValue::new(&mut layer.video_delay_ms).range(0..=orange_program::mix::MAX_MS).suffix(" ms"));
                        for ms in [0,100,200,400]{
                            ui.selectable_value(&mut layer.video_delay_ms,ms,if ms==0{"无延迟".to_string()}else{format!("{ms} ms")});
                        }
                    });
                    ui.weak("画面先到时增加延迟，声音先到时调整对应音轨。横竖屏共用，按节目帧率取最近整帧。本地预览为 25 fps。");
                }
                self.motion.properties(ui,scene.id,layer,self.canvas);
                rect_controls(ui, "裁剪", &mut layer.layout_mut(self.canvas).crop);
                let layout=layer.layout(self.canvas);
                let can_pick=layout.visible && layout.opacity==100 && !self.masks.active()
                    && !self.placement.active() && self.arrange.is_none();
                if effects::panel(ui, scene.id, layer, self.canvas,can_pick) {
                    self.balance.begin(scene.id,self.canvas,layer);
                }
            });
        }
        if let Some(id) = self.layer
            && self.masks.controls(ui, scene, id, self.canvas)
        {
            self.placement.cancel();
            self.preview = None;
            if scene
                .layers
                .iter()
                .find(|l| l.id == id)
                .is_some_and(|l| l.motion.get(self.canvas).is_some() || l.slideshow().is_some())
            {
                self.motion.freeze();
            }
        }
        self.host.controls(ui, scene);
        if scene.layers.iter().any(|l| l.input == Input::Pattern) {
            ui.checkbox(&mut scene.tone, "该场景播出时发送同步提示音（预览静音）");
        } else {
            scene.tone = false;
        }
    }
    fn preview_scene(
        &mut self,
        ui: &mut egui::Ui,
        before: &Deck,
        canvas_before: Canvas,
        bottom: f32,
    ) {
        if before != &self.deck || canvas_before != self.canvas {
            self.placement.cancel();
            self.preview = None;
            self.render_error = None;
        }
        let preview_sample = self.start.elapsed().as_millis() as u64 / 40 * 1920;
        self.capture.sample(ui, self.deck.current(), preview_sample);
        if self.media.resolve(ui, self.deck.current()) {
            self.draw(ui, bottom);
        } else {
            self.placement.cancel();
            self.crop.cancel(Some("素材已变化，裁剪已取消。"));
            if self.host.independent && self.media.audition.active() {
                self.media.preview(
                    ui,
                    self.deck.current(),
                    preview_sample,
                    &mut self.capture.frames.frames,
                );
            }
            self.preview = None;
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, bottom: f32) {
        let i = self.deck.selected_index();
        let scene = &mut self.deck.scenes[i];
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.compare_clean, "对比净版录像");
            if self.arrange.is_some() {
                return;
            }
            if !self.balance.active()
                && !self.masks.active()
                && !self.placement.active()
                && self
                    .crop
                    .controls(ui, scene, self.canvas, self.layer, &mut self.motion)
            {
                self.preview = None;
                self.render_error = None;
            }
            if !self.balance.active()
                && !self.masks.active()
                && !self.crop.active()
                && self.placement.controls(
                    ui,
                    scene.layers.iter_mut().find(|l| Some(l.id) == self.layer),
                    self.canvas,
                    &self.motion,
                )
            {
                self.preview = None;
                self.render_error = None;
            }
            if self.compare_clean {
                ui.weak("左侧为节目草稿，右侧为净版参考。录像方式在输出设置中选择。");
            } else if scene.layers.iter().any(|l| l.overlay) {
                ui.weak("含净版隐藏图层。普通录像仍显示这些图层。");
            }
        });
        if !self.crop.active() && self.arrange.is_none() {
            self.motion.transport(ui, scene);
        }
        let motion_clock = self
            .arrange
            .as_ref()
            .map_or_else(|| self.motion.clock(), Group::clock);
        let tick = self.start.elapsed().as_millis() as u64 / 40;
        let sample = tick * u64::from(SAMPLE_RATE) / 25;
        self.media
            .preview(ui, scene, sample, &mut self.capture.frames.frames);
        self.host
            .preview(ui, scene, sample, &mut self.capture.frames.frames);
        if self.preview.is_none() {
            if let Some(e) = self.render_error {
                ui.colored_label(ui.visuals().error_fg_color, e);
                if ui.button("重试生成预览").clicked() {
                    self.render_error = None;
                }
                return;
            }
            let staged = self
                .crop
                .staged(scene)
                .or_else(|| self.placement.staged(scene, self.canvas, &self.motion));
            let mut mixer = match Compositor::with_pictures(
                self.arrange
                    .as_ref()
                    .map(Group::view)
                    .or(staged.as_ref())
                    .unwrap_or(scene),
                self.canvas,
                true,
                self.media.pictures(),
            ) {
                Ok(mixer) => mixer,
                Err(e) => {
                    self.render_error = Some(e);
                    ui.ctx().request_repaint();
                    return;
                }
            };
            let size = mixer.size();
            let mut pixels = vec![0; size[0] * size[1] * 4];
            mixer.render_scene(
                sample,
                motion_clock,
                &mut pixels,
                &self.capture.frames.frames,
                |id| self.media.presentation(id),
            );
            if let Err(e) = self.host.credit(scene, self.canvas, size, &mut pixels) {
                self.render_error = Some(e);
                return;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
            let texture = ui
                .ctx()
                .load_texture("scene-draft", image, egui::TextureOptions::LINEAR);
            self.preview = Some(Preview {
                mixer,
                pixels,
                texture,
                clean: None,
                tick,
                motion_clock,
            });
        }
        let p = self.preview.as_mut().unwrap();
        let redraw = self.media.take_redraw() || p.tick != tick || p.motion_clock != motion_clock;
        if redraw {
            p.mixer.render_scene(
                sample,
                motion_clock,
                &mut p.pixels,
                &self.capture.frames.frames,
                |id| self.media.presentation(id),
            );
            if let Err(e) = self
                .host
                .credit(scene, self.canvas, p.mixer.size(), &mut p.pixels)
            {
                self.render_error = Some(e);
                return;
            }
            p.texture.set(
                egui::ColorImage::from_rgba_unmultiplied(p.mixer.size(), &p.pixels),
                egui::TextureOptions::LINEAR,
            );
            p.tick = tick;
            p.motion_clock = motion_clock;
        }
        if !self.compare_clean {
            p.clean = None;
        } else if redraw || p.clean.is_none() {
            let mut pixels = vec![0; p.pixels.len()];
            p.mixer.clean_frame(&mut pixels);
            if let Err(e) = self
                .host
                .credit(scene, self.canvas, p.mixer.size(), &mut pixels)
            {
                self.render_error = Some(e);
                return;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied(p.mixer.size(), &pixels);
            if let Some(texture) = &mut p.clean {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                p.clean = Some(ui.ctx().load_texture(
                    "clean-draft",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        let size = p.texture.size_vec2();
        let cap = if self.host.independent {
            let height = if scene.clips().next().is_some() {
                315.
            } else {
                455.
            };
            // Toolbars can wrap differently with local fonts, the Mac
            // capture notice and the current set of layer controls.
            let room = bottom - ui.next_widget_position().y;
            room.clamp(88., height) / size.y
        } else {
            1.5
        };
        let available = if self.compare_clean {
            (ui.available_width() - ui.spacing().item_spacing.x) / 2.
        } else {
            ui.available_width()
        };
        // The portrait height cap may be below the usual 10% floor.
        let scale = (available / size.x).clamp(0.1_f32.min(cap), cap);
        let offset = if self.host.independent {
            ((available - size.x * scale) * if self.compare_clean { 1. } else { 0.5 }).max(0.)
        } else {
            0.
        };
        let image = egui::Image::from_texture(&p.texture)
            .fit_to_exact_size(size * scale)
            .sense(egui::Sense::click_and_drag());
        let res = if offset > 0. || p.clean.is_some() {
            ui.horizontal(|ui| {
                if offset > 0. {
                    ui.add_space(offset);
                }
                let response = ui.add(image);
                if let Some(clean) = &p.clean {
                    ui.add(egui::Image::from_texture(clean).fit_to_exact_size(size * scale));
                }
                response
            })
            .inner
        } else {
            ui.add(image)
        };
        let canvas = self.canvas;
        if let Some(group) = &mut self.arrange {
            if group.interact(ui, &res, &self.placement) {
                self.preview = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        self.balance.retain(scene, canvas, self.layer, ui.ctx());
        if self.balance.active() {
            if self
                .balance
                .draw(ui, &res, scene, p, &self.capture.frames.issues)
            {
                self.preview = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        self.masks.retain(scene, canvas, self.layer, ui.ctx());
        if self.crop.active() {
            if self.crop.draw(ui, &res, scene, &p.mixer) {
                self.preview = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        if self.masks.active() {
            if self.masks.draw(ui, &res, scene, &p.mixer) {
                self.preview = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        if self
            .placement
            .interact(ui, &res, scene, canvas, &self.motion, &mut self.layer)
        {
            self.preview = None;
            ui.ctx().request_repaint();
        }
    }
}

fn layer_kind(l: &Layer) -> &'static str {
    match l.input {
        Input::Avatar { .. } => "虚拟形象",
        Input::Media { ref clip } => {
            if clip.file.format.video() {
                "视频"
            } else {
                "音乐"
            }
        }
        Input::Capture { source, .. } => capture::label(source),
        Input::Pattern => "测试信号",
        Input::Timer { .. } => "计时器",
        Input::Solid { .. } => "色块",
        Input::Image { .. } => "图片",
        Input::Slideshow { .. } => "图片轮播",
        Input::Text { .. } if l.ticker.is_some() => "滚动文字",
        Input::Text { .. } => "文字",
    }
}

fn music(l: &Layer) -> bool {
    matches!(&l.input,Input::Media{clip} if !clip.file.format.video())
}

fn rect_controls(ui: &mut egui::Ui, title: &str, b: &mut Rect) {
    ui.push_id(title, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(title);
            ui.add(
                egui::DragValue::new(&mut b.x)
                    .range(0..=SCALE - b.w)
                    .prefix("X "),
            );
            ui.add(
                egui::DragValue::new(&mut b.y)
                    .range(0..=SCALE - b.h)
                    .prefix("Y "),
            );
            ui.add(
                egui::DragValue::new(&mut b.w)
                    .range(10..=SCALE - b.x)
                    .prefix("宽 "),
            );
            ui.add(
                egui::DragValue::new(&mut b.h)
                    .range(10..=SCALE - b.y)
                    .prefix("高 "),
            );
            if ui.small_button("重置").clicked() {
                *b = Rect::FULL;
            }
        })
    });
}
