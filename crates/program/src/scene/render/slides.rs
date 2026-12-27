use super::{Clock, Compositor, Pictures, Scene, blackout::Coverage};
use crate::scene::{
    Layer,
    slideshow::{Anchor, Show},
};
use image::RgbaImage;
use std::sync::Arc;

struct Page {
    pixels: Arc<RgbaImage>,
    coverage: Option<Box<Coverage>>,
}

pub(super) struct Player {
    layer: u32,
    show: Show,
    pages: Vec<Page>,
    current: usize,
    anchor: Anchor,
}
impl Player {
    pub(super) fn prepare(
        scene: &Scene,
        layer: &Layer,
        show: &Show,
        pictures: &Pictures,
        preview: bool,
    ) -> Result<Box<Self>, &'static str> {
        let pages = show
            .slides
            .iter()
            .map(|s| {
                Ok(Page {
                    pixels: pictures.get(&s.digest)?,
                    coverage: Coverage::new(scene.page_masks(layer, &s.digest)),
                })
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        Ok(Box::new(Self {
            layer: layer.id,
            show: show.clone(),
            pages,
            current: 0,
            anchor: if preview {
                Anchor::default()
            } else {
                show.initial()
            },
        }))
    }
    pub(super) fn first(&self) -> Arc<RgbaImage> {
        self.pages[0].pixels.clone()
    }
    pub(super) fn take_coverage(&mut self) -> Option<Box<Coverage>> {
        self.pages[self.current].coverage.take()
    }
    pub(super) fn select(
        &mut self,
        clock: Clock,
        coverage: &mut Option<Box<Coverage>>,
    ) -> (Option<Arc<RgbaImage>>, bool) {
        let elapsed = match clock {
            Clock::Running(now) => self.anchor.elapsed(now),
            Clock::Inspect(at) => at,
        };
        let pos = self.show.at(elapsed).expect("validated slideshow");
        if pos.index == self.current {
            return (None, pos.hidden);
        }
        self.pages[self.current].coverage = coverage.take();
        self.current = pos.index;
        *coverage = self.take_coverage();
        (Some(self.pages[self.current].pixels.clone()), pos.hidden)
    }
}
impl Compositor {
    /// Set a presentation anchor without seeking any other source or keyframe.
    pub fn set_slideshow(&mut self, layer: u32, anchor: Anchor) {
        if let Some(player) = self
            .layers
            .iter_mut()
            .filter_map(|d| d.slides.as_mut())
            .find(|p| p.layer == layer)
        {
            player.anchor = anchor;
        }
    }
}
