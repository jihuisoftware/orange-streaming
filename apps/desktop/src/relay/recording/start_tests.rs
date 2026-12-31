use super::*;
use crate::{
    production::tests::{finish, path},
    relay::{
        Scene,
        live_tests::{click, local_scene, manager},
    },
};

#[test]
#[ignore = "isolated Windows recording profile, worker and two loopback receivers"]
fn scheduled_recording_in_room_can_cancel_then_restart_without_reconnecting() {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join("private-scheduled-room");
    std::fs::create_dir(&dir).unwrap();
    let m = manager();
    let mut scene = Scene::new(1, "Room test".into());
    scene.add(orange_program::scene::Input::Pattern).unwrap();
    scene.tone = true;
    let (mut run, mut sinks, first) = local_scene(&m, &dir, 1, 1, scene, true);
    run.send(Action::StopRecording(Some(1))).unwrap();
    let stopped = run.wait(|s| s.recording["state"] == "stopped");
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel {
        folder: Some(dir.clone()),
        container: Container::Mp4,
        canvas: Canvas::Portrait,
        ..Default::default()
    };
    let press = |p: &mut Panel, s: &Snapshot, label: &str| {
        click(label, |events| {
            let mut choice = None;
            let frame = ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 1600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| choice = p.controls(ui, s, true, false));
                },
            );
            (frame, choice)
        })
    };
    let arm = |p: &mut Panel, s: &Snapshot, seconds| {
        press(p, s, "定时开录");
        p.schedule.delay(seconds);
        press(p, s, "检查定时开录设置");
        p.schedule.wait();
        press(p, s, "确认定时开录").unwrap()
    };
    press(&mut panel, &stopped, "设置并开始本地录制");
    run.send(arm(&mut panel, &stopped, 30)).unwrap();
    let armed = run.wait(|s| s.recording_start.is_some_and(|v| v.revision == 1));
    let cancel = press(&mut panel, &armed, "取消定时开录").unwrap();
    run.send(cancel).unwrap();
    let clear = run.wait(|s| s.recording_start.is_some_and(|v| v.revision == 2));
    run.send(arm(&mut panel, &clear, 2)).unwrap();
    let live = run.wait(|s| {
        s.recording["run"] == 2 && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1250
    });
    assert_eq!(live.recording["canvas"], "portrait");
    assert_eq!(live.recording["stop_timer"]["revision"], 0);
    for lane in &first.destinations {
        let after = live
            .destinations
            .iter()
            .find(|d| d.destination == lane.destination)
            .unwrap();
        assert_eq!(after.current(0), Some(lane.connection));
    }
    run.send(Action::Stop).unwrap();
    for sink in &mut sinks {
        finish(sink);
    }
    let report =
        orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
    run.1.clear();
    assert_eq!(report.recording_runs.len(), 2);
    assert_eq!(report.recordings.len(), 2);
    assert!(report.recordings.iter().all(|r| r.complete));
    println!(
        "Room scheduled recording {}",
        serde_json::json!({"cancelled":true,"runs":2,"parts_sealed":2,
        "connections_preserved":true,"portrait":true})
    );
}
