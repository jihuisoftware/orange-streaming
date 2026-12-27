use super::*;
use crate::scene::{Input, Scene};

fn metrics(lead: u32) -> Metrics {
    Metrics {
        em: 12.,
        padding: 0.,
        width: 3,
        height: 14,
        lead,
        period: 5,
        edge: 720,
    }
}

#[test]
fn ticker_columns_respect_entry_gap_and_reading_order() {
    let mut t = Ticker {
        from_edge: true,
        ..Default::default()
    };
    let m = metrics(6);
    let row = |style: Ticker, phase| -> String {
        (0..6)
            .map(|x| {
                style
                    .column(&m, phase, 6, x)
                    .map_or('.', |i| ['A', 'B', 'C'][i as usize])
            })
            .collect()
    };
    assert_eq!(row(t, 0), "......");
    assert_eq!(row(t, 2), "....AB");
    assert_eq!(row(t, 6), "ABC..A");
    assert_eq!(row(t, 7), "BC..AB");
    t.direction = Direction::Right;
    assert_eq!(row(t, 2), "BC....");
    assert_eq!(row(t, 6), "C..ABC");
    assert_eq!(row(t, 7), "BC..AB");
    t.repeat = false;
    assert_eq!(row(t, 6), "...ABC");
    assert_eq!(row(t, 8), ".....A");
    assert_eq!(row(t, 9), "......");
}

#[test]
fn ticker_phase_uses_absolute_samples_at_any_uptime() {
    let t = Ticker {
        speed: 101,
        ..Default::default()
    };
    let mut m = metrics(0);
    m.period = 739;
    for edge in [540, 720, 1080] {
        m.edge = edge;
        let after_day = 48_000u64 * 86400;
        let expected = (86_400u64 * 101 * u64::from(edge) / 720) % 739;
        assert_eq!(t.phase(&m, after_day), expected as u32);
        assert_eq!(t.phase(&m, after_day + 1), expected as u32);
        assert!(t.phase(&m, u64::MAX) < m.period);
    }
    m.edge = 720;
    assert_eq!(t.phase(&m, 475), 0);
    assert_eq!(t.phase(&m, 476), 1);
    let once = Ticker {
        repeat: false,
        speed: 100,
        ..t
    };
    assert_eq!(once.phase(&m, 1439), 2);
    assert_eq!(once.phase(&m, 1440), 3);
    assert_eq!(once.phase(&m, u64::MAX), 3);
}

#[test]
fn ticker_is_optional_and_only_valid_on_text() {
    let mut scene = Scene::new(1, "Title".into());
    scene
        .add(Input::Text {
            text: "Live".into(),
            rgb: [255; 3],
            size: 40,
        })
        .unwrap();
    let old = serde_json::to_string(&scene).unwrap();
    assert!(!old.contains("ticker"));
    assert_eq!(serde_json::from_str::<Scene>(&old).unwrap(), scene);
    for (speed, gap, valid) in [
        (20, 0, true),
        (480, 1440, true),
        (19, 0, false),
        (481, 0, false),
        (100, 1441, false),
    ] {
        scene.layers[0].ticker = Some(Ticker {
            speed,
            gap,
            ..Default::default()
        });
        assert_eq!(scene.validate().is_ok(), valid);
    }
    scene.layers[0].ticker = Some(Ticker::default());
    let mut doc = serde_json::to_value(&scene).unwrap();
    doc["layers"][0]["ticker"]["unknown"] = true.into();
    assert!(serde_json::from_value::<Scene>(doc).is_err());
    scene.layers[0].input = Input::Pattern;
    assert!(scene.validate().is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn ticker_transparent_viewport_moves_pixels_without_rerasterizing() {
    for resolution in Resolution::ALL {
        let edge = resolution.short_edge();
        for direction in [Direction::Left, Direction::Right] {
            let t = Ticker {
                direction,
                background: None,
                speed: 120,
                gap: 200,
                ..Default::default()
            };
            let (mut face, mut frame) =
                Face::prepare(t, "直播\nLIVE", 46, [255; 3], 360, 90, edge).unwrap();
            let (_, flat) = Face::prepare(t, "直播 LIVE", 46, [255; 3], 360, 90, edge).unwrap();
            assert_eq!(frame, flat);
            assert!(frame.pixels().any(|p| p.0[3] == 255));
            assert_eq!(frame.get_pixel(0, 0).0[3], 0);
            let ptr = frame.as_ptr();
            assert!(!face.update(1, &mut frame));
            assert!(face.update(24_000, &mut frame));
            let shift = 60 * edge / 720;
            for y in 0..90 {
                for x in 0..360 - shift {
                    let (a, b) = if direction == Direction::Left {
                        (x + shift, x)
                    } else {
                        (x, x + shift)
                    };
                    assert_eq!(frame.get_pixel(b, y), flat.get_pixel(a, y));
                }
            }
            assert_eq!(ptr, frame.as_ptr());
        }
    }
}
