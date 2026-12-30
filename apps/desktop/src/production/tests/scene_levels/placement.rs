//! Use real studio buttons, background ownership and a private MP4.
use super::*;
use orange_program::scene::{
    Rect,
    live_layers::placement::{Event as Position, Goal, Status},
};

#[test]
#[ignore = "packaged worker and disposable studio profile"]
fn on_air_layout_confirm_cancel_and_undo_survive_reconnection() {
    studio(false, false)
}

#[test]
#[ignore = "packaged studio, isolated room and local MP4"]
fn linked_placement_review_and_undo_restore_brightness_after_handoff() {
    studio(true, false)
}

#[test]
#[ignore = "packaged studio with a temporary profile and recording"]
fn layout_memory_recall_after_handoff_matches_the_recording() {
    studio(true, true)
}

fn studio(linked: bool, memory: bool) {
    let (dir, _, mut p) = prepare(if memory {
        "layout-memory-ui"
    } else if linked {
        "place-fade-ui"
    } else {
        "place-ui"
    });
    let _cleanup = background::Cleanup;
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "private-live-layout".into());
    scene.background = [10, 35, 78];
    scene.add(Input::Solid { rgb: [207, 40, 25] }).unwrap();
    deck.scenes[0] = scene.clone();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    begin(&mut p, &editor);
    p.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    let initial = wait(run(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
    });
    let session = initial["session_id"].as_str().unwrap();
    let check = |p: &Panel, revision: u64, bounds: Rect| {
        let s = wait(run(p), |s| {
            let v = &s["scene"]["placement"];
            v["revision"] == revision && v["pending"] == false && v["views"][0]["remaining_ms"] == 0
        });
        let status: Status = serde_json::from_value(s["scene"]["placement"].clone()).unwrap();
        assert_eq!(status.views.len(), 1);
        assert_eq!(status.views[0].current, bounds);
        assert_eq!(s["session_id"], session);
        assert_eq!(s["scene"]["version"], 0);
    };
    for label in [
        "现场布局",
        "左上角",
        "核对布局调整…",
        "返回布局设置",
        "放弃布局草稿",
    ] {
        click(&mut p, &mut editor, label);
    }
    check(&p, 0, Rect::FULL);
    if memory {
        for label in ["本次出场的布局记忆", "保存布局 A…", "取消记忆操作"] {
            click(&mut p, &mut editor, label);
        }
        assert_eq!(
            run(&p).state().snapshot["scene"]["layout_memory"]["revision"],
            0
        );
        for label in ["保存布局 A…", "确认保存布局 A"] {
            click(&mut p, &mut editor, label);
        }
        wait(run(&p), |s| s["scene"]["layout_memory"]["revision"] == 1);
        check(&p, 0, Rect::FULL);
    }
    if linked {
        click(&mut p, &mut editor, "降到一半");
    }
    for label in ["右下角", "核对布局调整…"] {
        click(&mut p, &mut editor, label);
    }
    check(&p, 0, Rect::FULL);
    click(&mut p, &mut editor, "确认调整播出布局");
    let target = Rect {
        x: 650,
        y: 650,
        w: 300,
        h: 300,
    };
    check(&p, 1, target);
    let s = run(&p).state().snapshot;
    assert_eq!(s["scene"]["placement_levels"]["undo_levels"], linked);
    assert_eq!(
        s["scene"]["layer_mix"]["rows"][0]["landscape"]["target"],
        if linked { 50 } else { 100 }
    );
    assert_eq!(editor.ready().unwrap(), &scene);
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(600));
    let mut p = background::reopen(&mut editor);
    p.open = true;
    check(&p, 1, target);
    if memory {
        for label in [
            "现场布局",
            "本次出场的布局记忆",
            "保存布局 B…",
            "确认保存布局 B",
        ] {
            click(&mut p, &mut editor, label);
        }
        wait(run(&p), |s| s["scene"]["layout_memory"]["revision"] == 2);
        for label in ["立即到位", "调用布局 A…", "取消记忆操作", "调用布局 A…"]
        {
            click(&mut p, &mut editor, label);
        }
        check(&p, 1, target);
        click(&mut p, &mut editor, "确认调用布局 A");
    } else {
        for label in [
            "现场布局",
            "撤回上次布局",
            "立即到位",
            "核对布局调整…",
            "确认调整播出布局",
        ] {
            click(&mut p, &mut editor, label);
        }
    }
    check(&p, 2, Rect::FULL);
    assert_eq!(
        run(&p).state().snapshot["scene"]["layer_mix"]["rows"][0]["landscape"]["target"],
        100
    );
    if memory {
        thread::sleep(Duration::from_millis(680));
        for label in [
            "本次出场的布局记忆",
            "600 ms",
            "调用布局 B…",
            "确认调用布局 B",
        ] {
            click(&mut p, &mut editor, label);
        }
        check(&p, 3, target);
        assert_eq!(
            run(&p).state().snapshot["scene"]["layer_mix"]["rows"][0]["landscape"]["target"],
            50
        );
        assert_eq!(editor.ready().unwrap(), &scene);
    }
    thread::sleep(Duration::from_millis(950));
    stop(&mut p);
    let mut data = Vec::new();
    orange_sessions::export(&background::root(), 1, session, &mut data).unwrap();
    let raw = std::str::from_utf8(&data).unwrap();
    assert!(!raw.contains("private-live-layout"));
    let events = raw
        .lines()
        .filter_map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            v.get("placement")
                .map(|e| serde_json::from_value::<Position>(e.clone()).unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(events.len(), if memory { 3 } else { 2 });
    assert!(!raw.contains("layout_memory"));
    let levels = raw
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .unwrap()
                .get("layer_mix")
                .cloned()
        })
        .collect::<Vec<_>>();
    assert_eq!(levels.len(), if linked { events.len() } else { 0 });
    if linked {
        assert_eq!(levels[0]["changes"][0]["landscape"], 50);
        assert_eq!(levels[1]["changes"][0]["landscape"], 100);
        for (m, p) in levels.iter().zip(&events) {
            assert_eq!(m["sample_48k"], p.sample_48k);
        }
    }
    assert_eq!(events[0].duration_ms, 300);
    assert_eq!(events[0].changes[0].goal, Goal::Fixed { bounds: target });
    assert_eq!(events[1].duration_ms, 0);
    assert_eq!(events[1].changes[0].goal, Goal::Authored {});
    let movies = movies(&dir);
    assert_eq!(movies.len(), 1);
    let decoded = crate::production::tests::placement::decode(
        &movies[0],
        orange_program::video::Rate::Fps25,
        false,
    );
    let colour = |sample: u64, x: usize, y: usize| {
        let offset = ((sample / 1920) as usize * 320 * 180 + y * 320 + x) * 3;
        decoded.rgb[offset]
    };
    let at = events[0].sample_48k + 24000;
    assert!(colour(events[0].sample_48k - 14400, 40, 20) > 160);
    assert!(colour(at, 40, 20) < 40);
    let moved_red = colour(at, 250, 140);
    if linked {
        assert!((93..=124).contains(&moved_red), "red channel {moved_red}");
    } else {
        assert!(moved_red > 160);
    }
    assert!(colour(events[1].sample_48k + 24000, 40, 20) > 160);
    if memory {
        assert_eq!(events[2].duration_ms, 600);
        assert_eq!(levels[2]["changes"][0]["landscape"], 50);
        let at = events[2].sample_48k + 38400;
        assert!(colour(at, 40, 20) < 40);
        assert!((93..=124).contains(&colour(at, 250, 140)));
    }
    eprintln!(
        "Placement desk evidence {}",
        json!({"memory":memory,"events":events,"levels":levels,"moved_red":moved_red,"frames":decoded.counts[0],
        "cancelled_review_excluded":true,"draft_preserved":true,"reattached":true,"decoded":true})
    );
}
