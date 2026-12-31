use super::*;
use crate::production::monitor::still::Panel;
use orange_program::canvas::Canvas;

#[test]
#[ignore = "isolated local Windows scene room and matching worker"]
fn live_stills_work_in_recording_only_rooms_and_reject_other_canvases() {
    let dir = folder("room-stills");
    let manager = manager();
    let (mut run, _, first) = local_scene(&manager, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    assert_eq!(first.still_canvases, [Canvas::Landscape]);
    let standby = first.standby.unwrap().clock_gate().unwrap();
    let endpoint = || (manager.address, manager.token.clone());
    Panel::denied_for_test(
        endpoint(),
        &run.1,
        orange_program::monitor_feed::Still {
            canvas: Canvas::Portrait,
            standby,
            cover: first.scene["capture_cover"]["revision"].as_u64(),
        },
    );
    let mut panel = Panel::default();
    let ctx = egui::Context::default();
    click::<()>("截取横屏原帧", |events| {
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    panel.show(
                        ui,
                        &run.1,
                        &first.still_canvases,
                        Some(standby),
                        &first.scene,
                        || Some(endpoint()),
                    );
                });
            },
        );
        (output, None)
    });
    let (at, img) = panel.save_test(&ctx, &dir.join("room.png"));
    assert!(at > 0);
    assert_eq!(img.dimensions(), Canvas::Landscape.size());
    assert!(img.pixels().all(|v| v.0 == [220, 20, 10, 255]));
    let end = run.wait(|s| s.recording["duration_ms"].as_u64().unwrap_or_default() > at / 48 + 350);
    assert_eq!(end.recording["run"], first.recording["run"]);
    assert!(history(&mut run).is_empty());
    println!(
        "Room still evidence {}",
        json!({"sample_48k":at,"size":img.dimensions(),"rgba":img.get_pixel(0,0).0,
        "portrait_denied":true,"recording_sealed":true})
    );
}
