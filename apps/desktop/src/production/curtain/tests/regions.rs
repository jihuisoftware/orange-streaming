use super::super::regions::selection;
use super::*;
use orange_program::{
    canvas::Canvas,
    scene::{
        Rect,
        capture::curtain::regions::{Change, Masks},
    },
};

fn desk(covered: bool) -> Desk {
    let mut d = Desk::new();
    let mut masks = Masks::default();
    if covered {
        assert!(masks.apply(Change::Add {
            canvas: Canvas::Landscape,
            both: true,
            rect: Rect::FULL
        }));
    }
    d.state["output_masks"] =
        json!({"version":1,"canvases":["landscape","portrait"],"masks":masks});
    d.press("节目局部遮挡");
    d
}

#[test]
fn output_mask_buttons_keep_approval_bound_to_the_reviewed_canvas() {
    let mut d = desk(false);
    d.press("左侧");
    d.press("同时遮挡另一画幅相同比例区域");
    assert_eq!(
        d.press("两幅同时添加遮挡"),
        Some(Edit::OutputMask {
            version: 2,
            gate: Some(3),
            revision: 0,
            seen_ms: 0,
            change: Change::Add {
                canvas: Canvas::Landscape,
                both: true,
                rect: Rect {
                    w: 250,
                    ..Rect::FULL
                }
            }
        })
    );
    let mut d = desk(true);
    assert_eq!(d.press("解除第 1 处…"), None);
    d.press("竖屏遮挡");
    assert!(!d.frame(vec![]).0.iter().any(|s| s.0 == "确认解除这一处"));
    d.press("解除第 1 处…");
    assert_eq!(
        d.press("确认解除这一处"),
        Some(Edit::OutputMask {
            version: 2,
            gate: Some(3),
            revision: 0,
            seen_ms: 0,
            change: Change::Remove {
                canvas: Canvas::Portrait,
                rect: Rect::FULL
            }
        })
    );
    for change in 0..6 {
        let mut d = desk(true);
        d.press("解除第 1 处…");
        match change {
            0 => d.session = "other".into(),
            1 => d.gate = None,
            2 => d.state["version"] = 4.into(),
            3 => d.state["capture_cover"]["revision"] = 5.into(),
            4 => d.state["capture_cover"]["pending"] = true.into(),
            _ => d.state["output_masks"] = Value::Null,
        }
        assert!(!d.frame(vec![]).0.iter().any(|s| s.0 == "确认解除这一处"));
    }
}
#[test]
fn output_mask_drag_rounds_outwards_and_clips_to_picture() {
    let area = egui::Rect::from_min_size(egui::pos2(10., 30.), egui::vec2(200., 100.));
    let a = egui::pos2(50.05, 50.05);
    let b = egui::pos2(270., 110.01);
    assert_eq!(
        selection(area, a, b),
        Some(Rect {
            x: 200,
            y: 200,
            w: 800,
            h: 601
        })
    );
    assert_eq!(selection(area, a, a), None);
    assert_eq!(selection(area, b, a), None);
    assert_eq!(selection(area, area.max, area.min), Some(Rect::FULL));
    assert_eq!(
        selection(area, a, area.min),
        Some(Rect {
            x: 0,
            y: 0,
            w: 201,
            h: 201
        })
    );
}
