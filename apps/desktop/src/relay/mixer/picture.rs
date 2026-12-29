//! Local room controls must retain the recorder pause boundary.
use super::*;
use serde_json::json;
#[test]
#[ignore = "packaged Windows worker, isolated room and two local receivers"]
fn room_picture_watch_resets_on_pause_and_emergency_cover() {
    use crate::{
        production::tests::{finish, path},
        relay::{
            Scene,
            live_tests::{click, local_scene, manager},
            request,
        },
    };
    use orange_program::video::watch::{Edit, Mode, Output};
    let folder = path("ORANGE_OUTPUT_TEST_HOME").join("room-picture");
    std::fs::create_dir(&folder).unwrap();
    let manager = manager();
    let mut scene = Scene::new(1, "Picture".into());
    scene
        .add(orange_program::scene::Input::Solid { rgb: [0; 3] })
        .unwrap();
    let (mut run, mut sinks, before) = local_scene(&manager, &folder, 1, 1, scene, true);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel::default();
    let mut press = |s: &Snapshot, label: &str| {
        click(label, |events| {
            let mut op = None;
            let frame = ctx.run(
                egui::RawInput {
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        op = panel.live(ui, s, false);
                    });
                },
            );
            (frame, op)
        })
    };
    assert!(press(&before, "画面提醒").is_none());
    let Some(Action::PictureWatch(edit)) = press(&before, "仅黑屏") else {
        panic!("missing picture controls")
    };
    assert_eq!(
        edit,
        Edit::Set {
            output: Output::Landscape,
            expected: 0,
            mode: Mode::Black,
            seconds: 5
        }
    );
    run.send(Action::PictureWatch(edit)).unwrap();
    run.send(Action::PictureWatch(Edit::Set {
        output: Output::Recording,
        mode: Mode::Black,
        seconds: 3,
        expected: 1,
    }))
    .unwrap();
    let partial = run.wait(|s| {
        s.mix["picture_watch"]["lanes"][2]["elapsed_ms"]
            .as_u64()
            .unwrap_or(0)
            > 700
    });
    let number = partial.recording["run"].as_u64();
    run.send(Action::PauseRecording(true, number)).unwrap();
    let alert = run.wait(|s| {
        s.recording["state"] == "paused" && s.mix["picture_watch"]["lanes"][0]["phase"] == "alert"
    });
    assert_eq!(alert.mix["picture_watch"]["lanes"][2]["phase"], "inactive");
    assert_eq!(alert.mix["picture_watch"]["lanes"][2]["incidents"], 0);
    let Some(Action::PictureWatch(ack)) = press(&alert, "已核对 · 横屏推流") else {
        panic!("missing acknowledgement")
    };
    run.send(Action::PictureWatch(ack)).unwrap();
    assert!(run.send(Action::PictureWatch(ack)).is_err());
    run.send(Action::PauseRecording(false, number)).unwrap();
    let again = run.wait(|s| s.mix["picture_watch"]["lanes"][2]["phase"] == "alert");
    assert_eq!(
        again.mix["picture_watch"]["lanes"][0]["phase"],
        "acknowledged"
    );
    let covered = request(
        manager.address,
        &manager.token,
        json!({"command":"set_standby","session_id":run.1,
            "expected":again.standby.unwrap().clock_gate().unwrap(),"active":true}),
    )
    .unwrap()
    .unwrap();
    assert!(covered["revision"].is_u64());
    let held = run.wait(|s| {
        s.mix["picture_watch"]["lanes"][0]["phase"] == "covered"
            && s.mix["picture_watch"]["lanes"][2]["phase"] == "covered"
    });
    assert_eq!(held.mix["version"], before.mix["version"]);
    for lane in &before.destinations {
        let after = held
            .destinations
            .iter()
            .find(|d| d.destination == lane.destination)
            .unwrap();
        assert_eq!(after.current(0), Some(lane.connection));
        assert!(after.media_bytes > lane.media_bytes);
    }
    run.send(Action::Stop).unwrap();
    for sink in &mut sinks {
        finish(sink);
    }
    let record =
        orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
    run.1.clear();
    assert_eq!(record.recordings.len(), 2);
    assert!(record.recordings.iter().all(|r| r.complete));
    let events = record
        .events
        .iter()
        .filter(|(_, _, k, _)| k == "picture_watch")
        .count();
    assert_eq!(events, 5);
    eprintln!(
        "Room picture evidence {}",
        json!({"events":events,"held":held.mix["picture_watch"],"paused":alert.mix["picture_watch"],
            "resumed":again.mix["picture_watch"],"same_connections":true,"parts":record.recordings.len()})
    );
}
