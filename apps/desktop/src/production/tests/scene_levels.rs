use super::*;
#[path = "scene_levels/placement.rs"]
mod layout;
use orange_program::scene::live_layers::Event;

#[test]
#[ignore = "isolated studio and local recording with packaged worker"]
fn layer_mix_panel_applies_only_on_confirmation_and_reverses_after_background_handoff() {
    let (dir, _, mut p) = prepare("layer-mix");
    let _cleanup = background::Cleanup;
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "Presentation".into());
    scene.background = [10, 35, 78];
    scene.add(Input::Solid { rgb: [200, 45, 30] }).unwrap();
    scene.layers[0].landscape.opacity = 80;
    deck.scenes[0] = scene.clone();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    begin(&mut p, &editor);
    p.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    let current = wait(run(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 420
    });
    let session = current["session_id"].as_str().unwrap();
    let check = |p: &Panel, revision: u64, level: u64| {
        let state = wait(run(p), |s| {
            let mix = &s["scene"]["layer_mix"];
            mix["revision"] == revision
                && mix["pending"] == false
                && mix["rows"][0]["landscape"]["remaining_ms"] == 0
        });
        let row = &state["scene"]["layer_mix"]["rows"][0];
        assert_eq!(state["session_id"], session);
        assert_eq!(row["landscape"]["current"], level * 100);
        assert_eq!(row["landscape"]["original"], 80);
        assert!(row["portrait"].is_null());
    };
    click(&mut p, &mut editor, "现场图层");
    click(&mut p, &mut editor, "减半");
    click(&mut p, &mut editor, "核对图层调整…");
    click(&mut p, &mut editor, "返回图层设置");
    click(&mut p, &mut editor, "放弃本次修改");
    check(&p, 0, 100);
    click(&mut p, &mut editor, "隐藏");
    click(&mut p, &mut editor, "核对图层调整…");
    click(&mut p, &mut editor, "确认调整播出图层");
    check(&p, 1, 0);
    assert_eq!(editor.ready().unwrap(), &scene);
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut editor);
    p.open = true;
    check(&p, 1, 0);
    click(&mut p, &mut editor, "现场图层");
    click(&mut p, &mut editor, "撤回上次调整");
    click(&mut p, &mut editor, "立即调整");
    click(&mut p, &mut editor, "核对图层调整…");
    click(&mut p, &mut editor, "确认调整播出图层");
    check(&p, 2, 100);
    stop(&mut p);
    let mut data = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut data).unwrap();
    let events: Vec<Event> = std::str::from_utf8(&data)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            row.get("layer_mix")
                .map(|v| serde_json::from_value(v.clone()).unwrap())
        })
        .collect();
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|e| e.valid() && e.applied));
    assert_eq!(events[0].fade_ms, 300);
    assert_eq!(events[1].fade_ms, 0);
    assert_eq!(events[1].changes[0].landscape, Some(100));
    assert!(
        orange_sessions::record(&background::root(), 1, session)
            .unwrap()
            .recordings[0]
            .complete
    );
    println!(
        "Layer desk evidence {}",
        json!({"reattached":true,"draft_preserved":true,"cancelled_review_excluded":true,"events":events})
    );
}
