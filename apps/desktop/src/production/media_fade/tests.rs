use super::*;
use orange_program::mix::media_fade::Controller;

#[test]
fn media_fade_clears_local_edits_after_reconnect_revision_or_standby() {
    let ctx = egui::Context::default();
    let mut panel = Panel {
        open: true,
        ..Default::default()
    };
    let mut c = Controller::default();
    let draw = |panel: &mut Panel, session: &str, gate: Option<u64>, s: Value| {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(
                    panel
                        .show(ui, Some(session), &s, &Value::Null, gate, true)
                        .is_none()
                );
            });
        });
    };
    let snapshot = || serde_json::to_value(Controller::default().snapshot()).unwrap();
    draw(&mut panel, "one", Some(1), snapshot());
    panel.draft.as_mut().unwrap().changes = [Some(0); 3];
    draw(&mut panel, "two", Some(1), snapshot());
    assert_eq!(panel.draft.as_ref().unwrap().changes, [None; 3]);
    panel.draft.as_mut().unwrap().changes = [Some(33); 3];
    draw(&mut panel, "two", None, snapshot());
    assert!(panel.draft.is_none());
    draw(&mut panel, "two", Some(3), snapshot());
    panel.draft.as_mut().unwrap().changes = [Some(22); 3];
    c.request(
        Edit {
            revision: 0,
            gate: 3,
            fade_ms: 400,
            targets: Targets {
                stream: Some(56),
                ..Default::default()
            },
        },
        3,
    )
    .unwrap();
    draw(
        &mut panel,
        "two",
        Some(3),
        serde_json::to_value(c.snapshot()).unwrap(),
    );
    assert!(panel.draft.is_none());
    c.advance::<1600>(8000, Some(3));
    draw(
        &mut panel,
        "two",
        Some(3),
        serde_json::to_value(c.snapshot()).unwrap(),
    );
    assert_eq!(panel.draft.as_ref().unwrap().changes, [None; 3]);
    draw(&mut panel, "two", Some(3), Value::Null);
    assert!(panel.draft.is_none());
}
