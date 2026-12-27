use super::*;
use orange_program::scene::live_layers::{Fade, Source};
use serde_json::json;

fn entry() -> Status {
    let state = Fade::default().reading(0, 60);
    Status {
        rows: vec![
            Row {
                layer: 1,
                source: Source::Colour,
                overlay: false,
                landscape: Some(state),
                portrait: Some(state),
            },
            Row {
                layer: 3,
                source: Source::Camera,
                overlay: false,
                landscape: Some(state),
                portrait: None,
            },
        ],
        ..Default::default()
    }
}
fn draft() -> Draft {
    let target = Target {
        session: "local".into(),
        version: 7,
        gate: 2,
        revision: 0,
    };
    Draft {
        target,
        levels: Default::default(),
        review: None,
    }
}

#[test]
fn layer_mix_stages_only_changed_outputs_and_restores_prior_targets() {
    let mut d = draft();
    let mut status = entry();
    d.levels.insert((3, Canvas::Landscape), 45);
    d.levels.insert((3, Canvas::Portrait), 10);
    d.levels.insert((1, Canvas::Portrait), 100);
    d.levels.insert((1, Canvas::Landscape), 0);
    let changes = d.changes(&status.rows);
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].landscape, Some(0));
    assert_eq!(changes[0].portrait, None);
    assert_eq!(changes[1].landscape, Some(45));
    assert_eq!(changes[1].portrait, None);
    status.rows[0].landscape.as_mut().unwrap().target = 0;
    let restore = Change {
        layer: 1,
        landscape: Some(100),
        portrait: None,
    };
    d.choose(&[restore]);
    assert_eq!(d.changes(&status.rows), [restore]);
}

#[test]
fn layer_mix_confirmation_expires_on_new_session_take_cover_edit_or_pending_transition() {
    let ctx = egui::Context::default();
    for event in 0..8 {
        let mut d = draft();
        d.review = Some(Edit {
            version: 7,
            gate: 2,
            revision: 0,
            fade_ms: 600,
            changes: vec![Change {
                layer: 1,
                landscape: Some(60),
                portrait: None,
            }],
        });
        let mut panel = Panel {
            open: true,
            draft: Some(d),
            ..Default::default()
        };
        let mut view = json!({"version":7,"pending":false,"layer_mix":entry()});
        let mut owner = "local";
        let mut gate = Some(2);
        match event {
            0 => view["layer_mix"]["rows"][0]["landscape"]["current"] = 3500.into(),
            1 => owner = "other",
            2 => view["version"] = 8.into(),
            3 => view["pending"] = true.into(),
            4 => view["layer_mix"]["revision"] = 1.into(),
            5 => gate = None,
            6 => gate = Some(3),
            _ => view["layer_mix"]["pending"] = true.into(),
        }
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(panel.show(ui, Some(owner), &view, gate, true).is_none());
            });
        });
        assert_eq!(
            panel.draft.as_ref().is_some_and(|d| d.review.is_some()),
            event == 0
        );
    }
}
