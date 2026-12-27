//! Prepare both bitmaps off the frame thread and install them as one edit.
//! Layout, clipping, keyframes and stream time remain on the original draw.
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;
use super::{Canvas, Compositor, Draw, Input, SCALE, Surface, TimedText};
use crate::{
    scene::{Layer, live_text::valid_text, ticker, typography},
    video::Resolution,
};
use image::RgbaImage;
use std::sync::Arc;

pub(super) struct State {
    layer: u32,
    pub(super) origin: u64,
    pub(super) hidden: bool,
    pub(super) dirty: bool,
}

impl State {
    pub(super) fn new(layer: u32) -> Self {
        Self {
            layer,
            origin: 0,
            hidden: false,
            dirty: false,
        }
    }
}

pub(super) struct Label {
    pub(super) bitmap: Arc<RgbaImage>,
    pub(super) timed: Option<TimedText>,
}

impl Label {
    pub(super) fn prepare(
        layer: &Layer,
        text: &str,
        canvas: Canvas,
        resolution: Resolution,
    ) -> Result<Self, &'static str> {
        let Input::Text { size, rgb, .. } = layer.input else {
            return Err("文字图层不可用");
        };
        let bounds = layer.layout(canvas).bounds;
        let (w, h) = resolution.size(canvas);
        let w = w * u32::from(bounds.w) / u32::from(SCALE);
        let h = h * u32::from(bounds.h) / u32::from(SCALE);
        if let Some(style) = layer.ticker {
            let (face, bitmap) =
                ticker::Face::prepare(style, text, size, rgb, w, h, resolution.short_edge())?;
            Ok(Self {
                bitmap,
                timed: Some(TimedText::Ticker(face)),
            })
        } else {
            let size = ((u32::from(size) * resolution.short_edge() + 360) / 720) as u16;
            let bitmap = Arc::new(typography::label(text, rgb, size, w, h)?);
            Ok(Self {
                bitmap,
                timed: None,
            })
        }
    }
}

enum Change {
    Absent,
    Hide,
    Show(Label),
}
impl Change {
    fn locate<'a>(
        &self,
        mixer: &'a mut Compositor,
        layer: u32,
    ) -> Result<Option<&'a mut Draw>, &'static str> {
        let draw = mixer
            .layers
            .iter_mut()
            .find(|d| d.text.as_ref().is_some_and(|t| t.layer == layer));
        match (self, draw) {
            (Self::Absent, None) => Ok(None),
            (Self::Hide, Some(d)) => Ok(Some(d)),
            (Self::Show(label), Some(d)) if matches!(&d.surface,Surface::Bitmap(b) if b.dimensions()==label.bitmap.dimensions()) => {
                Ok(Some(d))
            }
            _ => Err("文字图层已变化"),
        }
    }
    fn install(self, draw: Option<&mut Draw>, elapsed: u64) {
        let Some(draw) = draw else { return };
        let state = draw.text.as_mut().expect("checked text layer");
        state.dirty = true;
        state.origin = elapsed;
        state.hidden = matches!(self, Self::Hide);
        if let Self::Show(label) = self {
            draw.timed = label.timed;
            draw.surface = Surface::Bitmap(label.bitmap);
        }
    }
}

impl Compositor {
    /// Evaluate at programme time even on a canvas that is not encoded.
    pub fn finished_tickers(&self, elapsed: u64) -> impl Iterator<Item = u32> + '_ {
        self.layers.iter().filter_map(move |d| {
            let text = d.text.as_ref()?;
            let TimedText::Ticker(crawl) = d.timed.as_ref()? else {
                return None;
            };
            (!text.hidden && crawl.finished_at(elapsed.saturating_sub(text.origin)))
                .then_some(text.layer)
        })
    }
}

pub struct PreparedText {
    layer: u32,
    wide: Change,
    tall: Change,
}
impl PreparedText {
    /// None temporarily hides the layer, including its plate and border.
    pub fn new(
        layer: &Layer,
        text: Option<&str>,
        resolution: Resolution,
    ) -> Result<Self, &'static str> {
        if layer.locked
            || !matches!(layer.input, Input::Text { size: 12..=160, .. })
            || text.is_some_and(|t| !valid_text(t))
        {
            return Err("文字图层或内容无效");
        }
        let build = |canvas| {
            let layout = layer.layout(canvas);
            if !layout.visible || layout.opacity == 0 {
                return Ok(Change::Absent);
            }
            if !layout.bounds.valid() {
                return Err("文字图层尺寸无效");
            }
            match text {
                Some(text) => Label::prepare(layer, text, canvas, resolution).map(Change::Show),
                None => Ok(Change::Hide),
            }
        };
        let wide = build(Canvas::Landscape)?;
        let tall = build(Canvas::Portrait)?;
        if matches!((&wide, &tall), (Change::Absent, Change::Absent)) {
            return Err("文字图层未显示");
        }
        Ok(Self {
            layer: layer.id,
            wide,
            tall,
        })
    }
    pub fn apply(
        self,
        wide: &mut Compositor,
        tall: &mut Compositor,
        elapsed: u64,
    ) -> Result<(), &'static str> {
        let a = self.wide.locate(wide, self.layer)?;
        let b = self.tall.locate(tall, self.layer)?;
        self.wide.install(a, elapsed);
        self.tall.install(b, elapsed);
        Ok(())
    }
}
