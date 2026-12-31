//! Verify the independent studio uses its own saved cards and obtains fresh
//! voice approval for the exact winning text through the actual controls.
use super::*;

#[test]
#[ignore = "isolated Windows studio, matching worker, Mandarin voice and FFmpeg"]
fn poll_followup_studio_reads_only_the_separately_approved_winner() {
    let (dir, _, mut p) = prepare("poll-winner-voice");
    p.bind_room(1, &dir);
    let mut d = Deck::default();
    d.scenes[0].tone = false;
    let mut editor = Editor::with_assets(d, Ok(ImageStore::new(&dir))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    load_preview(&ctx, &mut editor, 1);
    p.open = true;
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in [
        "信息卡编排 · 0 张",
        "宠物街回应卡示例",
        "确认载入卡组",
        "保存本房间卡组",
        "信息卡编排 · 4 张",
        "投票题单",
        "宠物街回应题单示例",
        "确认追加题单",
        "投票题单",
    ] {
        click(&mut p, &mut editor, label);
        assert!(p.active.is_none());
    }
    assert_eq!(p.card_deck.saved_cards()[1].title, "豆豆");
    begin(&mut p, &editor);
    let current = |p: &Panel| p.active.as_ref().unwrap().state().snapshot;
    let start = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1100
    });
    for label in [
        "观众投票",
        "从题单选题…",
        "填入本轮草稿",
        "预览投票",
        "确认上屏并开始投票",
    ] {
        click(&mut p, &mut editor, label);
    }
    let question = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(question["card"]["poll"]["choices"], 4);
    click(&mut p, &mut editor, "模拟投 2");
    thread::sleep(Duration::from_millis(800));
    click(&mut p, &mut editor, "提前结束投票");
    wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["last"] == "hidden"
    });
    for label in [
        "预览领先信息卡",
        "同意用本机普通话公开朗读此卡正文",
        "返回票数",
        "预览领先信息卡",
        "同意用本机普通话公开朗读此卡正文",
    ] {
        click(&mut p, &mut editor, label);
        assert!(current(&p)["card"]["id"].is_null());
    }
    click(&mut p, &mut editor, "确认领先信息卡上屏并朗读");
    let winner = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(winner["card"]["ticker"], "left");
    assert_eq!(winner["card"]["read_aloud"], true);
    assert!(winner["card"]["poll"].is_null() && winner["destinations"] == json!([]));
    let at = winner["card"]["start_sample_48k"].as_u64().unwrap();
    click(&mut p, &mut editor, "结束本轮并返回编辑");
    let held = wait(p.active.as_ref().unwrap(), |s| {
        s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) > at + 120000
    });
    assert_eq!(held["card"]["id"], winner["card"]["id"]);
    click(&mut p, &mut editor, "立即撤下");
    let off = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["last"] == "hidden"
    });
    let end = off["mix"]["input_mute"]["through_48k"].as_u64().unwrap();
    wait(p.active.as_ref().unwrap(), |s| {
        s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) > end + 72000
    });
    assert_eq!(current(&p)["scene"]["version"], start["scene"]["version"]);
    stop(&mut p);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let windows = [
        (at - 38400, at - 9600, false),
        (at + 4800, at + 110400, true),
        (end + 14400, end + 57600, false),
    ];
    let peaks = crate::production::card_deck::voice_peaks(&files[0], 0, &windows);
    println!(
        "Spoken winner {}",
        json!({"windows_48k":windows,"peaks":peaks,"voice_review_reopened":true,
        "destinations":0,"early_withdrawal":true,"programme_unchanged":true})
    );
}
