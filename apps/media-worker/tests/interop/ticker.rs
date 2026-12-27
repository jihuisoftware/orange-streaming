//! Compare glyph displacement to packet time without using the renderer
//! or reading font metrics. The font's left and right bearings are constant.
use super::*;
use orange_program::{
    scene::{
        Rect,
        ticker::{Direction, Ticker},
    },
    video::Rate,
};

fn scene() -> Scene {
    let mut s = Scene::new(2, "Announcements".into());
    s.background = [0; 3];
    for repeat in [false, true] {
        s.add(Input::Text {
            text: "播".into(),
            size: 56,
            rgb: [255; 3],
        })
        .unwrap();
        let l = s.layers.last_mut().unwrap();
        l.ticker = Some(Ticker {
            direction: if repeat {
                Direction::Right
            } else {
                Direction::Left
            },
            speed: 240,
            gap: 390,
            from_edge: true,
            repeat,
            background: (!repeat).then_some([60; 3]),
        });
        let y = if repeat { 500 } else { 250 };
        l.landscape.bounds = Rect {
            x: 100,
            y,
            w: 250,
            h: 100,
        };
        l.portrait.bounds = Rect {
            x: 100,
            y,
            w: 500,
            h: 60,
        };
    }
    s
}

fn measure(file: &Path, portrait: bool, origin: u64, times: [u64; 3], rate: Rate) -> Value {
    let [start, exit, again] = times.map(|sample| sample as f64 / 48.);
    let (x, y, width) = if portrait {
        (72, 320, 360)
    } else {
        (128, 180, 320)
    };
    let (w, h) = (width + 16, y + 96);
    let packets = packets(file, "v");
    let crop = format!("crop={w}:{h}:{}:{}", x - 8, y - 8);
    let data = decode(
        file,
        &[
            "-an",
            "-vf",
            &crop,
            "-pix_fmt",
            "gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(packets.len() * w * h, data.len());
    let mut counts = [0usize; 5];
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut previous = None;
    for (packet, frame) in packets.iter().zip(data.chunks_exact(w * h)) {
        let ms = seconds(packet) * 1000. + origin as f64;
        if let Some(prev) = previous {
            let delta: f64 = ms - prev;
            assert!(
                (delta - 1000. / f64::from(rate.fps())).abs() <= 1.1,
                "packet cadence {delta}"
            );
        }
        previous = Some(ms);
        if ms < start - 2. || (exit + 402. ..again - 2.).contains(&ms) {
            assert!(*frame.iter().max().unwrap() < 15, "stale glyph at {ms}");
            counts[0] += 1;
            continue;
        }
        let second = ms >= again - 2.;
        let age = ms - if second { again } else { start };
        let top = &frame[..96 * w];
        let bottom = &frame[y * w..];
        if !second && age >= 1900. {
            assert!(
                *top.iter().max().unwrap() < 15,
                "single pass did not clear at {age}"
            );
        }
        let looping = !second && (2350. ..2900.).contains(&age);
        if !(200. ..1250.).contains(&age) && !looping {
            continue;
        }
        let stage = if looping {
            4
        } else if second {
            3
        } else if age < 400. {
            1
        } else {
            2
        };
        counts[stage] += 1;
        let threshold = if stage == 1 { 105 } else { 165 };
        let mut edge = |strip: &[u8], left: bool, index: usize| {
            let mut extent = None;
            for (pos, luma) in strip.iter().enumerate() {
                if *luma <= threshold {
                    continue;
                }
                let col = pos % w;
                assert!(
                    (8..8 + width).contains(&col),
                    "ticker escaped crop at {age}"
                );
                let px = if left { width + 7 - col } else { col - 8 };
                extent = Some(extent.unwrap_or(0).max(px));
            }
            let px = extent.unwrap_or_else(|| panic!("missing glyph {index} at {age}ms"));
            let offset = age * 0.24 - px as f64;
            low[index] = low[index].min(offset);
            high[index] = high[index].max(offset);
        };
        if !looping {
            edge(top, true, 0);
            if age >= 420. {
                assert!((50..=70).contains(&top[24 * w + 10]));
            }
        }
        edge(bottom, false, if looping { 2 } else { 1 });
    }
    let spread: [f64; 3] = std::array::from_fn(|i| high[i] - low[i]);
    assert!(
        counts
            .iter()
            .zip([10, 4, 18, 12, 11])
            .all(|(n, min)| *n >= min),
        "{counts:?}"
    );
    assert!(
        spread.iter().all(|d| *d <= 4.),
        "displacement error {low:?}..{high:?}"
    );
    assert!(low[..2].iter().all(|n| (0. ..24.).contains(n)), "{low:?}");
    let loop_px = low[2] - low[1];
    assert!((425. ..465.).contains(&loop_px), "period {loop_px}");
    json!({"portrait":portrait,"frames":packets.len(),"counts":counts,"displacement_spread_px":spread,"repeat_distance_px":loop_px,"single_pass_cleared":true})
}

#[test]
#[ignore = "packaged worker, two loopback destinations and FFmpeg"]
fn ticker_travel_and_single_pass_visibility_follow_each_take() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = motion::trial(
            rate,
            scene(),
            3200,
            |l| l["ticker"]["speed"] = 180.into(),
            measure,
        );
        eprintln!("Ticker evidence {report}");
    }
}
