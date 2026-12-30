//! A layout file contains structural data only. It cannot name an asset,
//! address a device, supply arbitrary copy or request a network operation.
//! Bindings are process-local and are deliberately not serializable.
use super::{
    Canvas, Input, Layout, MAX_LAYERS, MAX_SCENES, Rect, Scene,
    capture::Kind,
    media::{Clip, Fades, Format, MediaFile, Sends},
    motion::Tracks,
    slideshow::{End, MAX_SLIDES, Show, Slide},
    subtitles::{Placement, Subtitles},
    timer::{Finish, Timer},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "布局文件格式、版本或素材编号无效";
const MISSING: &str = "请填入匹配的素材或明确跳过";
const MAX_BYTES: usize = 2 * 1024 * 1024;
const VERSION: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Image,
    Video,
    Audio,
    Subtitles,
    Presenter,
    Text,
    EndMessage,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
            Self::Subtitles => "字幕",
            Self::Presenter => "虚拟形象",
            Self::Text => "文字",
            Self::EndMessage => "计时结束文字",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    Image(String),
    Media(MediaFile),
    Presenter(String),
    Text(String),
    Omit,
}

impl Binding {
    pub fn fits(&self, role: Role) -> bool {
        match self {
            Self::Image(_) => role == Role::Image,
            Self::Presenter(_) => role == Role::Presenter,
            Self::Text(_) => matches!(role, Role::Text | Role::EndMessage),
            Self::Media(f) => match f.format {
                Format::Mp4 => role == Role::Video,
                Format::Srt => role == Role::Subtitles,
                Format::Wav | Format::M4a | Format::Mp3 => role == Role::Audio,
            },
            Self::Omit => true,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Captions {
    slot: u16,
    landscape: Placement,
    portrait: Placement,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Ending {
    Zero {},
    Hide {},
    Message { slot: u16 },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageImage {
    slot: u16,
    duration_ms: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    Pattern {},
    Solid {
        rgb: [u8; 3],
    },
    Capture {
        source: Kind,
        standby_on_loss: bool,
        stretch: bool,
    },
    Slideshow {
        slides: Vec<PageImage>,
        stretch: bool,
        end: End,
        start_paused: bool,
    },
    Image {
        slot: u16,
        stretch: bool,
    },
    Presenter {
        slot: u16,
    },
    Text {
        slot: u16,
        size: u16,
        rgb: [u8; 3],
    },
    Timer {
        countdown: Option<u32>,
        size: u16,
        rgb: [u8; 3],
        warning_seconds: u32,
        warning_rgb: [u8; 3],
        bar: bool,
        finish: Ending,
    },
    Media {
        slot: u16,
        video: bool,
        stretch: bool,
        repeat: bool,
        hide_at_end: bool,
        fades: Fades,
        sends: Sends,
        captions: Option<Captions>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    overlay: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ticker: Option<super::ticker::Ticker>,
    source: Source,
    landscape: Layout,
    portrait: Layout,
    #[serde(default, skip_serializing_if = "Tracks::empty")]
    motion: Tracks,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    masks: Vec<Rect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capture_size: Option<[u32; 2]>,
    video_delay_ms: u16,
    locked: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    background: [u8; 3],
    layers: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    slots: Vec<Role>,
    scenes: Vec<Page>,
}

/// Fields are private so all consumers see a checked document.
pub struct Blueprint(Document);

#[derive(Default)]
struct Slots<'a>(Vec<(Role, Option<&'a str>)>);
impl<'a> Slots<'a> {
    fn number(&mut self, role: Role, digest: Option<&'a str>) -> u16 {
        if digest.is_some()
            && let Some(i) = self.0.iter().position(|entry| *entry == (role, digest))
        {
            return i as u16 + 1;
        }
        self.0.push((role, digest));
        self.0.len() as u16
    }
    fn describe(&mut self, source: &'a Input) -> Source {
        match source {
            Input::Solid { rgb } => Source::Solid { rgb: *rgb },
            Input::Pattern => Source::Pattern {},
            Input::Capture {
                source,
                standby_on_loss,
                stretch,
                ..
            } => Source::Capture {
                source: *source,
                standby_on_loss: *standby_on_loss,
                stretch: *stretch,
            },
            Input::Text { size, rgb, .. } => Source::Text {
                slot: self.number(Role::Text, None),
                rgb: *rgb,
                size: *size,
            },
            Input::Avatar { digest } => Source::Presenter {
                slot: self.number(Role::Presenter, Some(digest)),
            },
            Input::Slideshow { show } => Source::Slideshow {
                slides: show
                    .slides
                    .iter()
                    .map(|s| PageImage {
                        slot: self.number(Role::Image, Some(&s.digest)),
                        duration_ms: s.duration_ms,
                    })
                    .collect(),
                stretch: show.stretch,
                end: show.end,
                start_paused: show.start_paused,
            },
            Input::Image { digest, stretch } => Source::Image {
                slot: self.number(Role::Image, Some(digest)),
                stretch: *stretch,
            },
            Input::Media { clip } => {
                let video = clip.file.format.video();
                let slot = self.number(
                    if video { Role::Video } else { Role::Audio },
                    Some(&clip.file.digest),
                );
                Source::Media {
                    slot,
                    video,
                    repeat: clip.repeat,
                    stretch: clip.stretch,
                    hide_at_end: clip.hide_at_end,
                    fades: clip.fades,
                    sends: clip.sends,
                    captions: clip.subtitles.as_ref().map(|s| Captions {
                        slot: self.number(Role::Subtitles, Some(&s.file.digest)),
                        landscape: s.landscape,
                        portrait: s.portrait,
                    }),
                }
            }
            Input::Timer { timer } => Source::Timer {
                countdown: timer.countdown,
                rgb: timer.rgb,
                size: timer.size,
                warning_rgb: timer.warning_rgb,
                warning_seconds: timer.warning_seconds,
                bar: timer.bar,
                finish: match timer.finish {
                    Finish::Message { .. } => Ending::Message {
                        slot: self.number(Role::EndMessage, None),
                    },
                    Finish::Zero => Ending::Zero {},
                    Finish::Hide => Ending::Hide {},
                },
            },
        }
    }
}

impl Source {
    fn slots(&self) -> Vec<(u16, Role)> {
        match *self {
            Self::Slideshow { ref slides, .. } => {
                slides.iter().map(|s| (s.slot, Role::Image)).collect()
            }
            Self::Image { slot, .. } => vec![(slot, Role::Image)],
            Self::Presenter { slot } => vec![(slot, Role::Presenter)],
            Self::Text { slot, .. } => vec![(slot, Role::Text)],
            Self::Timer {
                finish: Ending::Message { slot },
                ..
            } => vec![(slot, Role::EndMessage)],
            Self::Media {
                slot,
                video,
                captions,
                ..
            } => {
                let mut slots = vec![(slot, if video { Role::Video } else { Role::Audio })];
                if let Some(c) = captions {
                    slots.push((c.slot, Role::Subtitles));
                }
                slots
            }
            _ => vec![],
        }
    }

    fn bind(self, values: &[Option<Binding>]) -> Result<Option<Input>> {
        let get = |n: u16| {
            values
                .get(usize::from(n).wrapping_sub(1))
                .and_then(Option::as_ref)
                .ok_or(MISSING)
        };
        for (slot, role) in self.slots() {
            let v = get(slot)?;
            if !v.fits(role) {
                return Err(MISSING);
            }
            if matches!(v, Binding::Omit)
                && !matches!(self, Self::Slideshow { .. })
                && !matches!(role, Role::EndMessage | Role::Subtitles)
            {
                return Ok(None);
            }
        }
        Ok(Some(match self {
            Self::Pattern {} => Input::Pattern,
            Self::Solid { rgb } => Input::Solid { rgb },
            Self::Capture {
                source,
                standby_on_loss,
                stretch,
            } => Input::Capture {
                source,
                standby_on_loss,
                stretch,
                target: None,
            },
            Self::Slideshow {
                slides,
                stretch,
                end,
                start_paused,
            } => {
                if !(1..=MAX_SLIDES).contains(&slides.len()) {
                    return Err(INVALID);
                }
                let mut local = Vec::new();
                for item in slides {
                    if let Binding::Image(digest) = get(item.slot)? {
                        local.push(Slide {
                            digest: digest.clone(),
                            duration_ms: item.duration_ms,
                        });
                    }
                }
                if local.is_empty() {
                    return Ok(None);
                }
                Input::Slideshow {
                    show: Show {
                        slides: local,
                        stretch,
                        end,
                        start_paused,
                    },
                }
            }
            Self::Image { slot, stretch } => {
                let Binding::Image(digest) = get(slot)? else {
                    return Err(MISSING);
                };
                Input::Image {
                    digest: digest.clone(),
                    stretch,
                }
            }
            Self::Presenter { slot } => {
                let Binding::Presenter(digest) = get(slot)? else {
                    return Err(MISSING);
                };
                Input::Avatar {
                    digest: digest.clone(),
                }
            }
            Self::Text { slot, size, rgb } => {
                let Binding::Text(text) = get(slot)? else {
                    return Err(MISSING);
                };
                Input::Text {
                    text: text.clone(),
                    size,
                    rgb,
                }
            }
            Self::Timer {
                countdown,
                size,
                rgb,
                warning_seconds,
                warning_rgb,
                bar,
                finish,
            } => Input::Timer {
                timer: Timer {
                    countdown,
                    size,
                    rgb,
                    warning_seconds,
                    warning_rgb,
                    bar,
                    finish: match finish {
                        Ending::Message { slot } => match get(slot)? {
                            Binding::Text(text) => Finish::Message { text: text.clone() },
                            Binding::Omit => Finish::Zero,
                            _ => return Err(MISSING),
                        },
                        Ending::Zero {} => Finish::Zero,
                        Ending::Hide {} => Finish::Hide,
                    },
                },
            },
            Self::Media {
                slot,
                repeat,
                hide_at_end,
                stretch,
                sends,
                fades,
                captions,
                ..
            } => {
                let Binding::Media(file) = get(slot)? else {
                    return Err(MISSING);
                };
                let mut clip = Clip::new(file.clone());
                clip.audio.muted = true;
                clip.repeat = repeat;
                clip.hide_at_end = hide_at_end;
                clip.stretch = stretch;
                clip.sends = sends;
                clip.fades = fades;
                if let Some(c) = captions
                    && let Binding::Media(file) = get(c.slot)?
                {
                    clip.subtitles = Some(Box::new(Subtitles {
                        file: file.clone(),
                        shift_ms: 0,
                        landscape: c.landscape,
                        portrait: c.portrait,
                    }));
                }
                Input::Media { clip }
            }
        }))
    }
}

impl Page {
    pub fn background(&self) -> [u8; 3] {
        self.background
    }
    /// A schematic can be drawn without opening any source.
    pub fn outlines(
        &self,
        canvas: Canvas,
    ) -> impl Iterator<Item = (usize, Layout, &'static str, Option<u16>)> + '_ {
        self.layers.iter().enumerate().filter_map(move |(i, l)| {
            let label = match l.source {
                Source::Slideshow { .. } => "图片轮播",
                Source::Image { .. } => "图片",
                Source::Presenter { .. } => "形象",
                Source::Media { video: true, .. } => "视频",
                Source::Media { .. } => return None,
                Source::Capture {
                    source: Kind::Window,
                    ..
                } => "窗口",
                Source::Capture {
                    source: Kind::Camera,
                    ..
                } => "摄像头",
                Source::Capture {
                    source: Kind::Display,
                    ..
                } => "显示器",
                Source::Pattern {} => "测试",
                Source::Solid { .. } => "色块",
                Source::Text { .. } if l.ticker.is_some() => "滚动文字",
                Source::Text { .. } => "文字",
                Source::Timer { .. } => "计时器",
            };
            let layout = match canvas {
                Canvas::Landscape => l.landscape,
                Canvas::Portrait => l.portrait,
            };
            Some((i + 1, layout, label, l.source.slots().first().map(|s| s.0)))
        })
    }
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }
    pub fn capture_count(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| matches!(l.source, Source::Capture { .. }))
            .count()
    }
    pub fn masks(&self) -> usize {
        self.layers.iter().map(|l| l.masks.len()).sum()
    }
    pub fn uses<'a>(
        &'a self,
        values: &'a [Option<Binding>],
    ) -> impl Iterator<Item = (usize, u16)> + 'a {
        self.layers.iter().enumerate().flat_map(move |(i, l)| {
            let mut slots = l.source.slots();
            if let Some(&(slot, Role::Video)) = slots.first()
                && matches!(
                    values.get(usize::from(slot).wrapping_sub(1)),
                    Some(Some(Binding::Omit))
                )
            {
                slots.truncate(1);
            }
            slots.into_iter().map(move |(slot, _)| (i + 1, slot))
        })
    }

    pub fn instantiate(&self, name: String, values: &[Option<Binding>]) -> Result<Scene> {
        let mut scene = Scene::new(1, name);
        for layer in &self.layers {
            if let Some(input) = layer.source.clone().bind(values)? {
                scene.add(input)?;
                let dest = scene.layers.last_mut().unwrap();
                dest.landscape = layer.landscape;
                dest.portrait = layer.portrait;
                dest.motion.clone_from(&layer.motion);
                dest.overlay = layer.overlay;
                dest.ticker = layer.ticker;
                dest.masks.clone_from(&layer.masks);
                dest.capture_size = layer.capture_size;
                dest.video_delay_ms = layer.video_delay_ms;
                dest.locked = layer.locked;
            }
        }
        if !self.layers.is_empty() && scene.layers.is_empty() {
            return Err("请至少保留一个图层，或取消选择这个布局");
        }
        scene.background = self.background;
        scene.validate()?;
        Ok(scene)
    }
}

impl Blueprint {
    pub fn pages(&self) -> &[Page] {
        &self.0.scenes
    }
    pub fn roles(&self) -> &[Role] {
        &self.0.slots
    }

    pub fn from_scenes(scenes: &[Scene]) -> Result<Self> {
        if !(1..=MAX_SCENES).contains(&scenes.len()) {
            return Err(INVALID);
        }
        let mut slots = Slots::default();
        let mut pages = Vec::new();
        for s in scenes {
            s.validate()?;
            let layers = s
                .layers
                .iter()
                .map(|l| Item {
                    source: slots.describe(&l.input),
                    landscape: l.landscape,
                    portrait: l.portrait,
                    masks: l.masks.clone(),
                    capture_size: l.capture_size,
                    motion: l.motion.clone(),
                    overlay: l.overlay,
                    ticker: l.ticker,
                    video_delay_ms: l.video_delay_ms,
                    locked: l.locked,
                })
                .collect();
            pages.push(Page {
                background: s.background,
                layers,
            });
        }
        let doc = Document {
            version: VERSION,
            slots: slots.0.into_iter().map(|(role, _)| role).collect(),
            scenes: pages,
        };
        Self::checked(doc)
    }

    fn checked(doc: Document) -> Result<Self> {
        if doc.version != VERSION
            || !(1..=MAX_SCENES).contains(&doc.scenes.len())
            || doc.slots.len() > MAX_SCENES * (2 * MAX_LAYERS + MAX_SLIDES)
        {
            return Err(INVALID);
        }
        // Reuse ordinary layer validation with synthetic, never resolved references.
        let dummy = doc
            .slots
            .iter()
            .enumerate()
            .map(|(i, role)| {
                let digest = format!("{i:064x}");
                Some(match role {
                    Role::Text | Role::EndMessage => Binding::Text("T".into()),
                    Role::Presenter => Binding::Presenter(digest),
                    Role::Image => Binding::Image(digest),
                    _ => Binding::Media(MediaFile {
                        digest,
                        format: match role {
                            Role::Video => Format::Mp4,
                            Role::Subtitles => Format::Srt,
                            _ => Format::Wav,
                        },
                    }),
                })
            })
            .collect::<Vec<_>>();
        let mut used = vec![false; dummy.len()];
        for page in &doc.scenes {
            if page.layers.len() > MAX_LAYERS {
                return Err(INVALID);
            }
            for layer in &page.layers {
                for (slot, role) in layer.source.slots() {
                    let i = slot.checked_sub(1).ok_or(INVALID)? as usize;
                    if doc.slots.get(i) != Some(&role) {
                        return Err(INVALID);
                    }
                    used[i] = true;
                }
            }
            page.instantiate("Template".into(), &dummy)?;
        }
        if used.contains(&false) {
            return Err(INVALID);
        }
        Ok(Self(doc))
    }

    /// A selection is applied in template order as one undoable deck change.
    /// Failed validation or ID exhaustion cannot publish a partial set.
    pub fn append(
        &self,
        deck: &mut super::Deck,
        names: &[Option<String>],
        values: &[Option<Binding>],
    ) -> Result<usize> {
        if names.len() != self.pages().len() || values.len() != self.roles().len() {
            return Err(INVALID);
        }
        let mut next = deck.clone();
        let mut first = None;
        let mut count = 0;
        for (page, name) in self.pages().iter().zip(names) {
            let Some(name) = name else { continue };
            next.append(page.instantiate(name.clone(), values)?)?;
            first.get_or_insert(next.selected);
            count += 1;
        }
        next.selected = first.ok_or("请至少选择一个布局")?;
        next.validate()?;
        *deck = next;
        Ok(count)
    }

    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path).map_err(|_| "无法打开纯布局文件")?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(INVALID);
        }
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(INVALID);
        }
        Self::checked(serde_json::from_slice(bytes).map_err(|_| INVALID)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(&self.0).map_err(|_| INVALID)?;
        if bytes.len() > MAX_BYTES {
            return Err("布局过大，请分开导出");
        }
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or(INVALID)?)
            .map_err(|_| "无法创建布局文件")?;
        tmp.write_all(&bytes)
            .and_then(|_| tmp.as_file_mut().sync_all())
            .map_err(|_| "写入布局失败")?;
        tmp.persist_noclobber(path)
            .map_err(|_| "无法保存布局，请使用新的文件名")?;
        Ok(())
    }
}
