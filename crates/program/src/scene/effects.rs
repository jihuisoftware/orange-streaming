//! Per-canvas styling. Crop is always expressed in the original source axes.
//! Pixel operations use straight alpha, leaving shared capture and decoder frames untouched.
mod balance;
pub use balance::Balance;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    #[default]
    Original,
    Right,
    Half,
    Left,
}
impl Rotation {
    pub(super) fn swaps(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Key {
    pub screen: Screen,
    pub threshold: u8,
    pub softness: u8,
    pub despill: u8,
}
impl Default for Key {
    fn default() -> Self {
        Self {
            screen: Screen::Green,
            threshold: 12,
            softness: 24,
            despill: 75,
        }
    }
}

/// Signed offsets and softness are in thousandths of the fitted short edge.
/// The color never comes from a covered source pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shadow {
    pub x: i16,
    pub y: i16,
    pub softness: u8,
    pub opacity: u8,
    pub rgb: [u8; 3],
}
impl Default for Shadow {
    fn default() -> Self {
        Self {
            x: 25,
            y: 45,
            softness: 55,
            opacity: 55,
            rgb: [0; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub mirror: bool,
    pub flip: bool,
    pub rotation: Rotation,
    pub brightness: i16,
    pub contrast: i16,
    pub saturation: i16,
    #[serde(skip_serializing_if = "Balance::neutral")]
    pub balance: Balance,
    pub key: Option<Key>,
    /// Percentage of the shorter displayed edge.
    pub radius: u8,
    /// Inside stroke in thousandths of the shorter displayed edge.
    pub border: u8,
    pub border_rgb: [u8; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            mirror: false,
            flip: false,
            rotation: Rotation::Original,
            brightness: 0,
            contrast: 0,
            saturation: 0,
            balance: Balance::default(),
            key: None,
            radius: 0,
            border: 0,
            border_rgb: [255; 3],
            shadow: None,
        }
    }
}
impl Effects {
    pub fn bypass(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.balance.valid()
            || self.radius > 50
            || self.border > 100
            || self.shadow.is_some_and(|s| {
                !(-250..=250).contains(&s.x)
                    || !(-250..=250).contains(&s.y)
                    || s.softness > 150
                    || !(1..=100).contains(&s.opacity)
            })
            || [self.brightness, self.contrast, self.saturation]
                .iter()
                .any(|v| !(-100..=100).contains(v))
            || self
                .key
                .is_some_and(|k| k.threshold > 100 || k.softness > 100 || k.despill > 100)
        {
            return Err("图层效果超出范围");
        }
        Ok(())
    }
    pub(super) fn oriented(self) -> bool {
        self.mirror || self.flip || self.rotation != Rotation::Original
    }
    pub(super) fn framed(self) -> bool {
        self.radius > 0 || self.border > 0
    }
    pub(super) fn mask(self, w: usize, h: usize) -> Vec<Edge> {
        if !self.framed() {
            return Vec::new();
        }
        let short = w.min(h) as f64;
        let radius = short * f64::from(self.radius) / 100.;
        let thickness = if self.border == 0 {
            0.
        } else {
            (short * f64::from(self.border) / 1000.).round().max(1.)
        };
        (0..h)
            .map(|y| {
                let depth = y.min(h - 1 - y) as f64 + 0.5;
                let inset = |pad: f64| {
                    if depth < pad {
                        return u32::MAX;
                    }
                    let r = (radius - pad).max(0.);
                    let dy = (r + pad - depth).max(0.);
                    let x = if dy == 0. {
                        pad
                    } else {
                        pad + r - (r * r - dy * dy).max(0.).sqrt()
                    };
                    (x * 255.).round() as u32
                };
                Edge {
                    outer: inset(0.),
                    inner: inset(thickness),
                }
            })
            .collect()
    }
}
/// Cached horizontal distances in 1/255 pixel units. No square roots on the
/// programme clock, including for a moving camera behind a static mask.
#[derive(Clone, Copy)]
pub(super) struct Edge {
    outer: u32,
    inner: u32,
}
impl Edge {
    pub(super) fn interior(self, depth: usize) -> u32 {
        ((depth as u32 + 1) * 255)
            .saturating_sub(self.inner)
            .min(255)
    }
    #[inline]
    pub fn apply(self, mut pixel: [u8; 4], depth: usize, colour: [u8; 3]) -> [u8; 4] {
        let x = (depth as u32 + 1) * 255;
        let inner = self.interior(depth);
        if inner == 255 {
            return pixel;
        }
        let outer = x.saturating_sub(self.outer).min(255);
        if outer == 0 {
            return [0; 4];
        }
        let fill = inner * u32::from(pixel[3]);
        let line = (outer - inner) * 255;
        let weight = fill + line;
        if weight == 0 {
            return [0; 4];
        }
        if line != 0 {
            for i in 0..3 {
                pixel[i] = ((u32::from(pixel[i]) * fill + u32::from(colour[i]) * line + weight / 2)
                    / weight) as u8;
            }
        }
        pixel[3] = ((weight + 127) / 255) as u8;
        pixel
    }
}

pub(super) struct Filter {
    screen: Option<Screen>,
    matte: [u8; 256],
    suppress: [u8; 256],
    saturation: i32,
    balance: Option<Box<[[u8; 256]; 3]>>,
    tone: [u8; 256],
}
impl Filter {
    pub fn prepare(fx: Effects) -> Option<Box<Self>> {
        if fx.key.is_none()
            && fx.balance.neutral()
            && fx.brightness == 0
            && fx.contrast == 0
            && fx.saturation == 0
        {
            return None;
        }
        // Key from excess green/blue before colour correction. Preserve neutral
        // tones even at threshold zero. Feather with a smooth transition.
        let key = fx.key.unwrap_or_default();
        let low = (f64::from(key.threshold) * 2.55).round().min(254.);
        let width = (f64::from(key.softness) * 2.55).min(255. - low).max(1.);
        let matte = std::array::from_fn(|i| {
            let t = ((i as f64 - low) / width).clamp(0., 1.);
            (255. * (1. - t * t * (3. - 2. * t))).round() as u8
        });
        let suppress = std::array::from_fn(|i| ((i * usize::from(key.despill) + 50) / 100) as u8);
        let tone = std::array::from_fn(|i| {
            let adjusted = (i as f64 - 127.5) * (1. + f64::from(fx.contrast) / 100.)
                + 127.5
                + 2.55 * f64::from(fx.brightness);
            if fx.balance.gamma == 100 {
                adjusted.round().clamp(0., 255.) as u8
            } else {
                let power = 100. / f64::from(fx.balance.gamma.clamp(50, 200));
                ((adjusted / 255.).clamp(0., 1.).powf(power) * 255.).round() as u8
            }
        });
        Some(Box::new(Self {
            screen: fx.key.map(|k| k.screen),
            matte,
            suppress,
            tone,
            balance: fx.balance.tables(),
            saturation: 256 + i32::from(fx.saturation) * 256 / 100,
        }))
    }
    #[inline]
    pub(super) fn keyed(&self, mut pixel: [u8; 4]) -> [u8; 4] {
        if let Some(screen) = self.screen {
            let (channel, other) = match screen {
                Screen::Green => (1, 2),
                Screen::Blue => (2, 1),
            };
            let excess = pixel[channel].saturating_sub(pixel[0].max(pixel[other])) as usize;
            let alpha = self.matte[excess];
            if alpha == 0 {
                return [0; 4];
            }
            pixel[3] = ((u32::from(pixel[3]) * u32::from(alpha) + 127) / 255) as u8;
            pixel[channel] -= self.suppress[excess];
        }
        pixel
    }
    #[inline]
    pub fn apply(&self, pixel: [u8; 4]) -> [u8; 4] {
        let mut pixel = self.keyed(pixel);
        if pixel[3] == 0 && self.screen.is_some() {
            return [0; 4];
        }
        if let Some(tables) = &self.balance {
            for i in 0..3 {
                pixel[i] = tables[i][pixel[i] as usize];
            }
        }
        if self.saturation != 256 {
            let y = (54 * i32::from(pixel[0])
                + 183 * i32::from(pixel[1])
                + 19 * i32::from(pixel[2])
                + 128)
                >> 8;
            for c in &mut pixel[..3] {
                let v = y + (((i32::from(*c) - y) * self.saturation + 128) >> 8);
                *c = self.tone[v.clamp(0, 255) as usize];
            }
        } else {
            for c in &mut pixel[..3] {
                *c = self.tone[*c as usize];
            }
        }
        pixel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::Canvas,
        scene::{
            Compositor, Input, Rect, Scene,
            capture::{Frames, Kind},
        },
        video::Resolution,
    };
    use image::{Rgba, RgbaImage};
    use std::sync::Arc;
    fn sample(p: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        p.as_chunks::<4>().0[y * w + x]
    }
    fn scene() -> Scene {
        let mut s = Scene::new(1, "演示".into());
        s.background = [18, 60, 140];
        s.add(Input::Capture {
            standby_on_loss: false,
            source: Kind::Window,
            target: None,
            stretch: true,
        })
        .unwrap();
        s
    }
    fn render(s: &Scene, f: &Frames, canvas: Canvas) -> Vec<u8> {
        let mut c = Compositor::prepare(s, canvas, true).unwrap();
        let [w, h] = c.size();
        let mut pixels = vec![0; w * h * 4];
        c.render_frames(0, &mut pixels, f);
        pixels
    }
    #[test]
    fn persisted_settings_are_optional_bounded_and_portable() {
        let mut s = scene();
        let raw = serde_json::to_string(&s).unwrap();
        assert!(!raw.contains("effects"));
        assert_eq!(serde_json::from_str::<Scene>(&raw).unwrap(), s);
        s.layers[0].landscape.effects = Effects {
            key: Some(Key::default()),
            border: 10,
            radius: 48,
            mirror: true,
            rotation: Rotation::Right,
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let store = crate::scene::ImageStore::new(dir.path());
        let path = dir.path().join("effects.orange-scene");
        store.export_scene(&s, &path).unwrap();
        let restored = store.import_scene(&path).unwrap();
        assert_eq!(restored, s);
        assert!(restored.bindings().is_empty());
        for invalid in [
            Effects {
                border: 101,
                ..Default::default()
            },
            Effects {
                brightness: -101,
                ..Default::default()
            },
            Effects {
                radius: 51,
                ..Default::default()
            },
            Effects {
                key: Some(Key {
                    despill: 101,
                    ..Default::default()
                }),
                ..Default::default()
            },
        ] {
            s.layers[0].portrait.effects = invalid;
            assert!(s.validate().is_err());
        }
        assert!(serde_json::from_str::<Effects>(r#"{"rotation":"tilt"}"#).is_err());
        assert!(serde_json::from_str::<Effects>(r#"{"shader":"external"}"#).is_err());
    }
    #[test]
    fn green_and_blue_keep_neutrals_alpha_and_smooth_the_edge() {
        for screen in [Screen::Green, Screen::Blue] {
            let fx = Effects {
                key: Some(Key {
                    screen,
                    threshold: 10,
                    softness: 40,
                    despill: 100,
                }),
                ..Default::default()
            };
            let filter = Filter::prepare(fx).unwrap();
            let colour = |v| {
                if screen == Screen::Green {
                    [60, v, 60, 128]
                } else {
                    [60, 60, v, 128]
                }
            };
            assert_eq!(filter.apply(colour(60)), [60, 60, 60, 128]);
            let edge = filter.apply(colour(137));
            assert_eq!(&edge[..3], &[60, 60, 60]);
            assert!((62..=66).contains(&edge[3]));
            assert_eq!(filter.apply(colour(255))[3], 0);
            assert_eq!(filter.apply([250, 30, 20, 145]), [250, 30, 20, 145]);
        }
        let filter = Filter::prepare(Effects {
            saturation: -100,
            brightness: 10,
            contrast: 20,
            ..Default::default()
        })
        .unwrap();
        let p = filter.apply([250, 50, 5, 200]);
        assert!(p[0] == p[1] && p[1] == p[2] && (98..=116).contains(&p[0]));
        assert_eq!(p[3], 200);
    }
    #[test]
    fn crop_precedes_rotation_and_mirror_across_both_source_sizes() {
        let mut s = scene();
        s.layers[0].landscape.crop = Rect {
            x: 500,
            y: 0,
            w: 500,
            h: 1000,
        };
        for (rotation, expected) in [
            (Rotation::Original, [1, 2, 3, 4]),
            (Rotation::Right, [3, 1, 4, 2]),
            (Rotation::Half, [4, 3, 2, 1]),
            (Rotation::Left, [2, 4, 1, 3]),
        ] {
            for mirror in [false, true] {
                for flip in [false, true] {
                    s.layers[0].landscape.effects = Effects {
                        rotation,
                        mirror,
                        flip,
                        ..Default::default()
                    };
                    let mut mixer = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
                    let mut out = vec![0; 320 * 180 * 4];
                    let mut want = expected;
                    if mirror {
                        want.swap(0, 1);
                        want.swap(2, 3);
                    }
                    if flip {
                        want.swap(0, 2);
                        want.swap(1, 3);
                    }
                    for size in [1, 3, 8] {
                        let img = RgbaImage::from_fn(4 * size, 2 * size, |x, y| {
                            Rgba([
                                if x / size < 2 {
                                    0
                                } else {
                                    (x / size - 1 + 2 * (y / size)) as u8
                                },
                                0,
                                0,
                                255,
                            ])
                        });
                        let f = Frames::from([(1, Arc::new(img))]);
                        mixer.render_frames(0, &mut out, &f);
                        let got = [(80, 40), (240, 40), (80, 140), (240, 140)]
                            .map(|(x, y)| sample(&out, 320, x, y)[0]);
                        assert_eq!(got, want);
                    }
                }
            }
        }
    }
    #[test]
    fn keyed_mask_respects_alpha_and_never_modifies_shared_or_missing_sources() {
        let mut s = scene();
        s.layers[0].landscape.effects = Effects {
            key: Some(Key::default()),
            radius: 50,
            border: 50,
            border_rgb: [255, 100, 30],
            ..Default::default()
        };
        s.layers[0].landscape.opacity = 50;
        let frame = Arc::new(RgbaImage::from_fn(8, 4, |x, _| {
            Rgba(if x < 4 {
                [0, 240, 0, 255]
            } else {
                [218, 100, 20, 128]
            })
        }));
        let original = frame.clone();
        let f = Frames::from([(1, frame)]);
        let wide = render(&s, &f, Canvas::Landscape);
        assert_eq!(sample(&wide, 320, 0, 0), [18, 60, 140, 255]);
        assert_eq!(sample(&wide, 320, 80, 90), [18, 60, 140, 255]);
        assert_eq!(sample(&wide, 320, 240, 90), [68, 70, 110, 255]);
        assert_eq!(sample(&wide, 320, 160, 3), [137, 80, 85, 255]);
        let portrait = render(&s, &f, Canvas::Portrait);
        assert_eq!(sample(&portrait, 180, 10, 10), [0, 240, 0, 255]);
        assert_eq!(original.get_pixel(0, 0).0, [0, 240, 0, 255]);
        let absent = render(&s, &Frames::default(), Canvas::Landscape);
        assert_eq!(sample(&absent, 320, 0, 0), [32, 56, 102, 255]);
        assert!(absent.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
    #[test]
    fn rotated_sweep_and_round_overlay_match_a_fresh_composition() {
        let mut s = Scene::new(1, "扫线".into());
        s.add(Input::Pattern).unwrap();
        s.add(Input::Solid { rgb: [175, 22, 22] }).unwrap();
        s.layers[1].landscape.effects = Effects {
            radius: 50,
            border: 20,
            ..Default::default()
        };
        s.layers[1].landscape.opacity = 70;
        for rotation in [
            Rotation::Original,
            Rotation::Left,
            Rotation::Right,
            Rotation::Half,
        ] {
            s.layers[0].landscape.effects.rotation = rotation;
            let mut cached = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
            let mut a = vec![0; 320 * 180 * 4];
            let mut b = a.clone();
            for sample in [0, 1920, 12000, 47520, 48320] {
                cached.render(sample, &mut a);
                Compositor::prepare(&s, Canvas::Landscape, true)
                    .unwrap()
                    .render(sample, &mut b);
                assert!(a == b);
            }
        }
    }
    #[test]
    fn round_corners_and_border_have_normalized_geometry_in_preview_and_output() {
        let mut s = Scene::new(1, "圆角".into());
        s.add(Input::Solid { rgb: [220, 40, 30] }).unwrap();
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            s.layers[0].layout_mut(canvas).effects = Effects {
                radius: 25,
                border: 30,
                ..Default::default()
            };
            for resolution in [Resolution::P540, Resolution::P720, Resolution::P1080] {
                for preview in [false, true] {
                    let mut c = Compositor::at_resolution(
                        &s,
                        canvas,
                        preview,
                        &Default::default(),
                        resolution,
                    )
                    .unwrap();
                    let [w, h] = c.size();
                    let mut out = vec![0; w * h * 4];
                    c.render(0, &mut out);
                    assert_eq!(sample(&out, w, 0, 0), [20, 32, 48, 255]);
                    assert_eq!(sample(&out, w, w / 2, 1), [255; 4]);
                    assert_eq!(sample(&out, w, w / 2, h / 2), [220, 40, 30, 255]);
                    assert_eq!(sample(&out, w, w / 2, h - 1), [255; 4]);
                    let line = (w.min(h) as f64 * 0.03).round() as usize;
                    assert_eq!(sample(&out, w, line - 1, h / 2), [255; 4]);
                    assert_eq!(sample(&out, w, line, h / 2), [220, 40, 30, 255]);
                }
            }
        }
    }
}
