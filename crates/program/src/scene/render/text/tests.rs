use super::*;
use crate::scene::{
    Rect, Scene,
    motion::{Interpolation, Key, Repeat, Track},
    ticker::Ticker,
};

fn source() -> Scene {
    let mut s = Scene::new(10, "Opening".into());
    s.background = [0; 3];
    s.add(Input::Text {
        text: "Original".into(),
        size: 60,
        rgb: [255; 3],
    })
    .unwrap();
    let l = &mut s.layers[0];
    l.landscape.bounds = Rect {
        x: 200,
        y: 100,
        w: 500,
        h: 130,
    };
    l.portrait.bounds = Rect {
        x: 0,
        y: 500,
        w: 500,
        h: 100,
    };
    l.landscape.effects.border = 32;
    l.portrait.effects.border = 52;
    s
}
fn draw(c: &mut Compositor, time: u64) -> Vec<u8> {
    let [w, h] = c.size();
    let mut pixels = vec![0; w * h * 4];
    c.render(time, &mut pixels);
    pixels
}

#[test]
fn live_text_static_update_invalidates_cache_and_rejects_partial_pairs() {
    let mut s = source();
    let mut a = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    let mut b = Compositor::prepare(&s, Canvas::Portrait, true).unwrap();
    let baseline = draw(&mut a, 0);
    let replacement = || PreparedText::new(&s.layers[0], Some("新标题"), Resolution::P720).unwrap();
    let mut wrong = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    assert!(replacement().apply(&mut a, &mut wrong, 0).is_err());
    assert!(draw(&mut a, 48000) == baseline);
    replacement().apply(&mut a, &mut b, 48000).unwrap();
    let after = draw(&mut a, 48000);
    assert!(after != baseline);
    assert!(draw(&mut a, 96000) == after);
    PreparedText::new(&s.layers[0], None, Resolution::P720)
        .unwrap()
        .apply(&mut a, &mut b, 96000)
        .unwrap();
    for mixer in [&mut a, &mut b] {
        assert!(
            draw(mixer, 96000)
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 0, 255])
        );
    }
    s.layers[0].portrait.visible = false;
    let mut b = Compositor::prepare(&s, Canvas::Portrait, true).unwrap();
    PreparedText::new(&s.layers[0], Some("Original"), Resolution::P720)
        .unwrap()
        .apply(&mut a, &mut b, 96000)
        .unwrap();
    assert!(draw(&mut a, 96000) == baseline);
    assert!(
        draw(&mut b, 96000)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0, 0, 0, 255])
    );
}

#[test]
fn live_text_single_pass_restarts_without_resetting_the_layer_track() {
    let mut scene = source();
    let layer = &mut scene.layers[0];
    layer.ticker = Some(Ticker {
        repeat: false,
        from_edge: true,
        speed: 240,
        ..Default::default()
    });
    let key = Rect {
        x: 50,
        y: 700,
        w: 500,
        h: 130,
    };
    layer.motion.landscape = Some(Box::new(Track {
        start_opacity: 0,
        repeat: Repeat::Once,
        keys: vec![Key {
            bounds: key,
            at_ms: 800,
            opacity: 100,
            interpolation: Interpolation::Linear,
        }],
    }));
    let mut a = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut b = Compositor::prepare(&scene, Canvas::Portrait, true).unwrap();
    let late = 48_000 * 60;
    assert_eq!(a.finished_tickers(late).next(), Some(1));
    let _ = draw(&mut a, late);
    PreparedText::new(&scene.layers[0], Some("直播"), Resolution::P720)
        .unwrap()
        .apply(&mut a, &mut b, late)
        .unwrap();
    let mut reference = scene.clone();
    reference.layers[0].motion = Default::default();
    reference.layers[0].landscape.bounds = key;
    if let Input::Text { text, .. } = &mut reference.layers[0].input {
        *text = "直播".into();
    }
    let mut r = Compositor::prepare(&reference, Canvas::Landscape, true).unwrap();
    for step in [0, 4800, 42000, 96000, 240000] {
        assert!(draw(&mut a, late + step) == draw(&mut r, step));
    }
    // The selected system font determines the width of the replacement.
    // Verify the millisecond boundary on both layouts without assuming
    // that two glyphs leave a 360-pixel viewport in exactly two seconds.
    let pass = |canvas| {
        let layer = &scene.layers[0];
        let Input::Text { size, .. } = layer.input else {
            unreachable!()
        };
        let ms = layer
            .ticker
            .unwrap()
            .first_pass_ms(
                "直播",
                size,
                canvas,
                layer.layout(canvas).bounds,
                Resolution::P720,
            )
            .unwrap();
        u64::from(ms) * 48
    };
    let wide = pass(Canvas::Landscape);
    let tall = pass(Canvas::Portrait);
    assert!(tall < wide);
    assert_eq!(a.finished_tickers(late + tall).next(), None);
    for (mixer, elapsed) in [(&a, wide), (&b, tall)] {
        assert_eq!(mixer.finished_tickers(late + elapsed - 48).next(), None);
        assert_eq!(mixer.finished_tickers(late + elapsed).next(), Some(1));
    }
}
