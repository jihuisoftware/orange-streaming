use super::*;
use crate::{production::card_deck, room::RoomStore};
use std::path::Path;

pub(super) fn react(d: &mut Desk, r: &mut Session, dir: &Path) {
    let store = RoomStore::open().unwrap();
    let deck = card_deck::Panel::windows_room(&store);
    d.cards = Some((store, deck));
    let ready = pump(d, r, |s| s.gesture.is_some_and(|g| g.greet_ms > 0));
    for label in [
        "信息卡编排 · 0 张",
        "宠物街回应卡示例",
        "确认载入卡组",
        "保存本房间卡组",
        "信息卡编排 · 4 张",
        "关键词回应",
        "橘子 · 8 秒",
        "回应时打招呼",
        "核对关键词回应…",
        "确认本场自动显示已核对回复",
    ] {
        d.click(r, label);
        assert!(r.snapshot().card["id"].is_null());
    }
    assert_eq!(
        r.snapshot().gesture.unwrap().revision,
        ready.gesture.unwrap().revision
    );
    d.click(r, "模拟关键词 · 橘子");
    let on = pump(d, r, |s| {
        s.gesture
            .and_then(|g| g.last)
            .is_some_and(|e| e.rendered_48k.is_some())
    });
    let e = on.gesture.unwrap().last.unwrap();
    assert_eq!(e.action, orange_program::gesture::Action::Greet);
    assert_eq!(on.card["start_sample_48k"], e.sample_48k);
    assert_eq!(on.card["keyword_reply"], true);
    d.click(r, "停止关键词回应");
    let off = pump(d, r, |s| {
        s.card["id"].is_null()
            && s.gesture
                .and_then(|g| g.last)
                .is_some_and(|e| e.phase == orange_program::gesture::Phase::Cancelled)
    });
    let ended = off.gesture.unwrap().last.unwrap();
    assert_eq!(e.revision, ended.revision);
    assert_eq!(on.recording["run"], off.recording["run"]);
    assert!(ended.end_48k.unwrap() < e.sample_48k + u64::from(e.duration_ms) * 48);
    r.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut r.1);
    assert_eq!(movies(dir).len(), 1);
    let log = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &id).unwrap();
    assert!(log.lost == 0 && log.answers.is_empty() && log.recordings[0].complete);
    println!(
        "Keyword GLB evidence {}",
        json!({"action":ended,"card_start":e.sample_48k,"sealed":true,"responses":0})
    );
}

pub(super) fn exercise(d: &mut Desk, r: &mut Session, initial: &Snapshot, dir: &Path) {
    let store = RoomStore::open().unwrap();
    let deck = card_deck::Panel::windows_room(&store);
    d.cards = Some((store, deck));
    for label in [
        "信息卡编排 · 0 张",
        "宠物街回应卡示例",
        "确认载入卡组",
        "保存本房间卡组",
        "信息卡编排 · 4 张",
        "关键词回应",
        "宠物街触发词示例",
        "确认载入触发词表",
        "核对关键词回应…",
        "确认本场自动显示已核对回复",
        "下一条回应",
        "下一条回应",
        "下一条回应",
        "确认本场自动显示已核对回复",
    ] {
        d.click(r, label);
        assert!(r.snapshot().card["id"].is_null());
    }
    pump(d, r, |s| through(s) > through(initial) + 38400);
    d.click(r, "模拟关键词 · 小豆");
    let on = visible(d, r);
    let at = on.card["start_sample_48k"].as_u64().unwrap();
    assert_eq!(on.card["keyword_reply"], true);
    assert_eq!(on.card["origin"]["target"], 0);
    assert_eq!(on.card["ticker"], "left");
    assert!(on.card["read_aloud"].is_null());
    let held = pump(d, r, |s| through(s) > at + 216000);
    assert_eq!(on.card["id"], held.card["id"]);
    d.click(r, "停止关键词回应");
    let done = pump(d, r, |s| s.card["last"] == "hidden");
    let end = through(&done);
    pump(d, r, |s| through(s) > end + 48000);
    assert!(r.snapshot().card["id"].is_null());
    r.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut r.1);
    let files = movies(dir);
    assert_eq!(files.len(), 1);
    let (frames, pixels) = card_pixels(&files[0], false, 0);
    let pairs = [
        pixels(at - 19200, true),
        pixels(at + 192000, true),
        pixels(end + 24000, true),
    ];
    assert_eq!(pairs[0], [0, 0]);
    assert!(pairs[1][0] > 10 && pairs[1][1] > 5);
    assert_eq!(pairs[2], [0, 0]);
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0 && log.outputs.is_empty());
    assert_eq!(
        log.events
            .iter()
            .filter(|e| e.2 == "live_card"
                && e.3.contains("关键词回应")
                && e.3.contains("模拟回复"))
            .count(),
        2
    );
    let mut data = vec![];
    orange_sessions::export(&db, 1, &id, &mut data).unwrap();
    let report = String::from_utf8(data).unwrap();
    for word in ["豆豆", "小红球", "模拟观众", "小豆", "Doudou"] {
        assert!(!report.contains(word));
    }
    println!(
        "Keyword room {}",
        json!({"frames":frames,"upper_pixels":pairs,"start_48k":at,"hidden_by_48k":end,
        "pages":4,"alias_trigger":true,"destinations":0,"redacted":true,"explicit_stop":true})
    );
}
