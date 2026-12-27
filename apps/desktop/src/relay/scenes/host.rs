use eframe::egui;
use orange_avatar::{
    Asset,
    layer::{self, Feed, Frame},
};
use orange_program::{
    canvas::Canvas,
    scene::{Input, Rect, Scene, capture::Frames},
};

#[derive(Default)]
pub(super) struct Host {
    pub(super) selected: Option<Asset>,
    pub independent: bool,
    name: String,
    renderer: Option<Feed>,
    frame: Option<Frame>,
    last: Option<u64>,
    demo: bool,
}
impl Host {
    pub fn select(&mut self, asset: &Asset, name: &str) {
        if self.selected.as_ref() != Some(asset) {
            self.stop();
            self.selected = Some(asset.clone());
            self.name = name.to_owned();
        }
    }
    pub fn stop(&mut self) {
        self.renderer = None;
        self.frame = None;
        self.last = None;
    }
    pub(super) fn layout_choice(&self) -> Option<(&str, &str)> {
        self.digest().map(|id| (id, self.name.as_str()))
    }
    fn digest(&self) -> Option<&str> {
        self.selected.as_ref()?.content_digest().ok()
    }
    pub fn ready(&self, scene: &Scene) -> bool {
        scene
            .host()
            .is_none_or(|key| Some(key) == self.digest() && self.frame.is_some())
    }
    pub fn add(&self, ui: &mut egui::Ui, scene: &mut Scene) -> Option<u32> {
        if !ui
            .add_enabled(self.selected.is_some(), egui::Button::new("+ 虚拟形象"))
            .on_hover_text("使用当前选定的 2D、GLB 或 VRM 角色")
            .clicked()
        {
            return None;
        }
        let digest = self.digest()?.to_owned();
        if let Some(layer) = scene
            .layers
            .iter()
            .find(|l| matches!(l.input, Input::Avatar { .. }))
        {
            return Some(layer.id);
        }
        let id = scene.add(Input::Avatar { digest }).ok()?;
        let layer = scene.layers.last_mut()?;
        layer.landscape.bounds = Rect {
            x: 550,
            y: 180,
            w: 440,
            h: 800,
        };
        layer.portrait.bounds = Rect {
            x: 80,
            y: 485,
            w: 840,
            h: 500,
        };
        Some(id)
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, scene: &mut Scene) {
        let Some(layer) = scene
            .layers
            .iter()
            .find(|l| matches!(l.input, Input::Avatar { .. }))
        else {
            self.stop();
            return;
        };
        let Input::Avatar { digest } = &layer.input else {
            return;
        };
        if self.digest() != Some(digest.as_str()) {
            self.stop();
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "当前角色与场景版本不匹配。请选择原角色或明确替换场景中的形象。",
            );
            if let Some(next) = self.digest()
                && ui
                    .add_enabled(
                        !scene
                            .layers
                            .iter()
                            .any(|l| l.locked && matches!(l.input, Input::Avatar { .. })),
                        egui::Button::new(format!(
                            "改用{}角色 · {}",
                            if self.independent { "所选" } else { "房间" },
                            self.name
                        )),
                    )
                    .clicked()
            {
                for l in &mut scene.layers {
                    if let Input::Avatar { digest } = &mut l.input {
                        *digest = next.to_owned();
                    }
                }
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}角色 · {}",
                    if self.independent { "所选" } else { "房间" },
                    self.name
                ));
                ui.checkbox(&mut self.demo, "预览口型（静音）");
                ui.weak("场景包只保存版本标识和布局，移交时需另备对应角色。");
            });
        }
    }
    pub fn preview(&mut self, ui: &mut egui::Ui, scene: &Scene, sample: u64, frames: &mut Frames) {
        let Some(key) = scene.host() else {
            self.stop();
            return;
        };
        if self.digest() != Some(key) {
            self.stop();
            return;
        }
        if self.renderer.is_none() {
            match Feed::open(self.selected.clone().unwrap(), 320) {
                Ok(feed) => self.renderer = Some(feed),
                Err(_) => {
                    ui.colored_label(ui.visuals().error_fg_color, "无法启动角色预览");
                    return;
                }
            }
        }
        let feed = self.renderer.as_ref().unwrap();
        if self.last != Some(sample) {
            let mouth = if self.demo {
                [0, 38, 92, 48, 0][(sample / 7680 % 5) as usize]
            } else {
                0
            };
            feed.request(layer::pose(sample, mouth));
            self.last = Some(sample);
        }
        match feed.latest() {
            Ok(frame) => {
                scene.place_host(frames, frame.for_mouth(if self.demo { 100 } else { 0 }));
                self.frame = Some(frame);
            }
            Err(e) => {
                self.frame = None;
                ui.weak(e);
            }
        }
    }
    pub fn credit(
        &self,
        scene: &Scene,
        canvas: Canvas,
        size: [usize; 2],
        pixels: &mut [u8],
    ) -> Result<(), &'static str> {
        if scene.shows_host(canvas)
            && let Some(credit) = self.frame.as_ref().and_then(|f| f.credit.as_ref())
        {
            credit
                .paint_rgba(size[0] as u32, size[1] as u32, pixels)
                .map_err(|_| "无法显示模型署名")?;
        }
        Ok(())
    }
}
