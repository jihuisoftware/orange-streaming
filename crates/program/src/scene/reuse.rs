//! Reuse selected layers without copying media bytes or starting a device.
//! The destination is built on a private scene and validated as a whole.
use super::{Deck, Input, MAX_LAYERS, Rect, Scene, privacy::MAX_MASKS};
use std::collections::BTreeSet;

pub mod replace;
#[cfg(test)]
mod tests;

/// A short-lived selection. Never serialize permissions with a draft.
#[derive(Default)]
pub struct Selection {
    pub source: u32,
    pub layers: BTreeSet<u32>,
    pub keep_bindings: BTreeSet<u32>,
    pub silence_media: bool,
}

pub struct Proposal {
    pub scene: Scene,
    pub first: usize,
    pub carried_masks: usize,
    pub extended_slides: usize,
    pub affected_peers: usize,
    pub shared_audio: usize,
    pub unbound: usize,
}

impl Selection {
    pub fn prepare(&self, deck: &Deck) -> Result<Proposal, &'static str> {
        if self.layers.is_empty() {
            return Err("请勾选要复用的图层");
        }
        deck.validate()?;
        let src = deck
            .scenes
            .iter()
            .find(|s| s.id == self.source)
            .ok_or("来源场景已变化，请重新选择")?;
        let mut target = deck.current().clone();
        let first = target.layers.len();
        if first + self.layers.len() > MAX_LAYERS {
            return Err("加入后会超过 12 个图层，请减少选择");
        }
        if !self.keep_bindings.is_subset(&self.layers) {
            return Err("采集选择已变化，请重新确认绑定");
        }
        let mut unbound = 0;
        let mut shared_audio = 0;
        let mut originals = Vec::new();
        // IDs need not follow stacking order after an operator reorders a scene.
        for layer in src.layers.iter().filter(|l| self.layers.contains(&l.id)) {
            let mut copy = layer.clone();
            copy.id = target.allocate_layer_id()?;
            let keep = self.keep_bindings.contains(&layer.id);
            match &mut copy.input {
                Input::Capture {
                    target: binding,
                    source,
                    ..
                } => {
                    if keep {
                        if !binding
                            .as_ref()
                            .is_some_and(|v| v.kind() == *source && v.valid())
                        {
                            return Err("采集绑定无效，请取消沿用并重新选择设备");
                        }
                    } else {
                        *binding = None;
                        unbound += 1;
                    }
                }
                _ if keep => return Err("只有采集图层可以沿用设备绑定"),
                Input::Media { clip } => {
                    if target
                        .clips()
                        .any(|(_, c)| c.source_key() == clip.source_key())
                    {
                        shared_audio += 1;
                    }
                    if self.silence_media {
                        clip.sends = super::media::Sends {
                            stream: false,
                            recording: false,
                            monitor: false,
                        };
                    }
                }
                _ => {}
            }
            originals.push(layer);
            target.layers.push(copy);
        }
        if originals.len() != self.layers.len() {
            return Err("来源图层已变化，请重新选择");
        }

        let mut carried_masks = 0;
        let mut extended_slides = 0;
        for (offset, old) in originals.into_iter().enumerate() {
            let index = first + offset;
            let new = &target.layers[index];
            let mut missing = Vec::new();
            let mut inherit = |required: Vec<Rect>, existing: Vec<Rect>| {
                for region in required {
                    if !existing.contains(&region) && !missing.contains(&region) {
                        missing.push(region);
                    }
                }
            };
            if old.slideshow().is_some() {
                // An omitted donor may cover just one page. A slideshow's own
                // rectangles cover all pages, so report any broadening up front.
                for digest in old.image_digests() {
                    inherit(src.page_masks(old, digest), target.page_masks(new, digest));
                }
                if !missing.is_empty()
                    && old.image_digests().any(|d| {
                        let existing = src.page_masks(old, d);
                        missing.iter().any(|m| !existing.contains(m))
                    })
                {
                    extended_slides += 1;
                }
            } else {
                inherit(src.masks_when_visible(old), target.masks_for(new));
            }
            if new.masks.len() + missing.len() > MAX_MASKS {
                return Err("继承遮挡后单层会超过 8 处，请同时选择提供遮挡的同源图层或先整理遮挡");
            }
            carried_masks += missing.len();
            target.layers[index].masks.extend(missing);
        }
        target.validate()?;
        let affected_peers = deck
            .current()
            .layers
            .iter()
            .filter(|layer| {
                if layer.slideshow().is_some() {
                    layer
                        .image_digests()
                        .any(|d| target.page_masks(layer, d) != deck.current().page_masks(layer, d))
                } else {
                    target.masks_for(layer) != deck.current().masks_for(layer)
                }
            })
            .count();
        Ok(Proposal {
            scene: target,
            first,
            carried_masks,
            extended_slides,
            affected_peers,
            shared_audio,
            unbound,
        })
    }
}
