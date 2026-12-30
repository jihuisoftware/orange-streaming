use super::*;
use crate::production::scene_levels::placement::Panel;
use orange_program::scene::Input;

#[test]
#[ignore = "packaged Windows room worker, generated scene and private recording"]
fn room_placement_stays_local_until_review_and_resets_both_targets() {
    exercise(false, false)
}

#[test]
#[ignore = "packaged room, isolated profile, local video and two loopback receivers"]
fn room_linked_placement_reviews_two_fades_and_both_targets() {
    exercise(true, false)
}

#[test]
#[ignore = "local Windows scene with two receivers and disposable storage"]
fn room_layout_memory_restores_both_canvases_without_reconnecting() {
    exercise(true, true)
}

fn exercise(linked: bool, memory: bool) {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let dir = home.join(if memory {
        "room-memory"
    } else if linked {
        "room-place-fade"
    } else {
        "room-placement"
    });
    std::fs::create_dir(&dir).unwrap();
    let m = manager();
    let mut scene = super::super::Scene::new(1, "private-room-placement".into());
    scene.add(Input::Solid { rgb: [218, 90, 14] }).unwrap();
    let (mut run, mut listeners, initial) = local_scene(&m, &dir, 1, 1, scene, true);
    let id = run.1.clone();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut p = Panel::default();
    let mut press = |label: &str| {
        let snapshot = run.snapshot();
        let action = click(label, |events| {
            let mut edit = None;
            let frame = ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 1300.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        edit = p.show(
                            ui,
                            snapshot.session_id.as_deref(),
                            &snapshot.scene,
                            snapshot
                                .standby
                                .and_then(super::super::standby::Status::clock_gate),
                            true,
                        );
                    });
                },
            );
            (frame, edit)
        });
        if let Some(edit) = action {
            assert!(matches!(
                label,
                "确认调整播出布局" | "确认保存布局 A" | "确认调用布局 A" | "确认清除布局 A"
            ));
            run.send(Action::PlaceLayers(edit)).unwrap();
        }
    };
    press("现场布局");
    if memory {
        for label in ["本次出场的布局记忆", "保存布局 A…", "确认保存布局 A"] {
            press(label);
        }
        run.wait(|s| s.scene["layout_memory"]["revision"] == 1);
    }
    press("左上角");
    if linked {
        press("淡出隐藏");
    }
    press("竖屏 9:16");
    press("右下角");
    if linked {
        press("降到一半");
    }
    press("核对布局调整…");
    assert_eq!(run.snapshot().scene["placement"]["revision"], 0);
    press("确认调整播出布局");
    let first = run.wait(|s| {
        s.scene["placement"]["last"]["revision"] == 1
            && s.scene["placement"]["views"][0]["remaining_ms"] == 0
    });
    let views = &first.scene["placement"]["views"];
    assert_eq!(views[0]["current"]["x"], 50);
    assert_eq!(views[1]["current"]["x"], 650);
    if linked {
        let levels = &first.scene["layer_mix"]["rows"][0];
        assert_eq!(levels["landscape"]["current"], 0);
        assert_eq!(levels["portrait"]["current"], 5000);
    }
    if memory {
        for label in [
            "本次出场的布局记忆",
            "覆盖布局 A…",
            "取消记忆操作",
            "调用布局 A…",
            "确认调用布局 A",
        ] {
            press(label);
        }
    } else {
        for label in [
            if linked {
                "撤回上次布局"
            } else {
                "全部跟随原布局"
            },
            "核对布局调整…",
            "确认调整播出布局",
        ] {
            press(label);
        }
    }
    let restored = run.wait(|s| {
        s.scene["placement"]["last"]["revision"] == 2
            && s.scene["placement"]["views"][1]["remaining_ms"] == 0
    });
    assert_eq!(
        restored.scene["placement"]["views"][0]["current"]["w"],
        1000
    );
    assert_eq!(
        restored.scene["placement"]["views"][1]["current"]["w"],
        1000
    );
    if linked {
        for key in ["landscape", "portrait"] {
            assert_eq!(
                restored.scene["layer_mix"]["rows"][0][key]["current"],
                10000
            );
        }
    }
    if memory {
        for label in ["本次出场的布局记忆", "清除布局 A…", "确认清除布局 A"] {
            press(label);
        }
        let cleared = run.wait(|s| s.scene["layout_memory"]["revision"] == 2);
        assert!(cleared.scene["layout_memory"]["slots"][0].is_null());
        assert_eq!(cleared.scene["placement"]["revision"], 2);
    }
    for i in 0..2 {
        assert_eq!(
            initial.destinations[i].connection,
            restored.destinations[i].connection
        );
    }
    run.send(Action::Stop).unwrap();
    run.1.clear();
    for sink in &mut listeners {
        crate::production::tests::finish(sink);
    }
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert!(log.recordings[0].complete && log.lost == 0);
    assert_eq!(log.events.iter().filter(|e| e.2 == "placement").count(), 2);
    assert_eq!(
        log.events.iter().filter(|e| e.2 == "layer_mix").count(),
        if linked { 2 } else { 0 }
    );
    eprintln!(
        "Placement room evidence {}",
        json!({"memory":memory,"linked":linked,"confirmed":2,"first_left":[50,650],"connections_kept":true,"restored":true,"sealed":true,"lost":log.lost})
    );
}
