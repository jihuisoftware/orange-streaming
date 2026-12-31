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
    exercise(false)
}
#[test]
#[ignore = "isolated Windows room, packaged worker and two receivers"]
fn recording_window_keeps_its_deadline_while_paused() {
    exercise(true)
}
fn exercise(window: bool) {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join(if window {
        "private-room-window"
    } else {
        "private-scheduled-room"
    });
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
    if window {
        press(&mut panel, &clear, "定时开录");
        press(&mut panel, &clear, "指定录制时段");
        let at = chrono::Local::now() + chrono::Duration::seconds(4);
        panel.schedule.period(
            at.naive_local(),
            (at + chrono::Duration::seconds(5)).naive_local(),
        );
        press(&mut panel, &clear, "检查定时开录设置");
        panel.schedule.wait();
        run.send(press(&mut panel, &clear, "确认录制时段").unwrap())
            .unwrap();
    } else {
        run.send(arm(&mut panel, &clear, 2)).unwrap();
    }
    let live = run.wait(|s| {
        s.recording["run"] == 2 && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1250
    });
    assert_eq!(live.recording["canvas"], "portrait");
    if window {
        use orange_program::end_timer::{Change, Edit, RecordingEdit};
        assert!(live.recording["window_stop"].is_object());
        assert!(
            run.send(Action::RecordingTimer(RecordingEdit {
                run: 2,
                timer: Edit {
                    expected: 0,
                    change: Change::Arm { seconds: 60 }
                }
            }))
            .is_err()
        );
        run.send(Action::PauseRecording(true, Some(2))).unwrap();
        let paused = run.wait(|s| s.recording["state"] == "paused");
        let ended = run.wait(|s| s.recording["state"] == "stopped");
        assert_eq!(ended.recording["window_closed"], "deadline");
        assert_eq!(
            ended.recording["duration_ms"],
            paused.recording["duration_ms"]
        );
        assert!(ended.destinations.iter().all(|lane| {
            first
                .destinations
                .iter()
                .any(|d| d.destination == lane.destination && d.connection == lane.connection)
        }));
    } else {
        assert_eq!(live.recording["stop_timer"]["revision"], 0);
    }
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
        "{} {}",
        if window {
            "Room recording window"
        } else {
            "Room scheduled recording"
        },
        serde_json::json!({"cancelled":true,"runs":2,"parts_sealed":2,
        "connections_preserved":true,"portrait":true})
    );
}
