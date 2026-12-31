//! Decode the very first programme GOP after preparation. The public and
//! clean encoders have different pictures and must never share a packet.
use super::*;
use crate::{
    native::parallel::warm::{Target, prime},
    scenes::{OnAir, Prepared},
};
use orange_program::{
    canvas::Canvas,
    scene::{Input, Scene},
};
use std::time::{Duration, Instant};

#[test]
#[ignore = "two native codecs and local FFmpeg"]
fn static_work_decodes_first_sample_distinct_outputs_and_cover() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let profile = Profile {
            rate,
            ..Default::default()
        };
        let mut scene = Scene::new(1, "Opening".into());
        scene.add(Input::Pattern).unwrap();
        scene.add(Input::Solid { rgb: [210, 25, 30] }).unwrap();
        scene.layers[1].overlay = true;
        let make = || OnAir::new(Prepared::with_profile(scene.clone(), None, &profile).unwrap());
        let mut air = make();
        let mut reference = make();
        let canvas = Canvas::Landscape;
        let n = u64::from(rate.fps());
        let step = rate.samples() as u64;
        let mut lanes = [concurrent(rate), concurrent(rate)];
        let mut buffers = [0, 1].map(|_| vec![0; 1280 * 720 * 4]);
        let mut avc = [Vec::new(), Vec::new()];
        let targets = lanes
            .iter_mut()
            .zip(&mut buffers)
            .enumerate()
            .map(|(i, (lane, buffer))| Target::new(canvas, i == 1, lane, buffer));
        prime(
            &mut air,
            &mut targets.collect::<Vec<_>>(),
            Duration::from_millis(1500),
            || false,
        );
        let reports = lanes
            .each_ref()
            .map(|lane| serde_json::to_value(&lane.timing).unwrap());
        for i in 0..2 {
            assert_eq!(reports[i]["opening"]["ready"], true, "{reports:?}");
            assert_eq!(reports[i]["opening"]["frames"], n);
            assert_eq!(reports[i]["replies"], 0);
            append(lanes[i].header.clone(), 0, &mut avc[i]);
            lanes[i].request_join();
        }
        let cut = n + 5;
        let end = 2 * n;
        let mut check = vec![0; 1280 * 720 * 4];
        for i in 0..end {
            let at = i * step;
            if i < cut {
                air.paint(canvas, at, &mut buffers[0]);
                air.paint_clean(canvas, at, &mut buffers[1]);
                reference.paint(canvas, at, &mut check);
                assert!(check == buffers[0]);
                reference.paint_clean(canvas, at, &mut check);
                assert!(check == buffers[1]);
            } else {
                for b in &mut buffers {
                    b.as_chunks_mut::<4>().0.fill([20, 30, 215, 255]);
                }
            }
            for (lane, pixels) in lanes.iter_mut().zip(&mut buffers) {
                lane.begin(at, pixels).unwrap();
                assert_eq!(lane.local.is_some(), i < cut, "cache at {i}");
            }
            for j in 0..2 {
                let until = Instant::now()
                    + if i < cut {
                        Duration::ZERO
                    } else {
                        Duration::from_secs(3)
                    };
                let frames = lanes[j].finish(at, &mut buffers[j], until).unwrap();
                let [msg] = frames.as_slice() else {
                    panic!("frame {i}")
                };
                if i.is_multiple_of(n) || i == cut {
                    assert!(matches!(msg,Message::Video(_,p) if p[0]==0x17));
                }
                append(msg.clone(), (at / 48) as u32, &mut avc[j]);
            }
        }
        for (j, bytes) in avc.into_iter().enumerate() {
            let rgb = decode_rgb(bytes, "scale=320:180:flags=area");
            let (frames, remaining) = rgb.as_chunks::<{ 320 * 180 * 3 }>();
            assert!(remaining.is_empty());
            assert_eq!(frames.len() as u64, end);
            for (i, frame) in frames.iter().enumerate() {
                let pixels = frame.as_chunks::<3>().0;
                let i = i as u64;
                if i >= cut {
                    assert!(
                        pixels
                            .iter()
                            .all(|[r, g, b]| *r < 75 && *g < 85 && *b > 160),
                        "cover {i}"
                    );
                } else if j == 0 {
                    assert!(
                        pixels
                            .iter()
                            .all(|[r, g, b]| *r > 150 && *g < 90 && *b < 90),
                        "public {i}"
                    );
                } else {
                    let position = pixels[146 * 320..147 * 320]
                        .iter()
                        .position(|[r, g, b]| *r > 160 && *g > 50 && *b < 65)
                        .expect("missing moving marker");
                    assert!(position.abs_diff(((i % n) * 320 / n) as usize) <= 1);
                    let bright = pixels[170 * 320][0];
                    assert!(if i % n * step < 1920 {
                        bright > 170
                    } else {
                        bright < 70
                    });
                }
            }
            assert_eq!(lanes[j].timing.replies, end);
            assert_eq!(lanes[j].timing.reused, cut);
        }
        println!(
            "Opening AVC evidence {}",
            serde_json::json!({"fps":n,"preparation":reports[0]["opening"],
            "decoded_per_output":end,"reused_per_output":cut,"cover_frame":cut,"first_sample":0,
            "outputs":2,"independent_clean":true,"fresh_idr":true,"zero_wait_hits":true})
        );
    }
}
