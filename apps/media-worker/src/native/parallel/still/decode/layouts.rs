//! One live animation, a static portrait and a clean landscape. Decode
//! every access unit on each path, including the first real programme frame.
use super::*;
use crate::{
    native::parallel::warm::{Target, prime},
    scenes::{OnAir, Prepared},
};
use orange_program::{
    canvas::Canvas,
    scene::{
        Input, Rect, Scene,
        motion::{Interpolation, Key, Repeat, Track},
    },
};
use std::time::{Duration, Instant};

#[test]
#[ignore = "three native encoders and local FFmpeg"]
fn static_work_decodes_independent_openings_beside_live_motion() {
    run::<1920>(Rate::Fps25);
    run::<1600>(Rate::Fps30);
}

fn run<const N: usize>(rate: Rate) {
    let profile = Profile {
        rate,
        ..Default::default()
    };
    let mut scene = Scene::new(1, "Motion".into());
    scene.background = [22, 210, 34];
    scene.add(Input::Solid { rgb: [215, 22, 16] }).unwrap();
    let layer = &mut scene.layers[0];
    layer.overlay = true;
    layer.landscape.bounds = Rect {
        w: 500,
        ..Rect::FULL
    };
    layer.motion.landscape = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::Once,
        keys: vec![Key {
            at_ms: 1000,
            bounds: Rect {
                x: 500,
                w: 500,
                ..Rect::FULL
            },
            opacity: 100,
            interpolation: Interpolation::Linear,
        }],
    }));
    let make = || OnAir::new(Prepared::with_profile(scene.clone(), None, &profile).unwrap());
    let mut air = make();
    let mut cold = make();
    let canvases = [Canvas::Landscape, Canvas::Portrait, Canvas::Landscape];
    let mut lanes = canvases.map(|canvas| for_canvas(rate, canvas));
    let mut buffers = canvases.map(|_| vec![0u8; 1280 * 720 * 4]);
    let mut reference = vec![0; 1280 * 720 * 4];
    let mut avc = canvases.map(|_| Vec::new());
    let targets = lanes
        .iter_mut()
        .zip(&mut buffers)
        .enumerate()
        .map(|(i, (lane, buffer))| Target::new(canvases[i], i == 2, lane, buffer));
    prime(
        &mut air,
        &mut targets.collect::<Vec<_>>(),
        Duration::from_millis(1500),
        || false,
    );
    let reports = lanes
        .each_ref()
        .map(|lane| serde_json::to_value(&lane.timing).unwrap());
    let n = u64::from(rate.fps());
    for i in 0..3 {
        assert_eq!(reports[i]["replies"], 0);
        if i == 0 {
            assert!(reports[i]["opening"].is_null());
        } else {
            assert_eq!(reports[i]["opening"]["ready"], true, "{reports:?}");
            assert_eq!(reports[i]["opening"]["renders"], 1);
            assert_eq!(reports[i]["opening"]["frames"], n);
        }
        append(lanes[i].header.clone(), 0, &mut avc[i]);
    }
    let end = n + 5;
    for i in 0..end {
        let sample = i * N as u64;
        for programme in [&mut air, &mut cold] {
            programme.advance(None, sample, &mut [[0; N]; 3], 0);
        }
        for j in 0..3 {
            let canvas = canvases[j];
            air.paint(canvas, sample, &mut buffers[j]);
            cold.paint(canvas, sample, &mut reference);
            if j == 2 {
                air.paint_clean(canvas, sample, &mut buffers[j]);
                cold.paint_clean(canvas, sample, &mut reference);
            }
            assert!(
                reference == buffers[j],
                "opening changed the live renderer at frame {i} on {j}"
            );
            lanes[j].begin(sample, &mut buffers[j]).unwrap();
            let local = lanes[j].local.is_some();
            assert_eq!(local, j != 0, "frame {i}, lane {j}");
            let until = Instant::now()
                + if local {
                    Duration::ZERO
                } else {
                    Duration::from_secs(3)
                };
            let result = lanes[j].finish(sample, &mut buffers[j], until).unwrap();
            let [msg] = result.as_slice() else {
                panic!("unexpected packet count")
            };
            append(msg.clone(), (sample / 48) as u32, &mut avc[j]);
        }
    }
    for (j, bytes) in avc.into_iter().enumerate() {
        let rgb = decode_rgb(bytes, "scale=160:90:flags=area");
        let (frames, tail) = rgb.as_chunks::<{ 160 * 90 * 3 }>();
        assert!(tail.is_empty());
        assert_eq!(frames.len(), end as usize);
        for (i, frame) in frames.iter().enumerate() {
            let pixels = frame.as_chunks::<3>().0;
            let left = (i * 80 / n as usize).min(80);
            for (x, &[r, g, b]) in pixels[45 * 160..46 * 160].iter().enumerate() {
                if j == 0 && (x.abs_diff(left) < 2 || x.abs_diff(left + 80) < 2) {
                    continue;
                }
                let red = j == 1 || (j == 0 && (left..left + 80).contains(&x));
                assert!(
                    if red {
                        r > 150 && g < 90 && b < 90
                    } else {
                        g > 150 && r < 90 && b < 90
                    },
                    "frame {i}, lane {j}, x {x}, rgb {r} {g} {b}"
                );
            }
        }
    }
    println!(
        "Layout AVC evidence {}",
        serde_json::json!({"fps":n,"frames_per_lane":end,
        "eligible":2,"lanes":3,"opening":reports[1]["opening"],"clean":reports[2]["opening"],
        "live_reused":lanes[0].timing.reused,"portrait_reused":lanes[1].timing.reused,
        "clean_reused":lanes[2].timing.reused,"matched_cold":true,"first_sample":0})
    );
}
