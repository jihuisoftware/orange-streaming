//! Delay selected live pictures without delaying their health or mutating
//! source frames. Each scene owns its own history and both canvases sample it once.
use super::{
    Input, Scene,
    capture::{Frames, Target},
};
use crate::video::Rate;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

pub(crate) fn zero(ms: &u16) -> bool {
    *ms == 0
}
pub fn rounded_samples(ms: u16, rate: Rate) -> u64 {
    let step = rate.samples() as u64;
    (u64::from(ms) * 48 + step / 2) / step * step
}
pub fn pattern_time(sample: u64, ms: u16, rate: Rate) -> u64 {
    let delay = rounded_samples(ms, rate);
    sample.checked_sub(delay).unwrap_or(47999)
}

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_FRAMES: usize = 32;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub requested_ms: u16,
    pub target_samples: u64,
    pub held_samples: u64,
    pub warming: bool,
    pub limited: bool,
    pub bytes: usize,
}
#[derive(Default)]
pub struct History {
    scene: Option<u32>,
    queues: BTreeMap<u32, Track>,
    pub status: BTreeMap<u32, Status>,
}
struct Track {
    first: u64,
    ms: u16,
    rate: Rate,
    target: Option<Target>,
    instance: Option<u64>,
    bytes: usize,
    samples: VecDeque<(u64, Arc<RgbaImage>)>,
}
impl Track {
    fn pop(&mut self) {
        let (_, img) = self.samples.pop_front().unwrap();
        if self
            .samples
            .front()
            .is_none_or(|(_, next)| !Arc::ptr_eq(next, &img))
        {
            self.bytes -= img.as_raw().len();
        }
    }
    fn push(&mut self, at: u64, frame: &mut Arc<RgbaImage>, limit: usize) -> Status {
        let target = rounded_samples(self.ms, self.rate);
        let wanted = at.saturating_sub(target);
        if self.samples.back().is_some_and(|(t, _)| *t == at) {
            let (_, image) = self.samples.pop_back().unwrap();
            if self
                .samples
                .back()
                .is_none_or(|(_, prev)| !Arc::ptr_eq(prev, &image))
            {
                self.bytes -= image.as_raw().len();
            }
        }
        if self
            .samples
            .back()
            .is_none_or(|(_, old)| !Arc::ptr_eq(old, frame))
        {
            self.bytes += frame.as_raw().len();
        }
        self.samples.push_back((at, frame.clone()));
        while self.samples.len() > 1
            && (self.samples[1].0 <= wanted
                || self.bytes > limit
                || self.samples.len() > MAX_FRAMES)
        {
            self.pop();
        }
        let (when, img) = self.samples.front().unwrap();
        *frame = img.clone();
        let held = at - *when;
        let warming = at - self.first < target;
        let limited = self.bytes > limit || (!warming && held < target);
        if self.bytes > limit {
            // Even one frame exceeds this source's share. Keep no reference.
            self.pop();
        }
        Status {
            requested_ms: self.ms,
            target_samples: target,
            held_samples: held,
            warming,
            limited,
            bytes: self.bytes,
        }
    }
}
impl History {
    /// A frozen source must restart from live input, even if it is
    /// released immediately on the next tick.
    pub fn forget(&mut self, layer: u32) {
        self.queues.remove(&layer);
        self.status.remove(&layer);
    }
    pub fn clear(&mut self) {
        self.queues.clear();
        self.status.clear();
        self.scene = None;
    }
    pub fn apply(
        &mut self,
        scene: &Scene,
        at: u64,
        rate: Rate,
        frames: &mut Frames,
        instances: &BTreeMap<u32, u64>,
    ) {
        self.apply_bounded(scene, at, rate, frames, instances, MAX_BYTES)
    }
    fn apply_bounded(
        &mut self,
        scene: &Scene,
        at: u64,
        rate: Rate,
        frames: &mut Frames,
        instances: &BTreeMap<u32, u64>,
        budget: usize,
    ) {
        if self.scene != Some(scene.id) {
            self.clear();
            self.scene = Some(scene.id);
        }
        let delayed = |l: &&super::Layer| l.video_delay_ms > 0 && l.needs_capture();
        let count = scene.layers.iter().filter(delayed).count();
        if count == 0 {
            self.status.clear();
            self.queues.clear();
            return;
        }
        let limit = budget / count;
        self.queues.retain(|id, _| {
            frames.contains_key(id) && scene.layers.iter().filter(delayed).any(|l| l.id == *id)
        });
        self.status.retain(|id, _| self.queues.contains_key(id));
        for l in scene.layers.iter().filter(delayed) {
            let Input::Capture { target, .. } = &l.input else {
                continue;
            };
            let Some(frame) = frames.get_mut(&l.id) else {
                continue;
            };
            let instance = instances.get(&l.id).copied();
            let ms = l.video_delay_ms;
            let make = || Track {
                first: at,
                ms,
                rate,
                target: target.clone(),
                instance,
                bytes: 0,
                samples: VecDeque::with_capacity(MAX_FRAMES + 1),
            };
            let q = self.queues.entry(l.id).or_insert_with(make);
            if q.ms != ms
                || q.rate != rate
                || q.target.as_ref() != target.as_ref()
                || q.instance != instance
                || q.samples.back().is_some_and(|(t, p)| {
                    at < *t || at - *t > 24000 || p.dimensions() != frame.dimensions()
                })
            {
                *q = make();
            }
            let status = q.push(at, frame, limit);
            self.status.insert(l.id, status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::capture::Kind;
    fn demo() -> Scene {
        let mut s = Scene::new(1, "直播".into());
        s.add(Input::Capture {
            source: Kind::Camera,
            stretch: true,
            target: None,
            standby_on_loss: true,
        })
        .unwrap();
        s.layers[0].video_delay_ms = 200;
        s
    }
    fn image(n: u8) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::from_pixel(2, 2, image::Rgba([n, 0, 0, 255])))
    }
    #[test]
    fn clock_rounding_and_long_run_have_no_accumulated_error() {
        for rate in [Rate::Fps25, Rate::Fps30] {
            let step = rate.samples() as u64;
            let mut h = History::default();
            let mut scene = demo();
            scene.add(scene.layers[0].input.clone()).unwrap();
            let n = rounded_samples(200, rate) / step;
            for tick in 0..rate.fps() as u64 * 60 {
                let p = image((tick % 251) as u8);
                let mut frames = Frames::from([(1, p.clone()), (2, p.clone())]);
                h.apply(&scene, tick * step, rate, &mut frames, &Default::default());
                assert_eq!(
                    frames[&1].get_pixel(0, 0)[0],
                    (tick.saturating_sub(n) % 251) as u8
                );
                assert!(Arc::ptr_eq(&p, &frames[&2]));
                assert_eq!(h.status[&1].warming, tick < n);
                assert!(!h.status[&1].limited);
                assert!(h.queues[&1].samples.len() <= n as usize + 1);
            }
        }
        assert_eq!(rounded_samples(100, Rate::Fps25), 5760);
        assert_eq!(rounded_samples(100, Rate::Fps30), 4800);
    }
    #[test]
    fn retime_disconnect_cut_resize_or_replacement_cannot_replay_old_pixels() {
        let mut h = History::default();
        let mut s = demo();
        let mut ids = BTreeMap::from([(1, 99)]);
        for tick in 0..12 {
            let mut frames = Frames::from([(1, image(tick))]);
            if tick == 2 {
                frames.clear();
            }
            if tick == 4 {
                ids.insert(1, 100);
            }
            if tick == 5 {
                s.layers[0].video_delay_ms = 400;
            }
            if tick == 6 {
                s.id = 2;
            }
            if tick == 7 {
                h.clear();
            }
            if tick == 8 {
                s.layers[0].landscape.visible = false;
                s.layers[0].portrait.opacity = 0;
            }
            if tick == 9 {
                s.layers[0].portrait.opacity = 100;
            }
            if tick == 10 {
                frames.insert(
                    1,
                    Arc::new(RgbaImage::from_pixel(4, 4, image::Rgba([10, 0, 0, 255]))),
                );
            }
            h.apply(&s, u64::from(tick) * 1920, Rate::Fps25, &mut frames, &ids);
            if tick == 2 {
                assert!(frames.is_empty() && h.queues.is_empty());
            } else {
                assert_eq!(
                    frames[&1].get_pixel(0, 0)[0],
                    if tick == 1 { 0 } else { tick }
                );
            }
        }
    }
    #[test]
    fn budget_limits_motion_and_deduplicates_stationary_snapshots() {
        let mut h = History::default();
        let s = demo();
        let still = image(25);
        for tick in 0..16 {
            let mut frames =
                Frames::from([(1, if tick < 8 { still.clone() } else { image(tick) })]);
            h.apply_bounded(
                &s,
                u64::from(tick) * 1920,
                Rate::Fps25,
                &mut frames,
                &Default::default(),
                32,
            );
            assert!(h.status[&1].bytes <= 32);
            if tick == 7 {
                assert_eq!(h.status[&1].bytes, 16);
                assert!(!h.status[&1].limited);
            }
            if tick >= 10 {
                assert!(h.status[&1].limited);
                assert_eq!(frames[&1].get_pixel(0, 0)[0], tick - 1);
            }
        }
    }
    #[test]
    fn settings_roundtrip_and_reject_invalid_layers() {
        let mut scene = demo();
        assert_eq!(
            serde_json::from_slice::<Scene>(&serde_json::to_vec(&scene).unwrap()).unwrap(),
            scene
        );
        scene.layers[0].video_delay_ms = 1001;
        assert!(scene.validate().is_err());
        scene.layers[0].video_delay_ms = 20;
        scene.layers[0].input = Input::Pattern;
        assert!(scene.validate().is_err());
        scene.layers[0].video_delay_ms = 0;
        assert!(
            !serde_json::to_string(&scene)
                .unwrap()
                .contains("video_delay_ms")
        );
    }
}
