use super::*;
use Canvas::{Landscape as Wide, Portrait as Tall};
fn add(canvas: Canvas, both: bool, rect: Rect) -> Change {
    Change::Add { canvas, both, rect }
}

#[test]
fn opening_masks_merge_preserves_existing_coverage_or_fails_atomically() {
    let mut current = Masks::default();
    let mut incoming = Masks::default();
    let left = Rect {
        w: 250,
        ..Rect::FULL
    };
    assert!(current.apply(add(Wide, false, left)));
    assert!(incoming.apply(add(Wide, true, left)));
    let merged = current.merged(&incoming).unwrap();
    assert_eq!(merged.rows(Wide), [left]);
    assert_eq!(merged.rows(Tall), [left]);
    assert!(merged.check_outputs(|c| c == Wide).is_err());
    assert!(merged.check_outputs(|_| true).is_ok());
    let mut full = Masks::default();
    for i in 0..LIMIT {
        assert!(full.apply(add(
            Tall,
            false,
            Rect {
                x: i as u16 * 40,
                w: 30,
                ..Rect::FULL
            }
        )));
    }
    let before = full.clone();
    assert!(full.merged(&incoming).is_err());
    assert_eq!(before, full);
    assert!(full.rows(Wide).is_empty());
    assert!(
        !serde_json::to_string(&super::super::Opening::default())
            .unwrap()
            .contains("masks")
    );
}

#[test]
fn output_mask_rectangle_covers_chroma_cells_on_both_canvases() {
    for resolution in Resolution::ALL {
        let mut masks = Masks::default();
        let rect = Rect {
            x: 123,
            y: 177,
            w: 254,
            h: 251,
        };
        assert!(masks.apply(add(Wide, true, rect)));
        for canvas in [Wide, Tall] {
            let (w, h) = resolution.size(canvas);
            let mut frame = [99u8, 72, 64, 8].repeat((w * h) as usize);
            masks.paint(canvas, resolution, &mut frame).unwrap();
            let left = (123 * w / 1000) & !1;
            let right = (377 * w).div_ceil(2000) * 2;
            let top = (177 * h / 1000) & !1;
            let bottom = (428 * h).div_ceil(2000) * 2;
            let pixels = frame.as_chunks::<4>().0;
            for (x, y, inside) in [
                (left, top, true),
                (right - 1, bottom - 1, true),
                (left - 1, top, false),
                (right, bottom - 1, false),
                (left, bottom, false),
                (right - 1, top - 1, false),
            ] {
                assert_eq!(
                    pixels[(y * w + x) as usize],
                    if inside {
                        [0, 0, 0, 255]
                    } else {
                        [99, 72, 64, 8]
                    }
                );
            }
            assert!(masks.paint(canvas, resolution, &mut frame[1..]).is_err());
        }
        assert!(masks.apply(Change::Remove { canvas: Wide, rect }));
        assert_eq!(masks.rows(Tall), [rect]);
        assert!(masks.rows(Wide).is_empty());
    }
}

#[test]
fn output_mask_rejects_duplicates_partial_updates_and_invalid_rectangles() {
    let mut masks = Masks::default();
    assert!(!add(Wide, true, Rect::FULL).supported(&[Wide]));
    assert!(!add(Tall, false, Rect::FULL).supported(&[Wide]));
    for rect in [
        Rect { x: 1, ..Rect::FULL },
        Rect {
            y: u16::MAX,
            ..Rect::FULL
        },
        Rect { w: 9, ..Rect::FULL },
        Rect { h: 0, ..Rect::FULL },
    ] {
        assert!(!masks.apply(add(Wide, true, rect)));
    }
    for i in 0..LIMIT {
        let rect = Rect {
            x: i as u16 * 20,
            w: 20,
            ..Rect::FULL
        };
        assert!(masks.apply(add(Tall, false, rect)));
        assert!(!masks.apply(add(Tall, false, rect)));
    }
    let before = masks.clone();
    assert!(!masks.apply(add(Wide, true, Rect::FULL)));
    assert_eq!(masks, before);
    assert!(!masks.apply(Change::Remove {
        canvas: Tall,
        rect: Rect::FULL
    }));
    assert_eq!(masks, before);
    assert!(masks.apply(add(Wide, false, Rect::FULL)));
    let mut pixels = vec![255; 540 * 960 * 4];
    masks.paint(Wide, Resolution::P540, &mut pixels).unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0, 0, 0, 255])
    );
}
