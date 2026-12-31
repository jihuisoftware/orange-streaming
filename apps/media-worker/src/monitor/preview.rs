//! Each thumbnail borrows one rendered canvas. Its JPEG and any failure
//! are shared only for that buffer's lifetime, never across programme ticks.
use super::{Canvas, Duration, Instant, Value};
use std::cell::OnceCell;

#[cfg(test)]
mod tests;

pub(crate) struct Thumbnail<'a> {
    rgba: &'a [u8],
    size: (u32, u32),
    encoded: OnceCell<Option<Vec<u8>>>,
    #[cfg(test)]
    calls: std::cell::Cell<usize>,
}
impl<'a> Thumbnail<'a> {
    pub(crate) fn new(rgba: &'a [u8], size: (u32, u32)) -> Self {
        Self {
            rgba,
            size,
            encoded: OnceCell::new(),
            #[cfg(test)]
            calls: Default::default(),
        }
    }
    pub(crate) fn jpeg(&self) -> Option<&[u8]> {
        self.encoded
            .get_or_init(|| {
                #[cfg(test)]
                self.calls.set(self.calls.get() + 1);
                thumbnail(self.rgba, self.size.0, self.size.1)
            })
            .as_deref()
    }
    #[cfg(test)]
    pub(crate) fn attempts(&self) -> usize {
        self.calls.get()
    }
}

#[derive(Default)]
pub(super) struct Demand([Option<Instant>; 2]);
impl Demand {
    pub(super) fn request(&mut self, canvas: Option<Canvas>, now: Instant) {
        let until = Some(now + Duration::from_secs(2));
        if let Some(c) = canvas {
            self.0[c as usize] = until;
        } else {
            self.0.fill(until);
        }
    }
    pub(super) fn wanted(&self, canvas: Canvas, now: Instant) -> bool {
        self.0[canvas as usize].is_some_and(|until| until > now)
    }
}

#[derive(Default)]
pub(super) struct Pictures([Option<Picture>; 2]);
struct Picture {
    frame: Value,
    clean_only: bool,
}
impl Pictures {
    pub(super) fn store(&mut self, canvas: Canvas, frame: Value, clean_only: bool) {
        self.0[canvas as usize] = Some(Picture { frame, clean_only });
    }
    pub(super) fn local(&self, canvas: Option<Canvas>) -> Option<&Value> {
        match canvas {
            Some(c) => self.0[c as usize].as_ref(),
            None => self.0.iter().flatten().next(),
        }
        .map(|p| &p.frame)
    }
    pub(super) fn public(&self, canvas: Canvas) -> Option<&Value> {
        self.0[canvas as usize]
            .as_ref()
            .filter(|p| !p.clean_only)
            .map(|p| &p.frame)
    }
    pub(super) fn overview(
        &self,
        clean_only: Option<Canvas>,
    ) -> Vec<orange_program::room_monitor::Frame> {
        [Canvas::Landscape, Canvas::Portrait]
            .into_iter()
            .filter(|c| Some(*c) != clean_only)
            .filter_map(|c| serde_json::from_value(self.public(c)?.clone()).ok())
            .collect()
    }
}

fn thumbnail(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (w, h) = if width > height {
        (320, 180)
    } else {
        (180, 320)
    };
    if width == 0
        || height == 0
        || width > 1920
        || height > 1920
        || rgba.len() != (width * height * 4) as usize
    {
        return None;
    }
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let i = (((y * height / h) * width + x * width / w) * 4) as usize;
            rgb.extend_from_slice(&rgba[i..i + 3]);
        }
    }
    let mut jpeg = Vec::new();
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 65)
        .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .is_ok()
        && jpeg.len() < 48 * 1024
    {
        Some(jpeg)
    } else {
        None
    }
}
