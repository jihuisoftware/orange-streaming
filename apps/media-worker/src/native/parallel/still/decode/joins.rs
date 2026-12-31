//! Exercise the prepared lane directly on both native platforms. The
//! subscriber decoder receives no payload preceding its first verified IDR.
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
#[ignore = "packaged native encoder and independent FFmpeg decoder"]
fn static_work_decodes_prepared_motion_for_midcycle_subscribers() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let n = u64::from(rate.fps());
        let step = rate.samples() as u64;
        let profile = Profile {
            rate,
            ..Default::default()
        };
        let mut scene = Scene::new(1, "Moving background".into());
        scene.add(Input::Pattern).unwrap();
        let mut air = OnAir::new(Prepared::with_profile(scene, None, &profile).unwrap());
        let mut lane = concurrent(rate);
        let canvas = Canvas::Landscape;
        let mut pixels = vec![0; 1280 * 720 * 4];
        prime(
            &mut air,
            &mut [Target::new(canvas, false, &mut lane, &mut pixels)],
            Duration::from_millis(1500),
            || false,
        );
        let opening = serde_json::to_value(&lane.timing).unwrap();
        assert_eq!(opening["opening"]["ready"], true, "{opening}");
        assert_eq!(opening["opening"]["join_frame"], n / 2);
        let mut all = Vec::new();
        let mut joined = [Vec::new(), Vec::new()];
        for out in [&mut all].into_iter().chain(joined.iter_mut()) {
            append(lane.header.clone(), 0, out);
        }
        let requests = [1, n / 2 + 1];
        let mut starts = [None, None];
        let cut = 2 * n + 4;
        let end = 3 * n;
        for i in 0..end {
            let at = i * step;
            if i < cut {
                air.paint(canvas, at, &mut pixels);
            } else {
                pixels.as_chunks_mut::<4>().0.fill([20, 35, 215, 255]);
            }
            if requests.contains(&i) || i == cut - 1 {
                lane.request_join();
            }
            lane.begin(at, &mut pixels).unwrap();
            assert_eq!(lane.local.is_some(), i < cut, "frame {i}");
            let until = Instant::now()
                + if i < cut {
                    Duration::ZERO
                } else {
                    Duration::from_secs(3)
                };
            let packets = lane.finish(at, &mut pixels, until).unwrap();
            let [msg @ Message::Video(_, data)] = packets.as_slice() else {
                panic!("invalid access unit")
            };
            let idr = data[0] == 0x17;
            if i < cut {
                assert_eq!(idr, i % n == 0 || i % n == n / 2);
            }
            if i == cut {
                assert!(idr);
            }
            append(msg.clone(), (at / 48) as u32, &mut all);
            for j in 0..2 {
                if i >= requests[j] && (idr || starts[j].is_some()) {
                    starts[j].get_or_insert(i);
                    append(msg.clone(), (at / 48) as u32, &mut joined[j]);
                }
            }
        }
        assert_eq!(starts, [Some(n / 2), Some(n)]);
        assert_eq!(lane.timing.deferred_joins, 3);
        assert_eq!(lane.timing.reused, cut);
        assert_eq!(lane.timing.late, 0);
        let scale = "scale=320:180:flags=area";
        let decoded = decode_rgb(all, scale);
        let stride = 320 * 180 * 3;
        assert_eq!(decoded.len(), end as usize * stride);
        for (i, picture) in decoded.chunks_exact(stride).enumerate() {
            let pixels = picture.as_chunks::<3>().0;
            if i as u64 >= cut {
                assert!(
                    pixels
                        .iter()
                        .all(|[r, g, b]| *r < 80 && *g < 85 && *b > 150)
                );
            } else {
                let marker = pixels[146 * 320..147 * 320]
                    .iter()
                    .position(|[r, g, b]| *r > 160 && *g > 50 && *b < 65)
                    .unwrap();
                assert!(marker.abs_diff((i as u64 % n * 320 / n) as usize) <= 1);
            }
        }
        for (payload, first) in joined.into_iter().zip(starts) {
            let rgb = decode_rgb(payload, scale);
            assert!(
                rgb == decoded[first.unwrap() as usize * stride..],
                "joined picture mismatch"
            );
        }
        println!(
            "Prepared join evidence {}",
            serde_json::json!({
                "fps":n,"requested":requests,"first_idr":starts,"frames":end,"zero_wait_frames":cut,
                "max_join_samples":(n-n/2-1)*step,"late":lane.timing.late,"matched_suffixes":2,
                "fresh_cover":cut,"opening":opening["opening"]
            })
        );
    }
}
