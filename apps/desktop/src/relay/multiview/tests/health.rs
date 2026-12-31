//! Generated silence and static colour exercise the content warnings
//! while both RTMP outputs continue sending real audio and video packets.
use super::*;
use orange_program::{
    mix::silence,
    room_monitor::{Alert, Signal},
    video::watch,
};

fn notices(screen: &Screen, room: i64) -> Vec<Alert> {
    screen.wall.tiles[&room]
        .view
        .as_ref()
        .map(|v| v.report.current_alerts(0).collect())
        .unwrap_or_default()
}
fn summary(screen: &mut Screen) -> Option<String> {
    screen.draw(vec![]).0.shapes.into_iter().find_map(|s| {
        if let egui::Shape::Text(t) = s.shape
            && t.galley.job.text.starts_with("本页音画异常")
        {
            return Some(t.galley.job.text.clone());
        }
        None
    })
}

#[test]
#[ignore = "Windows private profile, packaged worker and two loopback receivers"]
fn windows_wall_audio_and_picture_alerts_acknowledge_only_the_current_incident() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let root = orange_sessions::user_data().unwrap();
    let mut db = RoomStore::open().unwrap();
    let (room, manager) = endpoint(&mut db, "Watch");
    let dir = home.join("wall-health");
    std::fs::create_dir(&dir).unwrap();
    let mut scene = Scene::new(1, "private-scene".into());
    scene.background = [0, 0, 0];
    scene.add(Input::Solid { rgb: [212, 26, 13] }).unwrap();
    scene.layers[0].portrait.visible = false;
    let (mut run, mut sinks, initial) = local_scene(&manager, &dir, room, 1, scene, true);
    let mut screen = Screen {
        ctx: egui::Context::default(),
        wall: Default::default(),
        rows: orange_sessions::running(&root).unwrap(),
        names: db.rooms().unwrap(),
        pixels: Default::default(),
    };
    screen.press("开启多房间监看");
    screen.wait(|s| {
        s.wall.tiles[&room].view.as_ref().is_some_and(|v| {
            let r = &v.report;
            r.alerts.as_ref().is_some_and(Vec::is_empty)
                && r.outputs.len() == 2
                && r.outputs
                    .iter()
                    .all(|d| super::super::health::delivery(d, 0) == "音画发送中")
        })
    });
    assert!(summary(&mut screen).is_none());
    for (i, bus) in [silence::Bus::Stream, silence::Bus::Recording]
        .into_iter()
        .enumerate()
    {
        run.send(Action::SilenceWatch(silence::Edit::Set {
            expected: i as u64,
            bus,
            seconds: 3,
        }))
        .unwrap();
    }
    for (i, output) in [
        watch::Output::Landscape,
        watch::Output::Portrait,
        watch::Output::Recording,
    ]
    .into_iter()
    .enumerate()
    {
        run.send(Action::PictureWatch(watch::Edit::Set {
            expected: i as u64,
            output,
            mode: watch::Mode::Still,
            seconds: 3,
        }))
        .unwrap();
    }
    screen.wait(|s| notices(s, room).len() == 5);
    let first = notices(&screen, room);
    assert!(
        first
            .iter()
            .all(|a| !a.acknowledged && a.elapsed_ms >= 3000)
    );
    assert!(first.iter().any(|a| a.signal
        == Signal::Picture {
            output: watch::Output::Portrait,
            black: true
        }));
    assert!(first.iter().any(|a| a.signal
        == Signal::Picture {
            output: watch::Output::Landscape,
            black: false
        }));
    assert!(
        summary(&mut screen)
            .unwrap()
            .contains("0 路发包中断 · 5 条未确认提醒")
    );
    let raw = request(
        manager.address,
        &manager.token,
        json!({"command":"room_monitor","room_id":room,"session_id":run.1,
        "picture_policy":true,"health":true}),
    )
    .unwrap()
    .unwrap();
    for needle in [
        "private-scene",
        "studio-check",
        "control_token",
        "127.0.0.1",
        "audio_samples",
        "pcm",
        "loudness",
    ] {
        assert!(!raw.to_string().contains(needle));
    }
    let old = request(
        manager.address,
        &manager.token,
        json!({"command":"room_monitor","room_id":room,"session_id":run.1,
        "picture_policy":true}),
    )
    .unwrap()
    .unwrap();
    assert!(old.get("alerts").is_none() && old["destinations"].is_null());
    assert!(
        old["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.get("tracks").is_none())
    );
    screen.press("知道了 · 推流无声");
    screen.wait(|s| {
        notices(s, room).iter().any(|a| {
            a.signal
                == Signal::Silence {
                    bus: silence::Bus::Stream,
                }
                && a.acknowledged
        })
    });
    assert!(summary(&mut screen).unwrap().contains("4 条未确认提醒"));
    screen.press("知道了 · 竖屏推流疑似黑屏");
    screen.wait(|s| notices(s, room).iter().filter(|a| a.acknowledged).count() == 2);
    let current = notices(&screen, room);
    assert!(current.iter().filter(|a| a.acknowledged).all(|a| matches!(
        a.signal,
        Signal::Silence {
            bus: silence::Bus::Stream
        } | Signal::Picture {
            output: watch::Output::Portrait,
            ..
        }
    )));
    let stale = *current
        .iter()
        .find(|a| {
            a.signal
                == Signal::Silence {
                    bus: silence::Bus::Recording,
                }
        })
        .unwrap();
    let number = initial.recording["run"].as_u64();
    run.send(Action::PauseRecording(true, number)).unwrap();
    screen.wait(|s| {
        notices(s, room).len() == 3
            && s.wall.tiles[&room].view.as_ref().unwrap().report.recording == Recording::Paused
    });
    run.send(Action::PauseRecording(false, number)).unwrap();
    screen.wait(|s| notices(s, room).len() == 5);
    let next = notices(&screen, room)
        .into_iter()
        .find(|a| a.signal == stale.signal)
        .unwrap();
    assert!(next.incident > stale.incident && !next.acknowledged);
    let stale_result = wire::acknowledge(
        screen.wall.tiles[&room].key.clone(),
        stale,
        Instant::now(),
        screen.ctx.clone(),
    );
    assert!(
        stale_result
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .is_err()
    );
    let before_cover = run.snapshot();
    assert_eq!(
        before_cover.mix["silence_watch"]["recording"]["phase"],
        "alert"
    );
    assert_eq!(before_cover.mix["levels"], initial.mix["levels"]);
    assert_eq!(before_cover.recording["run"], initial.recording["run"]);
    screen.press("紧急遮挡");
    screen.wait(|s| {
        s.wall.tiles[&room]
            .view
            .as_ref()
            .is_some_and(|v| v.report.gate.is_some_and(|g| g.active && !g.pending))
    });
    assert!(notices(&screen, room).is_empty() && summary(&mut screen).is_none());
    let end = run.snapshot();
    for (d, prior) in end.destinations.iter().zip(&initial.destinations) {
        assert_eq!(d.connection, prior.connection);
        assert_eq!(d.quality["skipped_frames"], 0);
    }
    run.send(Action::Stop).unwrap();
    let session = std::mem::take(&mut run.1);
    for sink in &mut sinks {
        finish(sink);
    }
    let record = orange_sessions::record(&root, room, &session).unwrap();
    assert_eq!(record.outputs.len(), 2);
    assert!(
        record
            .outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    assert!(
        record.lost == 0
            && !record.recordings.is_empty()
            && record.recordings.iter().all(|r| r.complete)
    );
    println!(
        "Multiview health {}",
        json!({"alerts":first,"acknowledged":2,"while_paused":3,"new_incident":next.incident,
        "stale_rejected":true,"standby_cleared":true,"connections":2,"retries":0,"skipped":0,"sealed":true,
        "mix_preserved":true,"legacy_compatible":true})
    );
}
