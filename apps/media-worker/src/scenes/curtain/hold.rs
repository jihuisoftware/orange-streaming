//! Each scene owns its snapshots, including the outgoing side of a take.
//! The controller only sees the layer number and availability.
use super::{Bank, Group, Input, Marker, Mask, Prepared};
use orange_program::scene::{
    capture::{
        Frames,
        curtain::hold::{Phase, View},
    },
    timing::History,
};
use std::{collections::BTreeMap, sync::Arc};

const BUDGET: u64 = 64 * 1024 * 1024;

enum Picture {
    Next,
    Still(Arc<image::RgbaImage>),
    Blank,
}
struct Held {
    instance: u64,
    gate: u64,
    image: Picture,
}
#[derive(Default)]
pub(in crate::scenes) struct Pictures(BTreeMap<u32, Held>);

impl Pictures {
    pub(super) fn set(
        &mut self,
        layer: u32,
        frozen: bool,
        gate: u64,
        raw: &orange_capture::Snapshot,
    ) {
        if frozen {
            self.0.insert(
                layer,
                Held {
                    instance: raw.instances[&layer],
                    gate,
                    image: Picture::Next,
                },
            );
        } else {
            self.0.remove(&layer);
        }
    }
    pub(in crate::scenes) fn before_delay(&self, frames: &mut Frames) {
        for (id, h) in &self.0 {
            if !matches!(h.image, Picture::Next) {
                frames.remove(id);
            }
        }
    }
    pub(in crate::scenes) fn paint(&mut self, frames: &mut Frames, timing: &mut History) {
        for (&id, h) in &mut self.0 {
            match &h.image {
                Picture::Next => {
                    // Freeze the delayed picture the audience would see on
                    // this tick. Never replay hidden input on release.
                    h.image = frames
                        .get(&id)
                        .map_or(Picture::Blank, |frame| Picture::Still(frame.clone()));
                    timing.forget(id);
                }
                Picture::Still(frame) => {
                    frames.insert(id, frame.clone());
                }
                Picture::Blank => {}
            }
        }
    }
}

impl Prepared {
    pub(super) fn check_holds(&mut self, mask: Mask, gate: Option<u64>) {
        for (&id, h) in &mut self.held.0 {
            let Picture::Still(image) = &h.image else {
                continue;
            };
            let safe=gate==Some(h.gate)
                && self.sampled.instances.get(&id)==Some(&h.instance)
                && !self.sampled.issues.contains_key(&id)
                && self.sampled.frames.get(&id).is_some_and(|frame|frame.dimensions()==image.dimensions())
                && self.scene.layers.iter().any(|l|l.id==id && !l.locked && l.needs_capture()
                    && matches!(l.input,Input::Capture{source,..} if !mask.blocked(Group::of(source))));
            if !safe {
                h.image = Picture::Blank;
            }
        }
    }
}

impl Bank {
    pub(super) fn track(&mut self, current: &Prepared) {
        if self.holds.is_empty() && current.held.0.is_empty() {
            return;
        }
        let markers = current.held.0.iter().map(|(&layer, h)| Marker {
            layer,
            blank: matches!(h.image, Picture::Blank),
        });
        if !self.holds.iter().copied().eq(markers.clone()) {
            self.holds.clear();
            self.holds.extend(markers);
            self.status.revision += 1;
            self.status.pending = true;
        }
    }
    fn phase(&self, id: u32) -> Phase {
        match self.holds.iter().find(|m| m.layer == id) {
            Some(m) if m.blank => Phase::Blank,
            Some(_) => Phase::Frozen,
            None => Phase::Live,
        }
    }
    pub(super) fn can_hold(&self, layer: u32, frozen: bool) -> bool {
        let mut found = false;
        let mut bytes = 0u64;
        for input in self.signature.iter().flatten() {
            if input.layer == layer {
                if !input.ready
                    || self.status.mask.blocked(input.group)
                    || frozen != (self.phase(layer) == Phase::Live)
                {
                    return false;
                }
                if !frozen {
                    return true;
                }
                found = true;
            }
            if input.layer == layer || self.phase(input.layer) == Phase::Frozen {
                let Some((w, h)) = input.size else {
                    return false;
                };
                bytes = bytes.saturating_add((u64::from(w) * u64::from(h)).saturating_mul(4));
            }
        }
        found && bytes <= BUDGET
    }
    pub(in crate::scenes) fn hold_views(&self) -> Vec<View> {
        self.signature
            .iter()
            .flatten()
            .map(|input| {
                let layer = input.layer;
                let phase = self.phase(layer);
                View {
                    layer,
                    group: input.group,
                    phase,
                    enabled: self.can_hold(layer, phase == Phase::Live),
                }
            })
            .collect()
    }
}
