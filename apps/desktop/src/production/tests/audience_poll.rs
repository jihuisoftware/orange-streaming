//! Test the entire rehearsal through the same right-hand controls as a show.
use super::*;

#[test]
#[ignore = "packaged worker and private local recording profile"]
fn rehearse_a_poll_without_destinations_and_end_it_early() {
    let (dir, _, mut p) = prepare("poll-rehearsal");
    let mut deck = Deck::default();
    deck.create(false).unwrap();
    deck.create(false).unwrap();
    deck.selected = 1;
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    assert!(p.destinations.is_empty());
    p.open = true;
    begin(&mut p, &editor);
    let first = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1200
    });
    assert_eq!(first["destinations"], json!([]));
    assert_eq!(first["card"]["poll_version"], 1);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in [
        "观众投票",
        "宠物街示例",
        "关联预览场景（可选）",
        "按场景顺序关联",
        "预览投票",
        "确认上屏并开始投票",
    ] {
        assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
        click(&mut p, &mut editor, label);
    }
    let open = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(open["card"]["poll"]["inputs"], 0);
    for label in ["模拟投 2", "模拟投 2", "模拟投 1", "提前结束投票"] {
        click(&mut p, &mut editor, label);
    }
    wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["last"] == "hidden"
    });
    assert_eq!(editor.ready().unwrap().id, 1);
    click(&mut p, &mut editor, "预览领先场景");
    assert!(editor.ready().is_none());
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            editor.edit(ui, |deck| {
                assert_eq!(deck.selected, 2);
                Ok(())
            })
        });
    });
    assert_eq!(editor.ready().unwrap().id, 2);
    assert_eq!(
        p.active.as_ref().unwrap().state().snapshot["scene"]["id"],
        1
    );
    click(&mut p, &mut editor, "预览投票结果");
    assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
    click(&mut p, &mut editor, "确认发布投票结果");
    let result = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["poll"]["counts"].is_array() && s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(result["card"]["poll"]["counts"], json!([1, 2, 0, 0]));
    assert_eq!(result["card"]["poll"]["inputs"], 0);
    assert_eq!(result["recording"]["state"], "recording");
    assert_eq!(result["scene"]["id"], 1);
    assert_eq!(result["destinations"], json!([]));
    thread::sleep(Duration::from_millis(650));
    stop(&mut p);
    assert_eq!(movies(&dir).len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"destinations":0,
        "real_chat":false,"operator_buttons":13,"preview_after_vote":2,"programme_after_vote":1,"early_finish":true,"one_recording":true,
        "review_before_both_cards":true,"starts_48k":[open["card"]["start_sample_48k"],result["card"]["start_sample_48k"]],
        "aggregate":result["card"]["poll"]});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Rehearsal {report}");
}
