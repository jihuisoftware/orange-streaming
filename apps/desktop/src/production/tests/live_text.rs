use super::*;
use orange_program::scene::ticker::Ticker;

fn type_line(ctx: &egui::Context, p: &mut Panel, editor: &mut Editor, text: &str) {
    for events in [vec![], vec![egui::Event::Text(text.into())]] {
        let _ = ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 1850.),
                )),
                ..Default::default()
            },
            |ctx| {
                assert!(p.dock(ctx, editor, true));
                egui::CentralPanel::default().show(ctx, |_| {});
            },
        );
    }
}

#[test]
#[ignore = "disposable studio recording and native worker with background handoff"]
fn live_text_panel_reviews_new_copy_and_reopens_the_same_visit() {
    let (dir, _, mut panel) = prepare("live-text");
    let _cleanup = background::Cleanup;
    let blank = colour(&dir, 1, [0; 3]);
    let mut next = colour(&dir, 2, [75, 15, 12]);
    let mut scene = Scene::new(3, "Announcement".into());
    scene
        .add(Input::Text {
            text: "original-fixture-copy".into(),
            size: 40,
            rgb: [255; 3],
        })
        .unwrap();
    scene.layers[0].ticker = Some(Ticker {
        repeat: false,
        speed: 480,
        ..Default::default()
    });
    panel.open = true;
    begin(&mut panel, &blank);
    wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 420
    });
    run(&panel)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":scene}))
        .unwrap();
    let first = wait(run(&panel), |s| s["scene"]["version"] == 1);
    let id = first["session_id"].as_str().unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["original-fixture-copy"])
    };
    let copy = "temporary-desk-line";
    let check = |p: &Panel, rev: u64| {
        let s = wait(run(p), |s| {
            s["scene"]["texts"]["revision"] == rev && s["scene"]["texts"]["pending"] == false
        });
        assert_eq!(s["session_id"], id);
        assert!(!s.to_string().contains(copy));
        assert!(!s.to_string().contains("original-fixture-copy"));
        assert_eq!(s["scene"]["texts"]["last"]["applied"], true);
        s["scene"]["texts"]["items"][0].clone()
    };
    click(&mut panel, &mut next, "替换文字…");
    type_line(&ctx, &mut panel, &mut next, copy);
    click(&mut panel, &mut next, "核对新文字");
    click(&mut panel, &mut next, "返回修改");
    click(&mut panel, &mut next, "核对新文字");
    click(&mut panel, &mut next, "取消文字操作");
    assert_eq!(
        run(&panel).state().snapshot["scene"]["texts"]["revision"],
        0
    );
    click(&mut panel, &mut next, "替换文字…");
    type_line(&ctx, &mut panel, &mut next, copy);
    click(&mut panel, &mut next, "核对新文字");
    click(&mut panel, &mut next, "确认替换上屏");
    assert_eq!(check(&panel, 1)["custom"], true);
    click(&mut panel, &mut next, "隐藏文字");
    assert_eq!(check(&panel, 2)["hidden"], true);
    background::detach(&mut panel);
    drop(panel);
    let mut panel = background::reopen(&mut next);
    panel.open = true;
    let attached = check(&panel, 2);
    assert_eq!(attached["custom"], true);
    assert_eq!(attached["hidden"], true);
    click(&mut panel, &mut next, "重新显示…");
    click(&mut panel, &mut next, "确认显示或重播");
    assert_eq!(check(&panel, 3)["hidden"], false);
    wait(run(&panel), |s| {
        s["scene"]["texts"]["items"][0]["finished"] == json!([true, true])
    });
    click(&mut panel, &mut next, "重播文字…");
    click(&mut panel, &mut next, "确认显示或重播");
    assert_eq!(check(&panel, 4)["custom"], true);
    click(&mut panel, &mut next, "恢复原文…");
    click(&mut panel, &mut next, "确认显示本次切入时的原文");
    assert_eq!(check(&panel, 5)["custom"], false);
    stop(&mut panel);
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, id, &mut log).unwrap();
    let export = std::str::from_utf8(&log).unwrap();
    for secret in ["original-fixture-copy", copy] {
        assert!(!export.contains(secret));
    }
    let actions: Vec<_> = export
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter_map(|v| v.get("scene_text").map(|e| e["action"].clone()))
        .collect();
    assert_eq!(
        json!(actions),
        json!(["replace", "hide", "show", "show", "restore"])
    );
    println!(
        "Text desk evidence {}",
        json!({"reattached":true,"cancelled_review_excluded":true,"copy_redacted":true,"finished_both_canvases":true,"actions":actions})
    );
}
