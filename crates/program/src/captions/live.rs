//! Session-local presenter graphics. No text, voice or media settings
//! travel in a layout edit. Both views share one programme frame.
use super::{Canvas, Layout, Style};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub speech: bool,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub landscape: View,
    pub portrait: View,
}
impl Settings {
    pub fn launch(layout: Layout) -> Self {
        Self {
            landscape: View {
                speech: true,
                style: layout.landscape,
            },
            portrait: View {
                speech: true,
                style: layout.portrait,
            },
        }
    }
    pub fn view(self, canvas: Canvas) -> View {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
    pub fn valid(self) -> bool {
        self.landscape.style.validate().is_ok() && self.portrait.style.validate().is_ok()
    }
    pub fn hide(&mut self) {
        for v in [&mut self.landscape, &mut self.portrait] {
            v.speech = false;
            v.style.show_title = false;
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub expected: u64,
    pub settings: Settings,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Status {
    pub original: Settings,
    pub active: Settings,
    pub revision: u64,
    pub pending: bool,
    pub sample_48k: Option<u64>,
}
impl Status {
    pub fn valid(self) -> bool {
        self.original.valid()
            && self.active.valid()
            && self.original.landscape.speech
            && self.original.portrait.speech
            && if self.revision == 0 {
                self.original == self.active && self.sample_48k.is_none() && !self.pending
            } else {
                self.pending || self.sample_48k.is_some()
            }
    }
    pub fn allows(self, edit: Edit) -> bool {
        self.valid()
            && !self.pending
            && self.revision < u64::MAX
            && edit.expected == self.revision
            && edit.settings.valid()
            && edit.settings != self.active
    }
}
