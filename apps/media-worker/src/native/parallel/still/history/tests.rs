use super::*;
use orange_program::{canvas::Canvas, signal::TestPattern, video::Rate};

#[test]
fn static_work_matches_every_byte_of_a_sweep_and_flash() {
    for canvas in [Canvas::Portrait, Canvas::Landscape] {
        let (w, h) = canvas.size();
        let mut pixels = vec![0; (w * h * 4) as usize];
        let source = TestPattern::default();
        for rate in [Rate::Fps25, Rate::Fps30] {
            let mut history = History::default();
            let count = rate.fps() as usize;
            for i in 0..count {
                source.paint(canvas, (i * rate.samples()) as u64, &mut pixels);
                assert!(history.record(&pixels), "{canvas:?} {rate:?} frame {i}");
            }
            let kept: usize = history.updates.iter().map(Vec::len).sum();
            assert!(kept > 0 && kept * BLOCK <= pixels.len());
            assert_eq!(history.left + kept, pixels.len() / BLOCK);
            for i in count..3 * count {
                source.paint(canvas, (i * rate.samples()) as u64, &mut pixels);
                assert!(history.matches(i % count, &pixels));
            }
            source.paint(canvas, 0, &mut pixels);
            *pixels.last_mut().unwrap() ^= 1;
            assert!(!history.matches(0, &pixels));
            println!(
                "Loop comparison {}",
                serde_json::json!({"width":w,"height":h,"fps":count,
                "image_bytes":pixels.len(),"patch_bytes":kept*BLOCK,"matches":count*2})
            );
        }
    }
}

#[test]
fn static_work_wraps_sparse_edits_and_rejects_an_unexpected_alpha() {
    let mut history = History::default();
    let mut pixels = vec![0; BLOCK * 200];
    let mut images = Vec::new();
    for i in 0..30 {
        pixels[3] = i;
        pixels[191 * BLOCK + 2] = i % 3;
        pixels[63 * BLOCK + 1] = u8::from(i > 15);
        assert!(history.record(&pixels));
        images.push(pixels.clone());
    }
    assert_eq!(history.updates[0].len(), 3);
    for _ in 0..4 {
        for (i, image) in images.iter().enumerate() {
            assert!(history.matches(i, image));
        }
    }
    let mut different = images[0].clone();
    different[BLOCK * 150 + 3] = 1;
    assert!(!history.matches(0, &different));
}

#[test]
fn static_work_refuses_dense_changes_or_an_exhausted_delta_budget() {
    let mut h = History::default();
    assert!(!h.record(&[]));
    let mut pixels = vec![0; BLOCK * 20];
    assert!(h.record(&pixels));
    assert!(!h.record(&pixels[..BLOCK * 19]));
    pixels.fill(1);
    assert!(!h.record(&pixels));
    let mut h = History::default();
    assert!(h.record(&pixels));
    for i in 0..19 {
        pixels[0] = i + 2;
        assert!(h.record(&pixels));
    }
    assert_eq!(h.left, 0);
    pixels[0] = 0;
    assert!(!h.record(&pixels));
}
