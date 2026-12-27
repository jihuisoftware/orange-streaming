use super::*;
use serde_json::json;

#[test]
fn live_text_review_is_scoped_to_a_session_take_standby_and_layer_revision() {
    let base = json!({"version":4,"pending":false,"texts":{"revision":6,"pending":false,
        "items":[{"layer":7,"scroll":true,"once":true,"landscape":true,"portrait":true,
            "custom":false,"hidden":false,"finished":[false,true]}]}});
    let ctx = egui::Context::default();
    for change in 0..8 {
        let mut scene = base.clone();
        let mut session = "current";
        let mut gate = Some(5);
        let mut p = Panel {
            review: Some(Review {
                session: session.into(),
                confirming: true,
                focus: false,
                edit: Edit {
                    target: Target {
                        version: 4,
                        gate: 5,
                        revision: 6,
                        layer: 7,
                    },
                    action: Action::Replace,
                    text: Some("draft words".into()),
                },
            }),
            ..Default::default()
        };
        match change {
            0 => {}
            1 => session = "another",
            2 => gate = None,
            3 => gate = Some(7),
            4 => scene["version"] = 5.into(),
            5 => scene["texts"]["revision"] = 7.into(),
            6 => scene["texts"]["pending"] = true.into(),
            _ => scene["pending"] = true.into(),
        }
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(p.show(ui, Some(session), &scene, gate, true).is_none());
            });
        });
        assert_eq!(p.review.is_some(), change == 0);
        let exposed=output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text.contains("draft words")));
        assert_eq!(exposed, change == 0);
    }
}
