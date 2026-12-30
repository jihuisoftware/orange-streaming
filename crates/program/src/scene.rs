//! Portable room drafts. Only a validated copy of a single scene goes on air.
use crate::{canvas::Canvas, signal::TestPattern};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod assets;
pub mod automation;
pub mod blueprint;
pub mod capture;
pub mod card;
pub mod effects;
pub mod live_layers;
pub mod live_text;
pub mod media;
pub mod motion;
pub mod playlist;
pub mod privacy;
pub mod recall;
mod render;
pub mod reuse;
pub mod slideshow;
pub mod subtitles;
pub mod ticker;
pub mod timer;
pub mod timing;
pub mod transition;
pub(crate) mod typography;
pub use assets::{ImageStore, Pictures};
pub use render::{Compositor, PreparedText};
pub use typography::chinese_font;

pub const MAX_SCENES: usize = 32;
pub const MAX_LAYERS: usize = 12;
pub const SCALE: u16 = 1000;

/// In thousandths of the parent canvas (placement) or input (crop).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl Rect {
    pub const FULL: Self = Self {
        x: 0,
        y: 0,
        w: SCALE,
        h: SCALE,
    };
    fn valid(self) -> bool {
        self.w >= 10
            && self.h >= 10
            && self.x.saturating_add(self.w) <= SCALE
            && self.y.saturating_add(self.h) <= SCALE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "effects::Effects::bypass")]
    pub effects: effects::Effects,
    pub bounds: Rect,
    pub crop: Rect,
    pub opacity: u8,
    pub visible: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            effects: Default::default(),
            bounds: Rect::FULL,
            crop: Rect::FULL,
            opacity: 100,
            visible: true,
        }
    }
}

/// All pattern layers refer to the same timed input. A solid is an inline colour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    /// Only the immutable identity is portable. Resolve through the room's
    /// approved actor library, never a file path supplied by a scene.
    Avatar {
        digest: String,
    },
    Media {
        clip: media::Clip,
    },
    Capture {
        source: capture::Kind,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        standby_on_loss: bool,
        #[serde(default)]
        stretch: bool,
        // Native identities never travel inside a saved draft or a portable package.
        #[serde(skip)]
        target: Option<capture::Target>,
    },
    Pattern,
    Timer {
        timer: timer::Timer,
    },
    Solid {
        rgb: [u8; 3],
    },
    Slideshow {
        show: slideshow::Show,
    },
    Image {
        digest: String,
        #[serde(default)]
        stretch: bool,
    },
    Text {
        text: String,
        rgb: [u8; 3],
        size: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// Omit this visual only from a separately selected clean recording.
    /// Audio routing and all source privacy protections remain unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overlay: bool,
    /// Scroll within a text layer's window, independently of motion of the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticker: Option<ticker::Ticker>,
    /// Source-relative blackouts. The original file and capture frames stay intact.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Rect>,
    /// Reviewed acquisition dimensions, before delay, effects, crop or layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_size: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "motion::Tracks::empty")]
    pub motion: motion::Tracks,
    /// Per acquisition layer, shared by both canvases.
    #[serde(default, skip_serializing_if = "timing::zero")]
    pub video_delay_ms: u16,
    pub id: u32,
    pub input: Input,
    pub locked: bool,
    pub landscape: Layout,
    pub portrait: Layout,
}
impl Layer {
    pub fn layout(&self, canvas: Canvas) -> Layout {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
    pub fn layout_mut(&mut self, canvas: Canvas) -> &mut Layout {
        match canvas {
            Canvas::Landscape => &mut self.landscape,
            Canvas::Portrait => &mut self.portrait,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub id: u32,
    pub name: String,
    pub background: [u8; 3],
    /// Bottom to top. The audio send is independent of how often the source is drawn.
    pub layers: Vec<Layer>,
    pub tone: bool,
    next_layer: u32,
}
impl Scene {
    pub fn host(&self) -> Option<&str> {
        self.layers.iter().find_map(|l| match &l.input {
            Input::Avatar { digest }
                if [l.landscape, l.portrait]
                    .iter()
                    .any(|p| p.visible && p.opacity > 0) =>
            {
                Some(digest.as_str())
            }
            _ => None,
        })
    }
    pub fn shows_host(&self, canvas: Canvas) -> bool {
        self.layers.iter().any(|l| {
            matches!(l.input, Input::Avatar { .. })
                && l.layout(canvas).visible
                && l.layout(canvas).opacity > 0
        })
    }
    pub fn place_host(
        &self,
        frames: &mut capture::Frames,
        image: std::sync::Arc<image::RgbaImage>,
    ) {
        for l in &self.layers {
            if matches!(l.input, Input::Avatar { .. }) {
                frames.insert(l.id, image.clone());
            }
        }
    }
    pub fn new(id: u32, name: String) -> Self {
        Self {
            id,
            name,
            background: [20, 32, 48],
            layers: Vec::new(),
            tone: false,
            next_layer: 1,
        }
    }
    fn allocate_layer_id(&mut self) -> Result<u32, &'static str> {
        let id = self.next_layer;
        self.next_layer = id.checked_add(1).ok_or("图层编号已用尽")?;
        Ok(id)
    }
    pub fn add(&mut self, input: Input) -> Result<u32, &'static str> {
        if self.layers.len() >= MAX_LAYERS {
            return Err("图层数量已达上限");
        }
        let id = self.allocate_layer_id()?;
        self.layers.push(Layer {
            overlay: false,
            ticker: None,
            masks: Vec::new(),
            capture_size: None,
            motion: Default::default(),
            video_delay_ms: 0,
            id,
            input,
            locked: false,
            landscape: Layout::default(),
            portrait: Layout::default(),
        });
        Ok(id)
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.id == 0
            || self.name.trim().is_empty()
            || self.name.chars().count() > 40
            || self.name.chars().any(char::is_control)
        {
            return Err("场景名称应为 1–40 个可见字符");
        }
        let mut ids = HashSet::new();
        let mut host = None;
        let mut pages = 0;
        if self.layers.len() > MAX_LAYERS || self.next_layer == 0 {
            return Err("场景图层无效");
        }
        for layer in &self.layers {
            match &layer.input {
                Input::Avatar { digest } => {
                    if !assets::valid_digest(digest) {
                        return Err("虚拟形象标识无效");
                    }
                    if host
                        .replace(digest)
                        .is_some_and(|previous| previous != digest)
                    {
                        return Err("同一场景的形象图层需使用同一个角色版本");
                    }
                }
                Input::Media { clip } => clip.validate()?,
                Input::Timer { timer } => timer.validate()?,
                Input::Slideshow { show } => {
                    show.validate()?;
                    pages += show.slides.len();
                    if pages > slideshow::MAX_SLIDES {
                        return Err("每个场景最多使用 24 张轮播图片");
                    }
                }
                Input::Image { digest, .. } if !assets::valid_digest(digest) => {
                    return Err("图片标识无效");
                }
                Input::Text { text, size, .. }
                    if !live_text::valid_text(text) || !(12..=160).contains(size) =>
                {
                    return Err("文字需为 1–120 字，最多 4 行，字号 12–160");
                }
                _ => {}
            }
            if layer.overlay
                && matches!(&layer.input,Input::Media{clip} if !clip.file.format.video())
            {
                return Err("纯音频素材没有可排除的画面");
            }
            if !layer.motion.empty()
                && matches!(&layer.input,Input::Media{clip} if !clip.file.format.video())
            {
                return Err("纯音频素材不能设置画面关键帧");
            }
            if let Some(ticker) = layer.ticker {
                if !matches!(layer.input, Input::Text { .. }) {
                    return Err("只有文字图层可以滚动");
                }
                ticker.validate()?;
            }
            layer.motion.validate()?;
            layer.validate_masks()?;
            layer.validate_capture_size()?;
            if layer.video_delay_ms > crate::mix::MAX_MS
                || (layer.video_delay_ms != 0 && !matches!(layer.input, Input::Capture { .. }))
            {
                return Err("仅采集图层支持 0–1000 ms 画面延迟");
            }
            if layer.id == 0 || layer.id >= self.next_layer || !ids.insert(layer.id) {
                return Err("图层编号无效");
            }
            for l in [layer.landscape, layer.portrait] {
                l.effects.validate()?;
                if !l.bounds.valid() || !l.crop.valid() || l.opacity > 100 {
                    return Err("位置、裁剪或透明度超出范围");
                }
            }
        }
        if self.tone && !self.layers.iter().any(|l| l.input == Input::Pattern) {
            return Err("同步提示音需要测试信号来源");
        }
        Ok(())
    }
    pub fn audio(&self, start: u64, pcm: &mut [i16]) {
        TestPattern { tone: self.tone }.audio(start, pcm);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    version: u32,
    next_scene: u32,
    pub selected: u32,
    pub scenes: Vec<Scene>,
}
impl Default for Deck {
    fn default() -> Self {
        let mut full = Scene::new(1, "全屏测试".into());
        full.add(Input::Pattern).unwrap();
        let mut inset = full.clone();
        inset.id = 2;
        inset.name = "画中画".into();
        inset.layers[0].landscape.bounds = Rect {
            x: 600,
            y: 600,
            w: 360,
            h: 360,
        };
        inset.layers[0].portrait.bounds = Rect {
            x: 440,
            y: 430,
            w: 500,
            h: 500,
        };
        Self {
            version: 1,
            next_scene: 3,
            selected: 1,
            scenes: vec![full, inset],
        }
    }
}
impl Deck {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 || self.scenes.len() > MAX_SCENES {
            return Err("场景版本或数量无效");
        }
        let mut ids = HashSet::new();
        for scene in &self.scenes {
            scene.validate()?;
            if scene.id >= self.next_scene || !ids.insert(scene.id) {
                return Err("场景编号无效");
            }
        }
        if !ids.contains(&self.selected) {
            return Err("找不到所选场景");
        }
        Ok(())
    }
    pub fn selected_index(&self) -> usize {
        self.scenes
            .iter()
            .position(|s| s.id == self.selected)
            .expect("validated scene selection")
    }
    pub fn current(&self) -> &Scene {
        &self.scenes[self.selected_index()]
    }
    pub fn create(&mut self, copy: bool) -> Result<(), &'static str> {
        let id = self.next_scene;
        let next = if copy {
            let mut next = self.current().clone();
            next.name = format!("{} · 副本", next.name.chars().take(35).collect::<String>());
            next
        } else {
            Scene::new(id, format!("场景 {id}"))
        };
        self.append(next)
    }
    /// Imported scene IDs are local to the sender. Never replace a room scene
    /// just because the sender used the same number.
    pub fn append(&mut self, mut next: Scene) -> Result<(), &'static str> {
        if self.scenes.len() >= MAX_SCENES {
            return Err("场景数量已达上限");
        }
        let id = self.next_scene;
        next.id = id;
        next.validate()?;
        self.next_scene = id.checked_add(1).ok_or("场景编号已用尽")?;
        self.scenes.push(next);
        self.selected = id;
        Ok(())
    }
    pub fn remove_selected(&mut self) -> Result<(), &'static str> {
        if self.scenes.len() <= 1 {
            return Err("至少保留一个场景");
        }
        let i = self.selected_index();
        self.scenes.remove(i);
        self.selected = self.scenes[i.min(self.scenes.len() - 1)].id;
        Ok(())
    }
}
