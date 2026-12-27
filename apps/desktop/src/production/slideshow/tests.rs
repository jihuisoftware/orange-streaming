use super::*;
use serde_json::json;

#[test]
fn slideshow_end_confirmation_expires_on_any_change_to_the_affected_operation() {
    let ctx = egui::Context::default();
    let link = Link::Playlist {
        run: 9,
        final_hold: true,
    };
    let edit = Edit {
        version: 4,
        gate: 2,
        revision: 7,
        layer: 1,
        link,
        action: Action::Jump { page: 2 },
    };
    for changed in 0..10 {
        let mut session = "same";
        let mut gate = Some(2);
        let mut scene = json!({"version":4,"pending":false,"slideshows":{"pending":false,"revision":7,
            "items":[{"layer":1,"page":1,"total":2,"paused":false,"hidden":false,"finished":false,
                "remaining_ms":200,"total_remaining_ms":450,"link":link}]}});
        let mut panel = Panel {
            review: Some((session.into(), edit)),
        };
        match changed {
            0 => scene["slideshows"]["items"][0]["remaining_ms"] = 75.into(),
            1 => session = "new",
            2 => gate = None,
            3 => gate = Some(8),
            4 => scene["pending"] = true.into(),
            5 => scene["version"] = 5.into(),
            6 => scene["slideshows"]["revision"] = 8.into(),
            7 => scene["slideshows"]["items"][0]["link"] = json!(Link::Free),
            8 => scene["slideshows"]["items"][0]["link"]["final_hold"] = false.into(),
            _ => scene["slideshows"]["items"][0]["finished"] = true.into(),
        }
        let screen = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(
                    panel
                        .controls(ui, Some(session), &scene, gate, true)
                        .is_none()
                );
            });
        });
        assert_eq!(panel.review.is_some(), changed == 0);
        let warned=screen.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text.contains("停止所有推流和录像")));
        assert_eq!(warned, changed == 0);
    }
}
