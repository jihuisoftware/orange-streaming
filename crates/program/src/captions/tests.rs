use super::*;
use crate::rundown::Rundown;

#[test]
fn caption_defaults_preserve_earlier_rundowns_and_freeze_the_selected_layout() {
    let mut legacy: Rundown = serde_json::from_str(r#"{"show_captions":true}"#).unwrap();
    let plain = serde_json::to_value(&legacy).unwrap();
    assert!(plain.get("caption_layout").is_none());
    assert_eq!(legacy.caption_layout.landscape, Style::default());
    legacy.caption_layout.portrait = Style {
        size: 52,
        lines: 2,
        alignment: Alignment::Right,
        theme: Theme::Paper,
        ..Default::default()
    };
    let mut on_air = legacy.clone();
    on_air.freeze(None);
    legacy.caption_layout.portrait = Style::default();
    assert_eq!(serde_json::to_value(&legacy).unwrap(), plain);
    let restored: Rundown = serde_json::from_slice(&serde_json::to_vec(&on_air).unwrap()).unwrap();
    assert_eq!(restored, on_air);
    assert_ne!(
        restored.caption_layout.portrait,
        legacy.caption_layout.portrait
    );
}

#[test]
fn caption_layout_rejects_unknown_controls_and_out_of_range_geometry() {
    for field in [
        "size",
        "lines",
        "left",
        "right",
        "bottom",
        "title_top",
        "title_size",
    ] {
        for value in [0, 255] {
            let mut raw = serde_json::json!({"caption_layout":{"landscape":{}}});
            raw["caption_layout"]["landscape"][field] = value.into();
            let s: Rundown = serde_json::from_value(raw).unwrap();
            assert!(s.validate(false).is_err());
            assert!(s.validate(true).is_err());
        }
    }
    for invalid in [
        r#"{"portrait":{"font_path":"bad"}}"#,
        r#"{"side":{}}"#,
        r#"{"landscape":{"alignment":"auto"}}"#,
    ] {
        assert!(serde_json::from_str::<Layout>(invalid).is_err());
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod raster {
    use super::*;
    use crate::scene::card::{Position, Spec};

    const BG: [u8; 4] = [61, 86, 109, 255];
    fn text() -> String {
        "这是播报字幕排版测试，欢迎光临直播间。".repeat(10)
    }

    #[test]
    fn live_changes_reflow_an_identical_phrase_at_the_current_cursor() {
        use crate::captions::live::View;
        let canvas = Canvas::Portrait;
        let resolution = Resolution::P720;
        let (w, h) = resolution.size(canvas);
        let blank = || BG.repeat((w * h) as usize);
        let mut overlay = Overlay::new(canvas, resolution, Style::default()).unwrap();
        let cue = Cue::new(&text(), "春季水杯", 72, 100);
        let mut first = blank();
        overlay.paint(&cue, &mut first, None);
        let mut view = View {
            speech: true,
            style: Style {
                size: 55,
                lines: 2,
                left: 25,
                bottom: 30,
                alignment: Alignment::Right,
                theme: Theme::Paper,
                ..Style::default()
            },
        };
        overlay.configure(view).unwrap();
        let mut revised = blank();
        overlay.paint(&cue, &mut revised, None);
        let mut reference = Overlay::new(canvas, resolution, view.style).unwrap();
        let mut expected = blank();
        reference.paint(&cue, &mut expected, None);
        assert!(first != revised && expected == revised);
        assert!(overlay.page().unwrap().0 > 1);
        assert_eq!(reference.page(), overlay.page());
        view.speech = false;
        overlay.configure(view).unwrap();
        let mut title = blank();
        overlay.paint(&cue, &mut title, None);
        assert_eq!(overlay.page(), None);
        let half = title.len() / 2;
        assert!(title[half..] == blank()[half..]);
        assert!(title[..half] != blank()[..half]);
        view.style.show_title = false;
        overlay.configure(view).unwrap();
        let mut empty = blank();
        overlay.paint(&cue, &mut empty, None);
        assert!(empty == blank());
        view.speech = true;
        overlay.configure(view).unwrap();
        let mut speech = blank();
        overlay.paint(&cue, &mut speech, None);
        assert!(speech[..half] == blank()[..half] && speech[half..] == expected[half..]);
        view.style.size = 0;
        assert!(overlay.configure(view).is_err());
        let mut unchanged = blank();
        overlay.paint(&cue, &mut unchanged, None);
        assert!(unchanged == speech);
    }

    #[test]
    fn caption_pages_follow_audio_and_rewind_cleanly_after_a_short_last_page() {
        let mut layout = Overlay::new(
            Canvas::Portrait,
            Resolution::P720,
            Style {
                lines: 2,
                theme: Theme::Yellow,
                ..Default::default()
            },
        )
        .unwrap();
        let mut frame = vec![BG; 720 * 1280];
        let speech = text();
        let mut cue = Cue::new(&speech, "商品段标题", 0, speech.chars().count());
        layout.paint(&cue, frame.as_flattened_mut(), None);
        let original = frame.clone();
        let total = layout.page().unwrap().1;
        assert!(total > 1);
        cue.position = layout.speech.ends[1] - 1;
        frame.fill(BG);
        layout.paint(&cue, frame.as_flattened_mut(), None);
        assert!(frame == original);
        cue.position += 1;
        layout.paint(&cue, frame.as_flattened_mut(), None);
        assert_eq!(layout.page(), Some((2, total)));
        cue.position = cue.total;
        layout.paint(&cue, frame.as_flattened_mut(), None);
        assert_eq!(layout.page(), Some((total, total)));
        cue.position = 0;
        frame.fill(BG);
        layout.paint(&cue, frame.as_flattened_mut(), None);
        assert!(frame == original);
        frame.fill(BG);
        layout.paint(&Cue::new("", "", 0, 0), frame.as_flattened_mut(), None);
        assert_eq!(layout.page(), None);
        assert!(frame.iter().all(|p| *p == BG));
    }

    #[test]
    fn caption_defaults_keep_the_original_title_and_speech_anchors() {
        for resolution in Resolution::ALL {
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                let (w, h) = resolution.size(canvas);
                let (w, h) = (w as usize, h as usize);
                let mut layout = Overlay::new(canvas, resolution, Style::default()).unwrap();
                let mut frame = vec![BG; w * h];
                layout.paint(
                    &Cue::new("直播", "试用", 0, 1),
                    frame.as_flattened_mut(),
                    None,
                );
                let corner = |x, y| frame[y * w + x];
                assert_eq!(corner(w / 10, h / 10), [24, 29, 33, 255]);
                assert_eq!(corner(w / 10 - 1, h / 10), BG);
                let left = (w - layout.speech.width) / 2;
                assert_eq!(corner(left, h * 87 / 100 - 1), [24, 29, 33, 255]);
                assert_eq!(corner(left, h * 87 / 100), BG);
                frame.fill(BG);
                layout.paint(&Cue::new("继续", "", 0, 1), frame.as_flattened_mut(), None);
                assert!(frame[..w * h / 2].iter().all(|p| *p == BG));
            }
        }
    }

    #[test]
    fn caption_maximum_two_line_style_clears_both_animated_card_positions() {
        for resolution in Resolution::ALL {
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                let (w, h) = resolution.size(canvas);
                let (w, h) = (w as usize, h as usize);
                let mut pixels = vec![BG; w * h];
                for position in [Position::Upper, Position::Lower] {
                    let card = Graphic::build(
                        &Spec {
                            position,
                            title: "本场提问".into(),
                            text: "播".repeat(72),
                            ..Default::default()
                        },
                        canvas,
                        resolution,
                    )
                    .unwrap();
                    let rows = card.occupied_rows();
                    for bottom in [13, 36] {
                        let style = Style {
                            lines: 2,
                            size: 56,
                            title_size: 42,
                            left: 30,
                            right: 30,
                            bottom,
                            title_top: 16,
                            theme: Theme::Paper,
                            alignment: Alignment::Right,
                            show_title: true,
                        };
                        let mut panel = Overlay::new(canvas, resolution, style).unwrap();
                        pixels.fill(BG);
                        panel.paint(
                            &Cue::new(&text(), "直播标题", 0, 1),
                            pixels.as_flattened_mut(),
                            Some(&card),
                        );
                        assert!(
                            pixels[w * rows.start..w * rows.end]
                                .iter()
                                .all(|p| *p == BG)
                        );
                        let mut occupied = 0;
                        for (y, row) in pixels.chunks_exact(w).enumerate() {
                            let Some(x) = row.iter().position(|p| *p != BG) else {
                                continue;
                            };
                            assert!(y >= h * 5 / 100 && y < h * 87 / 100 && x >= w * 30 / 100);
                            assert!(row[w * 70 / 100..].iter().all(|p| *p == BG));
                            occupied += 1;
                        }
                        assert_eq!(occupied, panel.speech.height + panel.title.height);
                    }
                }
            }
        }
    }

    #[test]
    fn caption_alignment_title_visibility_and_palette_are_independent() {
        let mut pixels = vec![BG; 1280 * 720];
        for alignment in [Alignment::Left, Alignment::Center, Alignment::Right] {
            let style = Style {
                left: 5,
                right: 25,
                alignment,
                theme: Theme::Yellow,
                show_title: false,
                ..Default::default()
            };
            let mut overlay = Overlay::new(Canvas::Landscape, Resolution::P720, style).unwrap();
            pixels.fill(BG);
            overlay.paint(
                &Cue::new("欢迎", "隐藏商品", 0, 1),
                pixels.as_flattened_mut(),
                None,
            );
            assert!(pixels[..1280 * 360].iter().all(|p| *p == BG));
            let left = match alignment {
                Alignment::Left => 64,
                Alignment::Center => 64 + (896 - overlay.speech.width) / 2,
                Alignment::Right => 960 - overlay.speech.width,
            };
            let top = 720 * 87 / 100 - overlay.speech.height;
            assert_eq!(pixels[top * 1280 + left - 1], BG);
            assert_eq!(pixels[top * 1280 + left], [13, 20, 33, 255]);
            assert!(pixels.contains(&[255, 229, 76, 255]));
        }
    }
}
