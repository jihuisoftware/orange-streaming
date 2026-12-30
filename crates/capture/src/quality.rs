//! Capture health as observed by one consumer, before any intentional video
//! delay. Remember the identity of the last image without keeping it alive.
use super::{Snapshot, Target};
use image::RgbaImage;
use orange_program::scene::{
    Input, Scene,
    capture::health::{Content, Problem, Reading},
};
use orange_program::video::watch::PictureGrid;
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
    time::Instant,
};

fn problem(message: &str) -> Problem {
    match message {
        "等待第一帧" => Problem::Waiting,
        "窗口已隐藏或最小化" | "所选窗口已隐藏或最小化" => Problem::Hidden,
        "来源尺寸变更中" => Problem::Resizing,
        orange_program::scene::capture::SIZE_CHANGED => Problem::SizeMismatch,
        "采集超时，等待恢复" => Problem::Timeout,
        "摄像头中断，正在重连原设备" => Problem::Reconnecting,
        "采集来源已关闭，请重新选择"
        | "原窗口已关闭，请重新选择"
        | "显示器已断开，请重新选择"
        | "原摄像头已断开或发生变化，请连接后重新选择" => Problem::Closed,
        "摄像头未授权。请在「系统设置 → 隐私与安全性 → 摄像头」允许本应用，然后重新选择。"
        | "请在「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」中允许本应用，必要时重启后再选。" => {
            Problem::Permission
        }
        _ => Problem::Unavailable,
    }
}

/// A stalled consumer cannot vouch for the picture while it was away.
const MAX_INTERVAL_MS: u64 = 1000;

#[derive(Default)]
struct Picture {
    grid: PictureGrid,
    stats: Content,
}

impl Picture {
    fn reset(&mut self) {
        self.grid.clear();
        self.stats.near_black = false;
        self.stats.black_ms = 0;
        self.stats.unchanged_ms = 0;
        self.stats.repeated_updates = 0;
    }

    fn observe(&mut self, frame: &RgbaImage, update: bool, delta: u64) -> Content {
        let first = self.grid.is_empty();
        // The same immutable frame can be returned at every programme tick.
        let (black, same) = if first || update {
            let Some(pair) = self.grid.compare(frame.dimensions(), frame.as_raw()) else {
                self.reset();
                return self.stats;
            };
            pair
        } else {
            (self.stats.near_black, true)
        };
        let s = &mut self.stats;
        if same {
            s.unchanged_ms += delta;
            s.repeated_updates += u64::from(update);
            s.longest_unchanged_ms = s.longest_unchanged_ms.max(s.unchanged_ms);
        } else {
            s.changes += u64::from(!first);
            s.unchanged_ms = 0;
            s.repeated_updates = 0;
        }
        if black && s.near_black {
            s.black_ms += delta;
            s.longest_black_ms = s.longest_black_ms.max(s.black_ms);
        } else {
            s.black_ms = 0;
        }
        s.near_black = black;
        *s
    }
}

#[derive(Default)]
pub struct Tracker {
    slots: BTreeMap<u32, Slot>,
}

struct Slot {
    target: Target,
    image: Weak<RgbaImage>,
    picture: Picture,
    producer: Option<u64>,
    started: Instant,
    lost: Option<u64>,
    latest: Option<u64>,
    rate_start: u64,
    rate_updates: u64,
    reading: Reading,
}

impl Slot {
    fn new(scene: u32, layer: u32, target: &Target, now: Instant) -> Self {
        Self {
            target: target.clone(),
            image: Weak::new(),
            picture: Picture::default(),
            producer: None,
            started: now,
            lost: None,
            latest: None,
            rate_start: 0,
            rate_updates: 0,
            reading: Reading {
                scene,
                layer,
                kind: target.kind(),
                elapsed_ms: 0,
                available: false,
                problem: None,
                first_frame_ms: None,
                width: 0,
                height: 0,
                polls: 0,
                available_polls: 0,
                updates: 0,
                updates_per_second_x10: None,
                last_update_ms: None,
                longest_poll_ms: 0,
                interruptions: 0,
                recoveries: 0,
                current_loss_ms: 0,
                longest_loss_ms: 0,
                resizes: 0,
                producer_changes: 0,
                content: None,
            },
        }
    }

    fn observe(&mut self, snapshot: &Snapshot, now: Instant) {
        let r = &mut self.reading;
        let elapsed = now.saturating_duration_since(self.started).as_millis() as u64;
        let delta = elapsed.saturating_sub(r.elapsed_ms);
        r.longest_poll_ms = r.longest_poll_ms.max(delta);
        r.elapsed_ms = elapsed;
        r.polls += 1;
        let image = snapshot.frames.get(&r.layer).filter(|img| {
            img.width() > 0 && img.height() > 0 && !snapshot.issues.contains_key(&r.layer)
        });
        if let Some(img) = image {
            r.available_polls += 1;
            if !r.available {
                if let Some(since) = self.lost.take() {
                    r.recoveries += 1;
                    r.longest_loss_ms = r.longest_loss_ms.max(elapsed.saturating_sub(since));
                }
                r.first_frame_ms.get_or_insert(elapsed);
                self.rate_start = elapsed;
                self.rate_updates = 0;
                r.current_loss_ms = 0;
            }
            let mut changed = false;
            if let Some(&id) = snapshot.instances.get(&r.layer) {
                changed = self.producer.is_some_and(|old| old != id);
                self.producer = Some(id);
                r.producer_changes += u64::from(changed);
            }
            let update = !r.available || changed || !self.image.ptr_eq(&Arc::downgrade(img));
            if changed || img.dimensions() != (r.width, r.height) || delta > MAX_INTERVAL_MS {
                self.picture.reset();
            }
            r.content = Some(self.picture.observe(img, update, delta));
            if update {
                if r.updates > 0 && img.dimensions() != (r.width, r.height) {
                    r.resizes += 1;
                }
                (r.width, r.height) = img.dimensions();
                r.updates += 1;
                // First image establishes the start of a rate measurement.
                if r.available {
                    self.rate_updates += 1;
                }
                self.image = Arc::downgrade(img);
                self.latest = Some(elapsed);
            }
            r.available = true;
            r.problem = None;
            let span = elapsed.saturating_sub(self.rate_start);
            if span >= 2000 {
                r.updates_per_second_x10 = Some(
                    ((self.rate_updates * 10000 + span / 2) / span).min(u64::from(u32::MAX)) as u32,
                );
                self.rate_start = elapsed;
                self.rate_updates = 0;
            }
        } else {
            if r.available {
                r.interruptions += 1;
                self.lost = Some(elapsed);
                self.image = Weak::new();
                self.picture.reset();
                r.content = Some(self.picture.stats);
            }
            r.available = false;
            r.problem = Some(
                snapshot
                    .issues
                    .get(&r.layer)
                    .map_or(Problem::Unavailable, |s| problem(s)),
            );
            r.updates_per_second_x10 = None;
            if let Some(since) = self.lost {
                r.current_loss_ms = elapsed.saturating_sub(since);
                r.longest_loss_ms = r.longest_loss_ms.max(r.current_loss_ms);
            }
        }
        r.last_update_ms = self.latest.map(|stamp| elapsed.saturating_sub(stamp));
    }
}

impl Tracker {
    pub fn sample(&mut self, scene: &Scene, snapshot: &Snapshot) {
        self.at(scene, snapshot, Instant::now());
    }
    pub fn readings(&self) -> impl Iterator<Item = Reading> + '_ {
        self.slots.values().map(|s| s.reading)
    }
    fn at(&mut self, scene: &Scene, snapshot: &Snapshot, now: Instant) {
        if self.slots.is_empty() && snapshot.frames.is_empty() && snapshot.issues.is_empty() {
            return;
        }
        self.slots.retain(|layer, slot| {
            slot.reading.scene == scene.id
                && (snapshot.frames.contains_key(layer) || snapshot.issues.contains_key(layer))
                && scene.layers.iter().any(|l| {
                    l.id == *layer
                        && l.needs_capture()
                        && matches!(&l.input,Input::Capture{target:Some(t),..} if t==&slot.target)
                })
        });
        for layer in &scene.layers {
            if layer.needs_capture()
                && let Input::Capture {
                    target: Some(target),
                    ..
                } = &layer.input
                && (snapshot.frames.contains_key(&layer.id)
                    || snapshot.issues.contains_key(&layer.id))
            {
                self.slots
                    .entry(layer.id)
                    .or_insert_with(|| Slot::new(scene.id, layer.id, target, now))
                    .observe(snapshot, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::capture::Kind;
    use std::time::Duration;
    fn scene() -> Scene {
        let mut scene = Scene::new(3, "private title".into());
        scene
            .add(Input::Capture {
                source: Kind::Camera,
                standby_on_loss: false,
                stretch: false,
                target: Some(Target::Camera {
                    group: "private group".into(),
                    stream: "private stream".into(),
                    max_width: 1280,
                    fps: 25,
                }),
            })
            .unwrap();
        scene
    }
    #[test]
    fn unchanged_delivery_and_noisy_black_have_independent_clocks() {
        let scene = scene();
        let id = scene.layers[0].id;
        let mut tracker = Tracker::default();
        let start = Instant::now();
        let mut snap = Snapshot::default();
        let mut sample = |ms, level: Option<u8>| {
            if let Some(value) = level {
                let img = RgbaImage::from_pixel(27, 48, image::Rgba([value, 0, 0, 255]));
                snap.frames.insert(id, Arc::new(img));
            }
            tracker.at(&scene, &snap, start + Duration::from_millis(ms));
            tracker.readings().next().unwrap().content.unwrap()
        };
        assert_eq!(sample(0, Some(13)), Content::default());
        for n in 1..=125 {
            let c = sample(n * 40, Some(13));
            assert_eq!(
                (c.unchanged_ms, c.repeated_updates, c.changes),
                (n * 40, n, 0)
            );
        }
        let held = sample(5400, None);
        assert_eq!((held.unchanged_ms, held.repeated_updates), (5400, 125));
        let dark = sample(5500, Some(12));
        assert!(dark.near_black);
        assert_eq!(
            (dark.black_ms, dark.unchanged_ms, dark.repeated_updates),
            (0, 0, 0)
        );
        sample(6000, Some(4));
        let noise = sample(6500, Some(9));
        assert_eq!(
            (noise.black_ms, noise.unchanged_ms, noise.changes),
            (1000, 0, 3)
        );
        let recovered = sample(6700, Some(13));
        assert!(!recovered.near_black);
        assert_eq!(
            (
                recovered.black_ms,
                recovered.longest_black_ms,
                recovered.longest_unchanged_ms
            ),
            (0, 1000, 5400)
        );
        let r = tracker.readings().next().unwrap();
        assert!(r.available && r.interruptions == 0);
        assert_eq!(r.updates, 130);
    }

    #[test]
    fn gaps_resizes_and_instance_changes_break_spans_without_claiming_motion() {
        let scene = scene();
        let id = scene.layers[0].id;
        let start = Instant::now();
        let mut tracker = Tracker::default();
        let mut snap = Snapshot::default();
        snap.instances.insert(id, 1);
        snap.frames.insert(id, Arc::new(RgbaImage::new(1, 1)));
        let mut at = |ms, snap: &Snapshot| {
            tracker.at(&scene, snap, start + Duration::from_millis(ms));
            let r = tracker.readings().next().unwrap();
            let c = r.content.unwrap();
            assert_eq!(c.changes, 0);
            assert_eq!(c.black_ms, c.unchanged_ms);
            c
        };
        at(0, &snap);
        assert_eq!(at(1000, &snap).black_ms, 1000);
        assert_eq!(at(2001, &snap).black_ms, 0);
        assert_eq!(at(2600, &snap).black_ms, 599);
        snap.instances.insert(id, 2);
        assert_eq!(at(2700, &snap).black_ms, 0);
        at(3000, &snap);
        snap.frames.insert(id, Arc::new(RgbaImage::new(3, 2)));
        assert_eq!(at(3400, &snap).black_ms, 0);
        at(3500, &snap);
        snap.issues.insert(id, "hidden");
        let lost = at(3600, &snap);
        assert!(!lost.near_black);
        assert_eq!((lost.black_ms, lost.longest_black_ms), (0, 1000));
        snap.issues.clear();
        assert_eq!(at(4000, &snap).black_ms, 0);
        snap.frames.insert(id, Arc::new(RgbaImage::new(0, 0)));
        assert!(!at(4200, &snap).near_black);
        assert!(!tracker.readings().next().unwrap().available);
    }

    #[test]
    fn repeated_images_are_available_not_new_updates_and_pixels_are_released() {
        let scene = scene();
        let mut t = Tracker::default();
        let start = Instant::now();
        let mut snap = Snapshot::default();
        let id = scene.layers[0].id;
        snap.issues.insert(id, "waiting");
        t.at(&scene, &snap, start);
        snap.issues.clear();
        let frame = Arc::new(RgbaImage::new(320, 180));
        let weak = Arc::downgrade(&frame);
        snap.frames.insert(id, frame);
        for i in 1..=51 {
            t.at(&scene, &snap, start + Duration::from_millis(40 * i));
        }
        let r = t.readings().next().unwrap();
        assert_eq!(
            (r.polls, r.available_polls, r.updates, r.first_frame_ms),
            (52, 51, 1, Some(40))
        );
        assert_eq!(r.updates_per_second_x10, Some(0));
        assert!(r.available && r.interruptions == 0 && r.last_update_ms == Some(2000));
        snap.frames.clear();
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn missing_samples_recover_without_replaying_images_or_crossing_bindings() {
        let mut scene = scene();
        let id = scene.layers[0].id;
        let mut t = Tracker::default();
        let mut snap = Snapshot::default();
        let start = Instant::now();
        snap.instances.insert(id, 12);
        for i in 0..=50 {
            snap.frames.insert(id, Arc::new(RgbaImage::new(4, 2)));
            t.at(&scene, &snap, start + Duration::from_millis(40 * i));
        }
        assert_eq!(
            t.readings().next().unwrap().updates_per_second_x10,
            Some(250)
        );
        snap.issues.insert(id, "test error");
        for ms in [2100, 2200, 2500] {
            t.at(&scene, &snap, start + Duration::from_millis(ms));
        }
        let r = t.readings().next().unwrap();
        assert!(!r.available);
        assert_eq!(r.problem, Some(Problem::Unavailable));
        assert_eq!(
            (r.current_loss_ms, r.interruptions, r.longest_poll_ms),
            (400, 1, 300)
        );
        snap.issues.clear();
        snap.frames.insert(id, Arc::new(RgbaImage::new(8, 4)));
        snap.instances.insert(id, 13);
        t.at(&scene, &snap, start + Duration::from_millis(2600));
        let r = t.readings().next().unwrap();
        assert_eq!(
            (
                r.recoveries,
                r.producer_changes,
                r.resizes,
                r.longest_loss_ms
            ),
            (1, 1, 1, 500)
        );
        assert_eq!(r.updates_per_second_x10, None);
        assert_eq!(r.problem, None);
        if let Input::Capture {
            target: Some(Target::Camera { stream, .. }),
            ..
        } = &mut scene.layers[0].input
        {
            *stream = "another".into();
        }
        t.at(&scene, &snap, start + Duration::from_millis(2640));
        assert_eq!(t.readings().next().unwrap().polls, 1);
        let content = t.readings().next().unwrap().content.unwrap();
        assert_eq!(
            (content.longest_black_ms, content.longest_unchanged_ms),
            (0, 0)
        );
        scene.layers.clear();
        t.at(&scene, &snap, start + Duration::from_millis(2680));
        assert_eq!(t.readings().count(), 0);
    }
}
