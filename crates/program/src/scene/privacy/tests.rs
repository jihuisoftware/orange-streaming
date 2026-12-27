use super::*;
use crate::{
    canvas::Canvas,
    scene::{
        Compositor,
        capture::{Frames, Kind, Target},
        effects::{Effects, Key},
        media::{Clip, Format, MediaFile},
        motion::{Interpolation, Key as Pose, Repeat, Track},
    },
};
use image::{Rgba, RgbaImage};
use std::sync::Arc;
const AREA: Rect = Rect {
    x: 150,
    y: 200,
    w: 300,
    h: 400,
};
fn scene() -> Scene {
    let mut s = Scene::new(1, "Demo".into());
    s.background = [10, 30, 80];
    s.add(Input::Capture {
        source: Kind::Window,
        target: None,
        standby_on_loss: true,
        stretch: true,
    })
    .unwrap();
    s
}

#[test]
fn crop_windows_round_trip_every_orientation_and_stay_inside_the_current_crop() {
    let base = Rect {
        x: 80,
        y: 120,
        w: 800,
        h: 600,
    };
    for turn in [
        Rotation::Original,
        Rotation::Right,
        Rotation::Half,
        Rotation::Left,
    ] {
        for mirror in [false, true] {
            for flip in [false, true] {
                let view = View {
                    left: 12,
                    top: 30,
                    width: 100,
                    height: 200,
                    source: [2000, 1000],
                    crop: base,
                    rotation: turn,
                    mirror,
                    flip,
                };
                assert_eq!(view.source_crop(Rect::FULL), Some(base));
                let region = Rect {
                    x: 100,
                    y: 250,
                    w: 400,
                    h: 500,
                };
                let c = view.source_crop(region).unwrap();
                assert_eq!(Some(c), view.selection([22, 80, 62, 180]));
                assert!(
                    c.valid()
                        && c.x >= base.x
                        && c.y >= base.y
                        && c.x + c.w <= base.x + base.w
                        && c.y + c.h <= base.y + base.h
                );
                for aspect in [[1, 1], [16, 9], [9, 16]] {
                    let frame = view.centred_window(aspect).unwrap();
                    let pick = view.source_crop(frame).unwrap();
                    assert!(pick.w == base.w || pick.h == base.h);
                    let mut pixel_ratio = f64::from(pick.w) * 2. / f64::from(pick.h);
                    if turn.swaps() {
                        pixel_ratio = 1. / pixel_ratio;
                    }
                    assert!(
                        (pixel_ratio - f64::from(aspect[0]) / f64::from(aspect[1])).abs() < 0.01
                    );
                }
                assert!(view.centred_window([0, 1]).is_none());
                assert!(view.centred_window([1, 9000]).is_none());
                assert!(
                    view.source_crop(Rect {
                        x: 500,
                        y: 500,
                        w: 10,
                        h: 10
                    })
                    .is_none()
                );
                assert!(
                    view.source_crop(Rect {
                        x: u16::MAX,
                        ..Rect::FULL
                    })
                    .is_none()
                );
            }
        }
    }
}

#[test]
fn crop_repeated_selection_does_not_expand_rounding_or_modify_mask_coverage() {
    let v = View {
        left: 0,
        top: 0,
        width: 320,
        height: 180,
        source: [641, 321],
        crop: Rect {
            x: 120,
            y: 10,
            w: 301,
            h: 850,
        },
        rotation: Rotation::Original,
        mirror: false,
        flip: false,
    };
    let region = Rect {
        x: 500,
        y: 0,
        w: 500,
        h: 1000,
    };
    let next = v.source_crop(region).unwrap();
    assert_eq!(
        next,
        Rect {
            x: 271,
            y: 10,
            w: 150,
            h: 850
        }
    );
    assert_eq!(
        v.selection([160, 0, 320, 180]).unwrap(),
        Rect {
            x: 270,
            y: 10,
            w: 151,
            h: 850
        }
    );
    let small = View {
        crop: Rect {
            x: 200,
            y: 200,
            w: 10,
            h: 10,
        },
        ..v
    };
    assert_eq!(small.source_crop(Rect::FULL), Some(small.crop));
    assert_eq!(small.source_crop(region), None);
    assert_eq!(View { width: 0, ..v }.source_crop(region), None);
}

#[test]
fn compatibility_rejects_unsupported_sources_and_bad_bounds() {
    let mut s = scene();
    let old = serde_json::to_string(&s).unwrap();
    assert!(!old.contains("masks"));
    assert_eq!(serde_json::from_str::<Scene>(&old).unwrap(), s);
    s.layers[0].masks = vec![AREA; MAX_MASKS];
    assert!(s.validate().is_ok());
    for mask in [
        Rect { w: 9, ..AREA },
        Rect { x: 701, ..AREA },
        Rect { y: 601, ..AREA },
    ] {
        s.layers[0].masks = vec![mask];
        assert!(s.validate().is_err());
    }
    s.layers[0].masks = vec![AREA; MAX_MASKS + 1];
    assert!(s.validate().is_err());
    s.layers[0].masks = vec![AREA];
    for input in [
        Input::Pattern,
        Input::Solid { rgb: [0; 3] },
        Input::Media {
            clip: Clip::new(MediaFile {
                digest: "a".repeat(64),
                format: Format::Wav,
            }),
        },
    ] {
        s.layers[0].input = input;
        assert!(s.validate().is_err());
    }
}

#[test]
fn source_regions_round_outwards_and_cannot_be_keyed_away() {
    let mut s = scene();
    s.layers[0].masks.push(AREA);
    s.layers[0].landscape.effects = Effects {
        key: Some(Key::default()),
        brightness: 100,
        ..Default::default()
    };
    let mut mixer = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    let image = Arc::new(RgbaImage::from_pixel(320, 180, Rgba([0, 255, 0, 0])));
    let frames = Frames::from([(1, image.clone())]);
    let mut pixels = vec![0; 320 * 180 * 4];
    mixer.render_frames(0, &mut pixels, &frames);
    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let x = i % 320;
        let y = i / 320;
        // Request [48,144) x [36,108), then include a one-pixel guard.
        let covered = (47..145).contains(&x) && (35..109).contains(&y);
        assert_eq!(
            *pixel,
            if covered {
                [0, 0, 0, 255]
            } else {
                [10, 30, 80, 255]
            }
        );
    }
    assert_eq!(image.get_pixel(70, 70).0, [0, 255, 0, 0]);
    mixer.render_frames(1920, &mut pixels, &Frames::new());
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [45, 52, 63, 255])
    );
    assert!(mixer.mask_view(1).is_none());
    assert!(
        s.capture_guard(&[Canvas::Landscape], &Frames::new())
            .is_some()
    );
}

#[test]
fn canvas_selection_maps_through_both_axes_and_letterboxing() {
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        for turn in [
            Rotation::Original,
            Rotation::Right,
            Rotation::Half,
            Rotation::Left,
        ] {
            for flags in 0..8 {
                let mut s = scene();
                let l = &mut s.layers[0];
                if let Input::Capture { stretch, .. } = &mut l.input {
                    *stretch = flags & 4 != 0;
                }
                let view = l.layout_mut(canvas);
                view.crop = Rect {
                    x: 80,
                    y: 100,
                    w: 770,
                    h: 820,
                };
                view.bounds = Rect {
                    x: 100,
                    y: 150,
                    w: 800,
                    h: 700,
                };
                view.effects = Effects {
                    rotation: turn,
                    mirror: flags & 1 != 0,
                    flip: flags & 2 != 0,
                    ..Default::default()
                };
                let mut first = Compositor::prepare(&s, canvas, true).unwrap();
                let [w, h] = first.size();
                let mut out = vec![0; w * h * 4];
                let frame = Arc::new(RgbaImage::from_pixel(321, 197, Rgba([215, 20, 58, 255])));
                let frames = Frames::from([(1, frame)]);
                first.render_frames(0, &mut out, &frames);
                let map = first.mask_view(1).unwrap();
                assert!(map.selection([0, 0, map.left, map.top]).is_none());
                let x = map.left + map.width / 5;
                let y = map.top + map.height / 7;
                let right = x + map.width / 3;
                let bottom = y + map.height / 4;
                let region = map.selection([x, y, right, bottom]).unwrap();
                assert!(region.valid());
                s.layers[0].masks.push(region);
                let mut checked = Compositor::prepare(&s, canvas, true).unwrap();
                checked.render_frames(0, &mut out, &frames);
                for yy in y..bottom {
                    for xx in x..right {
                        assert_eq!(
                            out[(yy * w + xx) * 4],
                            0,
                            "{canvas:?} {turn:?} {flags} {xx}/{yy}"
                        );
                    }
                }
                assert_eq!(
                    out[((map.top + map.height * 3 / 4) * w + map.left + map.width * 3 / 4) * 4],
                    215
                );
            }
        }
    }
}

#[test]
fn a_resized_moving_capture_never_copies_the_hidden_pixels_or_changes_the_frame() {
    let mut s = scene();
    let l = &mut s.layers[0];
    l.masks.push(AREA);
    l.motion.landscape = Some(Box::new(Track {
        repeat: Repeat::PingPong,
        start_opacity: 100,
        keys: vec![Pose {
            at_ms: 800,
            bounds: Rect {
                x: 300,
                y: 400,
                w: 600,
                h: 360,
            },
            opacity: 85,
            interpolation: Interpolation::Smooth,
        }],
    }));
    let mut mixer = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    for (n, (w, h)) in [(100, 100), (440, 173), (85, 39), (721, 911), (819, 50)]
        .into_iter()
        .enumerate()
    {
        let frame = Arc::new(RgbaImage::from_fn(w, h, |x, y| {
            if (150..450).contains(&(x * 1000 / w)) && (200..600).contains(&(y * 1000 / h)) {
                Rgba([250, 0, 0, 255])
            } else {
                Rgba([0, 240, 0, 255])
            }
        }));
        let before = frame.clone();
        mixer.render_frames(n as u64 * 12_800, &mut out, &Frames::from([(1, frame)]));
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[0] <= 10));
        assert!(out.as_chunks::<4>().0.iter().any(|p| p[1] > 120));
        assert_eq!(before.get_pixel(w / 4, h / 3).0, [250, 0, 0, 255]);
    }
}

#[test]
fn source_union_respects_binding_and_identity_but_ignores_camera_settings_and_trim() {
    let mut s = Scene::new(1, "Cameras".into());
    for (i, name) in ["first", "first", "other"].into_iter().enumerate() {
        s.add(Input::Capture {
            source: Kind::Camera,
            target: Some(Target::Camera {
                group: name.into(),
                stream: "front".into(),
                max_width: if i == 0 { 640 } else { 1280 },
                fps: 25,
            }),
            standby_on_loss: false,
            stretch: true,
        })
        .unwrap();
    }
    s.layers[0].masks.push(AREA);
    assert_eq!(s.masks_for(&s.layers[1]), [AREA]);
    assert!(s.masks_for(&s.layers[2]).is_empty());
    let bytes = serde_json::to_vec(&s).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("front"));
    let mut imported: Scene = serde_json::from_slice(&bytes).unwrap();
    assert!(imported.masks_for(&imported.layers[1]).is_empty());
    imported.bind(s.bindings()).unwrap();
    assert_eq!(imported.masks_for(&imported.layers[1]), [AREA]);
    imported.layers[0].landscape.visible = false;
    imported.layers[0].portrait.visible = false;
    assert!(imported.masks_for(&imported.layers[1]).is_empty());
    for n in 0..2 {
        let mut clip = Clip::new(MediaFile {
            digest: "c".repeat(64),
            format: Format::Mp4,
        });
        clip.trim.start_ms = n * 100;
        s.add(Input::Media { clip }).unwrap();
    }
    s.layers[3].masks.push(AREA);
    assert_eq!(s.masks_for(&s.layers[4]), [AREA]);
    assert_eq!(s.mask_count(), 2);
}

#[test]
fn highest_bit_of_the_full_scene_union_is_effective_without_aliasing() {
    let mut s = Scene::new(1, "Dense".into());
    for n in 0..crate::scene::MAX_LAYERS {
        let clip = Clip::new(MediaFile {
            digest: "f".repeat(64),
            format: Format::Mp4,
        });
        let id = s.add(Input::Media { clip }).unwrap();
        let l = s.layers.last_mut().unwrap();
        l.landscape.visible = id == 1;
        for k in 0..MAX_MASKS {
            l.masks.push(Rect {
                x: (n * 70) as u16,
                y: (k * 100) as u16,
                w: 30,
                h: 30,
            });
        }
    }
    let mut mixer = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    let mut pixels = vec![0; 320 * 180 * 4];
    let source = Arc::new(RgbaImage::from_pixel(320, 180, Rgba([200, 200, 200, 255])));
    mixer.render_frames(0, &mut pixels, &Frames::from([(1, source)]));
    assert_eq!(pixels[(128 * 320 + 250) * 4], 0);
    assert_eq!(pixels[(140 * 320 + 250) * 4], 200);
}
