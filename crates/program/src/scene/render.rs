mod balance;
mod blackout;
mod shadow;
mod slides;
mod subtitles;
mod text;
mod timer;
use super::capture::Frames;
use super::effects::{Edge, Effects, Filter, Rotation};
use super::live_layers::placement::Move;
use super::motion::{Clock, Track};
use super::{Canvas, Input, Layout, Pictures, SCALE, Scene, TestPattern};
use image::RgbaImage;
use std::sync::Arc;
pub use text::PreparedText;

enum Surface {
    Bars,
    Colour([u8; 4]),
    Bitmap(Arc<RgbaImage>),
}

enum TimedText {
    Timer(u32, Box<timer::Face>),
    Ticker(Box<super::ticker::Face>),
}

struct Draw {
    id: u32,
    fade: super::live_layers::Fade,
    overlay: bool,
    slides: Option<Box<slides::Player>>,
    maskable: Option<u32>,
    coverage: Option<Box<blackout::Coverage>>,
    timed: Option<TimedText>,
    text: Option<text::State>,
    dirty: bool,
    subtitle: Option<Box<subtitles::Overlay>>,
    effects: Effects,
    filter: Option<Box<Filter>>,
    mask: Vec<Edge>,
    shadow: Option<Box<shadow::Mask>>,
    hide_missing: bool,
    live: Option<u32>,
    layout: Layout,
    placed: super::Rect,
    placement: Option<Move>,
    motion: Option<Box<Track>>,
    fit: bool,
    left: usize,
    top: usize,
    columns: Vec<usize>,
    rows: Vec<usize>,
    opacity: u32,
    surface: Surface,
}

impl Surface {
    fn solid([r, g, b]: [u8; 3]) -> Self {
        Self::Colour([r, g, b, 255])
    }
}

impl Draw {
    fn source_line<'a>(&'a self, pixels: &'a [[u8; 4]], width: usize, dy: usize) -> &'a [[u8; 4]] {
        let sy = self.rows[dy];
        let offset = |stride| {
            if self.effects.rotation.swaps() {
                sy
            } else {
                sy * stride
            }
        };
        match &self.surface {
            Surface::Bars => &pixels[offset(width)..],
            Surface::Colour(pixel) => std::slice::from_ref(pixel),
            Surface::Bitmap(img) => {
                &img.as_raw().as_chunks::<4>().0[offset(img.width() as usize)..]
            }
        }
    }

    /// Resolve exclusions before reading any channel. Shadows and foreground
    /// pixels must agree about the silhouette at keyed and rounded edges.
    #[inline]
    fn styled(
        &self,
        src: &[[u8; 4]],
        blocked: Option<(u128, &[u128])>,
        dx: usize,
        dy: usize,
    ) -> [u8; 4] {
        let mut pixel = if blocked.is_some_and(|(bits, cols)| cols[dx] & bits != 0) {
            [0, 0, 0, 255]
        } else {
            let raw = src[self.columns[dx]];
            self.filter.as_ref().map_or(raw, |filter| filter.apply(raw))
        };
        if let Some(edge) = self.mask.get(dy) {
            let depth = dx.min(self.columns.len() - 1 - dx);
            pixel = edge.apply(pixel, depth, self.effects.border_rgb);
        }
        pixel
    }
}

const MISSING: [u8; 3] = [45, 52, 63];

/// Recompute sampling coordinates only when source or canvas geometry changes.
fn mapping(
    layout: Layout,
    size: [usize; 2],
    source: [usize; 2],
    fit: bool,
) -> (usize, usize, Vec<usize>, Vec<usize>) {
    let [width, height] = size;
    let [mut sw, mut sh] = source;
    let b = layout.bounds;
    let mut c = layout.crop;
    let fx = layout.effects;
    if fx.rotation.swaps() {
        std::mem::swap(&mut sw, &mut sh);
        std::mem::swap(&mut c.x, &mut c.y);
        std::mem::swap(&mut c.w, &mut c.h);
    }
    let (mut left, mut columns) = axis(b.x, b.w, width, c.x, c.w, sw);
    let (mut top, mut rows) = axis(b.y, b.h, height, c.y, c.h, sh);
    if fit {
        let aspect = (sw as f64 * f64::from(c.w)) / (sh as f64 * f64::from(c.h));
        let fitted_w = ((rows.len() as f64 * aspect).round() as usize).clamp(1, columns.len());
        let fitted_h = ((columns.len() as f64 / aspect).round() as usize).clamp(1, rows.len());
        left += (columns.len() - fitted_w) / 2;
        top += (rows.len() - fitted_h) / 2;
        columns = axis(0, SCALE, fitted_w, c.x, c.w, sw).1;
        rows = axis(0, SCALE, fitted_h, c.y, c.h, sh).1;
    }
    if fx.mirror ^ matches!(fx.rotation, Rotation::Right | Rotation::Half) {
        columns.reverse();
    }
    if fx.flip ^ matches!(fx.rotation, Rotation::Left | Rotation::Half) {
        rows.reverse();
    }
    if fx.rotation.swaps() {
        for y in &mut columns {
            *y *= source[0];
        }
    }
    (left, top, columns, rows)
}

// Only the pattern uses repeated scanlines. Images and glyphs retain their
// original rows. Precompute nearest-neighbour maps before switching scenes.
const BAR_ROWS: usize = 8;
fn axis(
    offset: u16,
    length: u16,
    size: usize,
    crop: u16,
    span: u16,
    src: usize,
) -> (usize, Vec<usize>) {
    let scale = usize::from(SCALE);
    let first = offset as usize * size / scale;
    let count = (offset + length) as usize * size / scale - first;
    let map = (0..count)
        .map(|i| {
            ((crop as u64 * count as u64 + i as u64 * span as u64) * src as u64
                / (scale as u64 * count as u64)) as usize
        })
        .collect();
    (first, map)
}

pub struct Compositor {
    width: usize,
    height: usize,
    background: [u8; 4],
    layers: Vec<Draw>,
    bands: Vec<usize>,
    pattern: Vec<u8>,
    previous: Vec<u8>,
    cache: Vec<u8>,
    shadow_work: shadow::Scratch,
}

impl Compositor {
    pub fn prepare(scene: &Scene, canvas: Canvas, preview: bool) -> Result<Self, &'static str> {
        Self::with_pictures(scene, canvas, preview, &Pictures::default())
    }

    pub fn with_pictures(
        scene: &Scene,
        canvas: Canvas,
        preview: bool,
        pictures: &Pictures,
    ) -> Result<Self, &'static str> {
        Self::at_resolution(scene, canvas, preview, pictures, Default::default())
    }
    pub fn at_resolution(
        scene: &Scene,
        canvas: Canvas,
        preview: bool,
        pictures: &Pictures,
        resolution: crate::video::Resolution,
    ) -> Result<Self, &'static str> {
        scene.validate()?;
        let (w, h) = resolution.size(canvas);
        let divisor = if preview { 4 } else { 1 };
        let (width, height) = ((w / divisor) as usize, (h / divisor) as usize);
        let mut layers = Vec::new();
        let mut bands = vec![0, height];
        for layer in &scene.layers {
            let Layout {
                bounds: b,
                opacity,
                visible,
                ..
            } = layer.layout(canvas);
            if !visible || opacity == 0 {
                continue;
            }
            let mut timed = None;
            let mut slides = None;
            let surface = match &layer.input {
                Input::Media { clip } if !clip.file.format.video() => continue,
                Input::Media { .. } => Surface::solid(MISSING),
                Input::Capture { .. } | Input::Avatar { .. } => Surface::solid(MISSING),
                Input::Solid { rgb } => Surface::solid(*rgb),
                Input::Pattern => Surface::Bars,
                Input::Timer { timer } => {
                    let (clock, bitmap) = timer::Face::prepare(
                        timer,
                        w * u32::from(b.w) / u32::from(SCALE),
                        h * u32::from(b.h) / u32::from(SCALE),
                        ((u32::from(timer.size) * resolution.short_edge() + 360) / 720) as u16,
                    )?;
                    timed = Some(TimedText::Timer(layer.id, Box::new(clock)));
                    Surface::Bitmap(bitmap)
                }
                Input::Image { digest, .. } => Surface::Bitmap(pictures.get(digest)?),
                Input::Slideshow { show } => {
                    let player = slides::Player::prepare(scene, layer, show, pictures, preview)?;
                    let first = player.first();
                    slides = Some(player);
                    Surface::Bitmap(first)
                }
                Input::Text { text, .. } => {
                    let label = text::Label::prepare(layer, text, canvas, resolution)?;
                    timed = label.timed;
                    Surface::Bitmap(label.bitmap)
                }
            };
            let (sw, sh) = match &surface {
                Surface::Bitmap(img) => (img.width() as usize, img.height() as usize),
                Surface::Bars => (width, BAR_ROWS),
                Surface::Colour(_) => (1, 1),
            };
            let layout = layer.layout(canvas);
            let fit = matches!(layer.input, Input::Image { stretch: false, .. })
                || layer.slideshow().is_some_and(|s| !s.stretch);
            let (left, top, columns, rows) = mapping(layout, [width, height], [sw, sh], fit);
            let dynamic = match &layer.input {
                Input::Avatar { .. } => Some(false),
                Input::Capture { stretch, .. } => Some(*stretch),
                Input::Media { clip } => Some(clip.stretch),
                _ => None,
            };
            let motion = layer.motion.get(canvas).cloned().map(Box::new);
            if motion.is_some() || slides.is_some() || layout.effects.shadow.is_some() {
                // Animated bounds may reach scanlines outside the initial
                // rectangle. Never copy a stale band across a moving edge.
                bands.extend(0..height);
            } else if dynamic.is_some() || layer.ticker.is_some() {
                bands.extend(top..top + rows.len());
            }
            let effects = layout.effects;
            let mask = effects.mask(columns.len(), rows.len());
            if !mask.is_empty() {
                bands.extend(top..top + rows.len());
            }
            bands.extend([top, top + rows.len()]);
            if !matches!(surface, Surface::Colour(_)) {
                for (y, pair) in rows.windows(2).enumerate() {
                    if pair[0] != pair[1] {
                        bands.push(top + y + 1);
                    }
                }
            }
            let mut subtitle = None;
            if let Input::Media { clip } = &layer.input
                && let Some(track) = &clip.subtitles
                && track.placement(canvas).visible
            {
                subtitle = Some(Box::new(subtitles::Overlay::prepare(
                    pictures.subtitles(&track.file.digest)?,
                    track.placement(canvas),
                    track.shift_ms,
                    width.min(height),
                )?));
            }
            let mut draw = Draw {
                id: layer.id,
                fade: Default::default(),
                overlay: layer.overlay,
                maskable: layer.supports_masks().then_some(layer.id),
                coverage: if let Some(player) = &mut slides {
                    player.take_coverage()
                } else {
                    blackout::Coverage::new(scene.masks_for(layer))
                },
                slides,
                timed,
                text: matches!(layer.input, Input::Text { .. }).then(|| text::State::new(layer.id)),
                dirty: false,
                subtitle,
                effects,
                filter: Filter::prepare(effects),
                mask,
                shadow: effects.shadow.map(shadow::Mask::new),
                hide_missing: matches!(layer.input, Input::Media { .. } | Input::Avatar { .. }),
                live: dynamic.map(|_| layer.id),
                layout,
                placed: layout.bounds,
                placement: None,
                motion,
                fit: dynamic.map_or(fit, |stretch| !stretch),
                left,
                top,
                columns,
                rows,
                surface,
                opacity: u32::from(opacity) * 100,
            };
            draw.remap_masks([sw, sh]);
            layers.push(draw);
        }
        bands.sort_unstable();
        bands.dedup();
        let [r, g, b] = scene.background;
        let mut prepared = Self {
            width,
            height,
            background: [r, g, b, 255],
            layers,
            bands,
            pattern: vec![0; width * BAR_ROWS * 4],
            previous: vec![0; width * BAR_ROWS * 4],
            cache: vec![0; width * height * 4],
            shadow_work: Default::default(),
        };
        prepared.update(0, true);
        Ok(prepared)
    }

    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    pub fn render(&mut self, sample: u64, rgba: &mut [u8]) {
        self.render_frames(sample, rgba, &Frames::new());
    }

    /// Static posters show the clip at its first sample.
    pub fn render_frames(&mut self, sample: u64, rgba: &mut [u8], frames: &Frames) {
        self.render_timed(sample, rgba, frames, |_| Some(0))
    }

    pub fn render_timed(
        &mut self,
        sample: u64,
        rgba: &mut [u8],
        frames: &Frames,
        playhead: impl Fn(u32) -> Option<u64>,
    ) {
        self.render_media(sample, rgba, frames, |id| (playhead(id), 10_000));
    }

    /// The clock and opacity must be evaluated even for a cached bitmap.
    /// The latter scales both the picture and its attached subtitles.
    pub fn render_media(
        &mut self,
        sample: u64,
        rgba: &mut [u8],
        frames: &Frames,
        presentation: impl Fn(u32) -> (Option<u64>, u32),
    ) {
        self.render_scene(sample, Clock::Running(sample), rgba, frames, presentation);
    }

    /// Per-take runtime state, never written back to a scene template.
    pub fn retime(&mut self, layer: u32, anchor: super::timer::live::Anchor) {
        if let Some((_, timer)) = self
            .layers
            .iter_mut()
            .filter_map(|d| match d.timed.as_mut()? {
                TimedText::Timer(id, timer) => Some((*id, timer)),
                TimedText::Ticker(_) => None,
            })
            .find(|(id, _)| *id == layer)
        {
            timer.anchor = anchor;
        }
    }

    /// Reuse the existing surface and mask. The original scanline groups
    /// are no longer safe after a layer crosses their boundaries.
    pub fn place_layer(&mut self, id: u32, movement: Move) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.id == id) {
            layer.placement = Some(movement);
            if self.bands.len() != self.height + 1 {
                self.bands = (0..=self.height).collect();
            }
        }
    }

    /// Adjust only an existing draw. Authored hidden layouts have no draw.
    pub fn set_layer_fade(&mut self, id: u32, fade: super::live_layers::Fade) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.id == id) {
            layer.fade = fade;
        }
    }

    pub fn render_scene(
        &mut self,
        sample: u64,
        clock: Clock,
        rgba: &mut [u8],
        frames: &Frames,
        presentation: impl Fn(u32) -> (Option<u64>, u32),
    ) {
        let mut changed = false;
        let (Clock::Running(elapsed) | Clock::Inspect(elapsed)) = clock;
        for layer in &mut self.layers {
            layer.dirty = false;
            let mut text_time = elapsed;
            if let Some(text) = &mut layer.text {
                layer.dirty = std::mem::take(&mut text.dirty);
                if text.hidden {
                    layer.dirty |= layer.opacity != 0;
                    layer.opacity = 0;
                    continue;
                }
                text_time = elapsed.saturating_sub(text.origin);
            }
            if let (Some(timed), Surface::Bitmap(bitmap)) = (&mut layer.timed, &mut layer.surface) {
                let hidden = match timed {
                    TimedText::Ticker(ticker) => {
                        layer.dirty |= ticker.update(text_time, bitmap);
                        ticker.hidden()
                    }
                    TimedText::Timer(_, timer) => {
                        layer.dirty |= timer.update(elapsed, bitmap);
                        timer.hidden()
                    }
                };
                if hidden {
                    layer.dirty |= layer.opacity != 0;
                    layer.opacity = 0;
                    continue;
                }
            }
            if layer.dirty {
                layer.invalidate_shadow();
            }
            let level = layer.fade.at(elapsed);
            if layer.motion.is_none()
                && layer.live.is_none()
                && layer.slides.is_none()
                && layer.placement.is_none()
            {
                let opacity = (u32::from(layer.layout.opacity) * level + 50) / 100;
                layer.dirty |= layer.opacity != opacity;
                layer.opacity = opacity;
                continue;
            }
            let mut layout = layer.layout;
            let (bounds, strength) = layer
                .motion
                .as_ref()
                .map_or((layout.bounds, 10_000), |track| {
                    track.at(layout.bounds, clock)
                });
            let bounds = layer.placement.map_or(bounds, |p| p.at(elapsed, bounds));
            layout.bounds = bounds;
            let mut resize = bounds != layer.placed;
            let mut playhead = None;
            let mut factor = 10_000;
            if let Some(player) = &mut layer.slides {
                let (page, hidden) = player.select(clock, &mut layer.coverage);
                if let Some(frame) = page {
                    layer.surface = Surface::Bitmap(frame);
                    layer.invalidate_shadow();
                    // Each page may have a different aspect ratio, rotation
                    // mapping and exclusions inherited from its original.
                    resize = true;
                }
                if hidden {
                    factor = 0;
                }
            }
            if let Some(id) = layer.live {
                let next = frames
                    .get(&id)
                    .filter(|img| img.width() > 0 && img.height() > 0);
                let same = match (&layer.surface, next) {
                    (Surface::Bitmap(a), Some(b)) => {
                        resize |= a.dimensions() != b.dimensions();
                        Arc::ptr_eq(a, b)
                    }
                    (Surface::Colour(_), None) => true,
                    _ => {
                        resize = true;
                        false
                    }
                };
                if !same {
                    layer.surface =
                        next.map_or(Surface::solid(MISSING), |img| Surface::Bitmap(img.clone()));
                    layer.invalidate_shadow();
                    changed = true;
                }
                if next.is_some() {
                    (playhead, factor) = presentation(id);
                }
            }
            if resize {
                let dims = match &layer.surface {
                    Surface::Bitmap(img) => [img.width() as usize, img.height() as usize],
                    Surface::Bars => [self.width, BAR_ROWS],
                    Surface::Colour(_) => [1, 1],
                };
                (layer.left, layer.top, layer.columns, layer.rows) = mapping(
                    layout,
                    [self.width, self.height],
                    dims,
                    layer.fit && matches!(layer.surface, Surface::Bitmap(_)),
                );
                layer.mask = layer.effects.mask(layer.columns.len(), layer.rows.len());
                layer.remap_masks(dims);
                layer.placed = bounds;
                changed = true;
            }
            let combined =
                u64::from(layout.opacity) * u64::from(strength) * u64::from(factor.min(10_000));
            let opacity = ((combined * u64::from(level) + 5_000_000_000) / 10_000_000_000) as u32;
            layer.dirty |= layer.opacity != opacity;
            layer.opacity = opacity;
            if let Some(text) = &mut layer.subtitle {
                changed |= text.update(playhead, [layer.columns.len(), layer.rows.len()]);
            }
        }
        self.update(sample, changed);
        rgba.copy_from_slice(&self.cache);
    }

    fn update(&mut self, sample: u64, initial: bool) {
        if !initial
            && !self
                .layers
                .iter()
                .any(|l| l.dirty || matches!(l.surface, Surface::Bars))
        {
            return;
        }
        // The partial sweep update assumes ascending, unrotated sample axes.
        let initial = initial
            || self
                .layers
                .iter()
                .any(|l| matches!(l.surface, Surface::Bars) && l.effects.oriented());
        let stride = self.width * 4;
        std::mem::swap(&mut self.previous, &mut self.pattern);
        TestPattern::default().paint_size(
            (self.width as u32, BAR_ROWS as u32),
            sample,
            &mut self.pattern,
        );
        let pixels = self.pattern.as_chunks::<4>().0;
        let previous = self.previous.as_chunks::<4>().0;
        for layer in &mut self.layers {
            layer.refresh_shadow(pixels, self.width, &mut self.shadow_work);
        }
        // Static image and text layers are cached. During a sweep update only
        // the affected columns, including any transparent overlays above them.
        let mut changed = [None; BAR_ROWS];
        for (row, span) in changed.iter_mut().enumerate() {
            let start = row * self.width;
            let range = start..start + self.width;
            let mut pairs = pixels[range.clone()].iter().zip(&previous[range]);
            if let Some(x) = pairs.position(|(a, b)| a != b) {
                let end = pairs
                    .rposition(|(a, b)| a != b)
                    .map_or(x + 1, |n| x + 2 + n);
                *span = Some((x, end));
            }
        }
        for band in self.bands.windows(2) {
            let (y, end) = (band[0], band[1]);
            let (mut lo, mut hi) = if initial {
                (0, self.width)
            } else {
                (self.width, 0)
            };
            if !initial {
                for l in &self.layers {
                    if l.dirty {
                        l.extend_span(y, self.width, &mut lo, &mut hi);
                    } else if y >= l.top
                        && y < l.top + l.rows.len()
                        && matches!(l.surface, Surface::Bars)
                        && let Some((x0, x1)) = changed[l.rows[y - l.top]]
                    {
                        lo = lo.min(l.left + l.columns.partition_point(|&x| x < x0));
                        hi = hi.max(l.left + l.columns.partition_point(|&x| x < x1));
                    }
                }
                if lo >= hi {
                    continue;
                }
            }
            let (line, remaining) = self.cache[y * stride..end * stride].split_at_mut(stride);
            compose(
                line,
                &self.layers,
                pixels,
                self.background,
                y,
                lo..hi,
                false,
            );
            for rest in remaining.chunks_exact_mut(stride) {
                rest[lo * 4..hi * 4].copy_from_slice(&line[lo * 4..hi * 4]);
            }
        }
    }

    /// Derive a second view from the exact already-sampled frame. Do not
    /// advance any clock, change an input, or mutate the programme cache.
    pub fn clean_frame(&self, rgba: &mut [u8]) {
        rgba.copy_from_slice(&self.cache);
        if !self.layers.iter().any(|l| l.overlay && l.opacity != 0) {
            return;
        }
        let stride = self.width * 4;
        let pixels = self.pattern.as_chunks::<4>().0;
        for band in self.bands.windows(2) {
            let (y, end) = (band[0], band[1]);
            let mut area = self.width..0;
            for layer in &self.layers {
                if layer.overlay && layer.opacity > 0 {
                    layer.extend_span(y, self.width, &mut area.start, &mut area.end);
                }
            }
            if area.is_empty() {
                continue;
            }
            let (line, rest) = rgba[y * stride..end * stride].split_at_mut(stride);
            compose(
                line,
                &self.layers,
                pixels,
                self.background,
                y,
                area.clone(),
                true,
            );
            let bytes = area.start * 4..area.end * 4;
            for row in rest.chunks_exact_mut(stride) {
                row[bytes.clone()].copy_from_slice(&line[bytes.clone()]);
            }
        }
    }
}

fn compose(
    line: &mut [u8],
    layers: &[Draw],
    pixels: &[[u8; 4]],
    background: [u8; 4],
    y: usize,
    area: std::ops::Range<usize>,
    clean: bool,
) {
    let row = line.as_chunks_mut::<4>().0;
    let width = row.len();
    let (lo, hi) = (area.start, area.end);
    row[lo..hi].fill(background);
    for layer in layers {
        if (clean && layer.overlay)
            || layer.opacity == 0
            || (layer.hide_missing && matches!(layer.surface, Surface::Colour(_)))
        {
            continue;
        }
        if let Some(shadow) = &layer.shadow {
            shadow.paint(row, y, area.clone(), layer.opacity);
        }
        if y < layer.top || y >= layer.top + layer.rows.len() {
            continue;
        }
        let x0 = lo.max(layer.left);
        let x1 = hi.min(layer.left + layer.columns.len());
        if x0 >= x1 {
            continue;
        }
        let src = layer.source_line(pixels, width, y - layer.top);
        let first = x0 - layer.left;
        let columns = &layer.columns[first..];
        let dest = &mut row[x0..x1];
        let missing = layer.live.is_some() && matches!(layer.surface, Surface::Colour(_));
        let blocked = layer.coverage.as_ref().and_then(|m| m.line(y - layer.top));
        if missing || (blocked.is_none() && layer.filter.is_none() && layer.mask.is_empty()) {
            for (dest, &x) in dest.iter_mut().zip(columns) {
                blend(dest, src[x], layer.opacity);
            }
        } else {
            for (i, dest) in dest.iter_mut().enumerate() {
                let pixel = layer.styled(src, blocked, first + i, y - layer.top);
                blend(dest, pixel, layer.opacity);
            }
        }
        if let Some(text) = &layer.subtitle {
            text.paint(layer, dest, first, y - layer.top);
        }
    }
}

#[inline]
fn blend(dest: &mut [u8; 4], pixel: [u8; 4], opacity: u32) {
    let alpha = u32::from(pixel[3]) * opacity;
    if alpha == 2_550_000 {
        *dest = pixel;
    } else if alpha != 0 {
        for (d, src) in dest[..3].iter_mut().zip(pixel) {
            *d = ((u32::from(src) * alpha + u32::from(*d) * (2_550_000 - alpha) + 1_275_000)
                / 2_550_000) as u8;
        }
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod ticker_tests;

#[cfg(test)]
mod clean_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Deck, Rect};

    #[test]
    fn changing_only_media_opacity_repaints_a_cached_frame_on_each_canvas() {
        use crate::scene::media::{Clip, Format, MediaFile};
        let mut s = Scene::new(1, "test".into());
        s.background = [20, 20, 20];
        let mut clip = Clip::new(MediaFile {
            format: Format::Mp4,
            digest: "c".repeat(64),
        });
        clip.stretch = true;
        s.add(Input::Media { clip }).unwrap();
        s.layers[0].portrait.opacity = 50;
        let frames = Frames::from([(
            1,
            Arc::new(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([220, 220, 220, 255]),
            )),
        )]);
        for (canvas, half, full) in [(Canvas::Landscape, 120, 220), (Canvas::Portrait, 70, 120)] {
            let mut mix = Compositor::prepare(&s, canvas, true).unwrap();
            let mut out = vec![0; 320 * 180 * 4];
            for (factor, expected) in [(0, 20), (5000, half), (10000, full), (0, 20)] {
                mix.render_media(0, &mut out, &frames, |_| (Some(0), factor));
                assert!(
                    out.as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| *p == [expected, expected, expected, 255])
                );
            }
        }
    }

    #[test]
    fn presenter_alpha_and_layout_opacity_preserve_background_and_foreground() {
        let mut s = Scene::new(1, "透明形象".into());
        s.background = [20, 40, 60];
        let digest = "a".repeat(64);
        s.add(Input::Avatar {
            digest: digest.clone(),
        })
        .unwrap();
        s.layers[0].landscape.opacity = 50;
        s.layers[0].portrait.visible = false;
        s.add(Input::Solid { rgb: [80, 72, 64] }).unwrap();
        s.layers[1].landscape.bounds.h = 100;
        assert!(s.shows_host(Canvas::Landscape) && !s.shows_host(Canvas::Portrait));
        let mut wide = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
        let mut frame = vec![0; 320 * 180 * 4];
        let mut frames = Frames::default();
        s.place_host(
            &mut frames,
            Arc::new(RgbaImage::from_fn(3, 3, |x, _| {
                image::Rgba([220, 120, 20, [0, 128, 255][x as usize]])
            })),
        );
        wide.render_frames(0, &mut frame, &frames);
        let at = |frame: &[u8], x: usize, y: usize| frame.as_chunks::<4>().0[y * 320 + x];
        assert_eq!(at(&frame, 100, 90), [20, 40, 60, 255]);
        assert_eq!(at(&frame, 160, 90), [70, 60, 50, 255]);
        assert_eq!(at(&frame, 220, 90), [120, 80, 40, 255]);
        assert_eq!(at(&frame, 220, 8), [80, 72, 64, 255]);
        wide.render_frames(1920, &mut frame, &Frames::default());
        assert_eq!(at(&frame, 220, 90), [20, 40, 60, 255]);
        s.layers[0].landscape.opacity = 0;
        assert!(s.host().is_none());
        s.add(Input::Avatar {
            digest: "b".repeat(64),
        })
        .unwrap();
        assert!(s.validate().is_err());
    }

    #[test]
    fn live_frame_resizes_crops_and_disappears_without_disturbing_other_layers() {
        use crate::scene::capture::Kind;
        use image::Rgba;
        let mut s = Scene::new(1, "窗口".into());
        let id = s
            .add(Input::Capture {
                standby_on_loss: false,
                source: Kind::Window,
                stretch: false,
                target: None,
            })
            .unwrap();
        s.layers[0].landscape.bounds = Rect {
            x: 250,
            y: 0,
            w: 500,
            h: 1000,
        };
        s.layers[0].portrait.crop = Rect {
            x: 500,
            y: 0,
            w: 500,
            h: 1000,
        };
        s.add(Input::Solid { rgb: [73, 35, 86] }).unwrap();
        s.layers[1].landscape.bounds.h = 100;
        s.layers[1].portrait.visible = false;
        let mut wide = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
        let mut tall = Compositor::prepare(&s, Canvas::Portrait, true).unwrap();
        let mut buf = vec![0; 320 * 180 * 4];
        let px = |buf: &[u8], width: usize, x: usize, y: usize| {
            let offset = (width * y + x) * 4;
            <[u8; 3]>::try_from(&buf[offset..offset + 3]).unwrap()
        };
        let red = [200, 0, 0];
        let green = [0, 200, 0];
        let mut frames = Frames::from([(
            id,
            Arc::new(RgbaImage::from_fn(4, 2, |x, _| {
                if x < 2 {
                    Rgba([200, 0, 0, 255])
                } else {
                    Rgba([0, 200, 0, 255])
                }
            })),
        )]);
        wide.render_frames(0, &mut buf, &frames);
        assert_eq!(px(&buf, 320, 95, 90), red);
        assert_eq!(px(&buf, 320, 230, 90), green);
        assert_eq!(px(&buf, 320, 95, 40), s.background);
        tall.render_frames(0, &mut buf, &frames);
        assert_eq!(px(&buf, 180, 2, 160), green);
        frames.insert(
            id,
            Arc::new(RgbaImage::from_pixel(2, 6, Rgba([200, 0, 0, 255]))),
        );
        wide.render_frames(1920, &mut buf, &frames);
        assert_eq!(px(&buf, 320, 95, 90), s.background);
        assert_eq!(px(&buf, 320, 160, 90), red);
        frames.clear();
        wide.render_frames(3840, &mut buf, &frames);
        assert_eq!(px(&buf, 320, 160, 90), MISSING);
        assert_eq!(px(&buf, 320, 160, 2), [73, 35, 86]);
        assert_eq!(px(&buf, 320, 5, 90), s.background);
    }

    #[test]
    fn draft_edits_do_not_change_a_prepared_programme() {
        let mut deck = Deck::default();
        let mut live = Compositor::prepare(deck.current(), Canvas::Landscape, false).unwrap();
        let mut frame = vec![0; 1280 * 720 * 4];
        let mut expected = frame.clone();
        deck.create(true).unwrap();
        let i = deck.selected_index();
        let scene = &mut deck.scenes[i];
        scene.layers[0].landscape.crop = Rect {
            x: 875,
            w: 125,
            ..Rect::FULL
        };
        scene
            .add(Input::Solid {
                rgb: [216, 116, 16],
            })
            .unwrap();
        scene.layers[1].landscape.bounds.w = 500;
        scene.layers[1].landscape.opacity = 50;
        scene.layers[1].portrait.visible = false;
        let mut wide = Compositor::prepare(scene, Canvas::Landscape, false).unwrap();
        wide.render(1920, &mut frame);
        assert_eq!(&frame[..4], &[116, 66, 16, 255]);
        assert_eq!(&frame[640 * 4..640 * 4 + 4], &[16, 16, 16, 255]);
        let mut tall = Compositor::prepare(scene, Canvas::Portrait, false).unwrap();
        tall.render(1920, &mut frame);
        TestPattern::default().paint(Canvas::Portrait, 1920, &mut expected);
        assert!(frame == expected);
        for sample in [0, 1920, 23040] {
            live.render(sample, &mut frame);
            TestPattern::default().paint(Canvas::Landscape, sample, &mut expected);
            assert!(frame == expected);
        }
    }

    #[test]
    fn bad_layouts_and_duplicate_ids_are_refused_before_rendering() {
        let mut deck = Deck::default();
        deck.scenes[1].layers[0].portrait.crop.x = u16::MAX;
        assert!(deck.validate().is_err());
        deck.remove_selected().unwrap();
        assert!(deck.remove_selected().is_err());
        deck.scenes[0].layers[0].portrait.crop = Rect::FULL;
        deck.validate().unwrap();
        deck.create(true).unwrap();
        deck.scenes[1].id = deck.scenes[0].id;
        assert!(deck.validate().is_err());
    }
}
