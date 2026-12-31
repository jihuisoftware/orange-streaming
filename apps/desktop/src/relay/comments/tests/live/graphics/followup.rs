//! Click through the shipped pair in a room without any chat account.
use super::*;
use crate::{production::card_deck, room::RoomStore};
use std::path::Path;

pub(super) fn exercise(d: &mut Desk, r: &mut Session, initial: &Snapshot, dir: &Path) {
    let store = RoomStore::open().unwrap();
    let cards = card_deck::Panel::windows_room(&store);
    d.cards = Some((store, cards));
    for label in [
        "信息卡编排 · 0 张",
        "宠物街回应卡示例",
        "确认载入卡组",
        "保存本房间卡组",
        "信息卡编排 · 4 张",
        "观众投票",
        "从题单选题…",
        "宠物街回应题单示例",
        "确认追加题单",
        "填入本轮草稿",
        "预览投票",
        "确认上屏并开始投票",
    ] {
        d.click(r, label);
    }
    let first = visible(d, r);
    assert_eq!(first.card["poll"]["choices"], 4);
    let id = first.card["id"].clone();
    for label in ["模拟投 2", "模拟投 4", "提前结束投票"] {
        d.click(r, label);
    }
    pump(d, r, |s| s.card["id"].is_null());
    d.click(r, "预览并列加赛");
    d.click(r, "确认上屏并开始加赛");
    let runoff = visible(d, r);
    assert_ne!(runoff.card["id"], id);
    assert_eq!(
        runoff.card["poll"]["continuation"]["originals"],
        json!([2, 4])
    );
    d.click(r, "模拟投 1");
    d.click(r, "提前结束投票");
    let closed = pump(d, r, |s| s.card["id"].is_null());
    for label in ["预览领先信息卡", "返回票数", "预览领先信息卡"] {
        d.click(r, label);
    }
    assert!(r.snapshot().card["id"].is_null());
    let blank = through(&closed) + 19200;
    pump(d, r, |s| through(s) > blank + 19200);
    d.click(r, "确认领先信息卡上屏");
    let active = visible(d, r);
    let start = active.card["start_sample_48k"].as_u64().unwrap();
    assert_eq!(active.card["ticker"], "left");
    assert!(active.card["poll"].is_null() && active.card["read_aloud"].is_null());
    d.click(r, "结束本轮并返回编辑");
    let later = pump(d, r, |s| through(s) > start + 230400);
    assert_eq!(later.card["id"], active.card["id"]);
    assert_eq!(initial.scene["version"], later.scene["version"]);
    let done = pump(d, r, |s| through(s) > start + 422400);
    assert_eq!(done.card["last"], "expired");
    r.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut r.1);
    let files = movies(dir);
    assert_eq!(files.len(), 1);
    let (frames, pixels) = card_pixels(&files[0], false, 0);
    let samples = [
        pixels(blank, true),
        pixels(start + 192000, true),
        pixels(start + 403200, true),
    ];
    assert_eq!(samples[0], [0, 0]);
    assert!(samples[1][0] > 12 && samples[1][1] > 10);
    assert_eq!(samples[2], [0, 0]);
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert!(log.lost == 0 && log.answers.is_empty() && log.outputs.is_empty());
    let mut report = Vec::new();
    orange_sessions::export(&db, 1, &id, &mut report).unwrap();
    let export = String::from_utf8(report).unwrap();
    for secret in ["小红球", "豆豆", "下一站去看谁", "青豆", "card_sha256"] {
        assert!(!export.contains(secret));
    }
    println!(
        "Poll followup room {}",
        json!({"frames":frames,"counts":samples,"first_round":[0,1,0,1],"originals":[2,4],"runoff":[1,0],
        "ticker":active.card["ticker"],"start_48k":start,"duration_ms":8000,"no_automatic_display":true,"expired":true,"redacted":true})
    );
}
