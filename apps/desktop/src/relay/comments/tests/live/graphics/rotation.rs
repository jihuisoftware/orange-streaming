//! Exercise persisted Windows card decks with actual operator input, two
//! loopback receivers and a local recording from the same programme.
use super::*;
use crate::{
    production::{card_deck, tests::Receiver},
    room::RoomStore,
};
use orange_program::scene::card::{Position, deck::Edit};
use std::path::Path;

fn reopen() -> (RoomStore, card_deck::Panel) {
    let store = RoomStore::open().unwrap();
    let panel = card_deck::Panel::windows_room(&store);
    (store, panel)
}

fn inspect_deck(file: &Path, portrait: bool, origin: u64, marks: [u64; 5]) -> Value {
    let [start, held, skipped, cleared, single] = marks;
    let (frames, pixels) = card_pixels(file, portrait, origin);
    let mut samples = vec![];
    let mut clear = 0;
    for (sample, region) in [
        (start - 19200, None),
        (start + 24000, Some(false)),
        (start + 168000, None),
        (start + 216000, Some(true)),
        (start + 360000, None),
        (start + 408000, Some(false)),
        (start + 552000, None),
        (start + 600000, Some(true)),
        (start + 739200, None),
        (held + 24000, Some(false)),
        (held + 153600, Some(false)),
        (skipped + 19200, Some(true)),
        (cleared + 19200, None),
        (single + 24000, Some(false)),
        (single + 172800, None),
    ] {
        if let Some(upper) = region {
            let pair = pixels(sample, upper);
            assert!(
                pair[0] > 10 && pair[1] > 4,
                "{portrait} at {sample} {pair:?}"
            );
            assert_eq!(pixels(sample, !upper), [0, 0]);
            samples.push(pair);
        } else {
            assert_eq!(
                pixels(sample, false),
                [0, 0],
                "lower {portrait} at {sample}"
            );
            assert_eq!(pixels(sample, true), [0, 0], "upper {portrait} at {sample}");
            clear += 1;
        }
    }
    json!({"frames":frames,"portrait":portrait,"origin_48k":origin,"visible":samples,"clear":clear})
}
pub(super) fn spoken(d: &mut Desk, r: &mut Session, dir: &Path) {
    const READ: &str = "同意用本机普通话公开朗读此卡正文";
    for label in [
        "编辑上屏文字…",
        "从已审核商品或知识填入…",
        "商品 · cup · 试播杯",
        "向右滚动",
        "预览横竖屏",
        READ,
        "确认上屏并朗读",
    ] {
        d.click(r, label);
    }
    let active = visible(d, r);
    assert_eq!(active.card["read_aloud"], true);
    assert_eq!(active.card["ticker"], "right");
    let start = active.card["start_sample_48k"].as_u64().unwrap();
    pump(d, r, |s| through(s) > start + 57600);
    d.click(r, "立即撤下");
    let stop = through(&pump(d, r, |s| s.card["last"] == "hidden"));
    pump(d, r, |s| through(s) > stop + 62400);
    d.cards = Some(reopen());
    for label in [
        "信息卡编排 · 0 张",
        "添加信息卡",
        "从已审核商品或知识填入…",
        "商品 · cup · 试播杯",
        "复制选中卡",
        "保存本房间卡组",
        "核对整组轮播…",
        "下一张",
        READ,
        "上一张",
        "确认轮播并朗读所选正文",
    ] {
        d.click(r, label);
    }
    let first = visible(d, r);
    assert!(first.card["read_aloud"].is_null());
    assert_eq!(first.card["rotation"]["index"], 1);
    let quiet = through(&first);
    pump(d, r, |s| through(s) > quiet + 57600);
    d.click(r, "提前切到下一张");
    let spoken = pump(d, r, |s| s.card["rotation"]["index"] == 2);
    let second = through(&spoken);
    assert_eq!(spoken.card["read_aloud"], true);
    pump(d, r, |s| through(s) > second + 172800);
    d.click(r, "立即撤下");
    pump(d, r, |s| s.card["id"].is_null());
    d.click(r, "核对单张上屏…");
    d.click(r, "确认单张上屏");
    let single = visible(d, r);
    assert!(single.card["read_aloud"].is_null());
    let last = through(&single);
    pump(d, r, |s| through(s) > last + 72000);
    d.panel.close();
    r.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut r.1);
    let files = movies(dir);
    assert_eq!(files.len(), 1);
    let windows = [
        (start - 36000, start - 9600, false),
        (start + 4800, start + 52800, true),
        (stop + 14400, stop + 52800, false),
        (quiet + 4800, quiet + 48000, false),
        (second + 4800, second + 134400, true),
        (last + 9600, last + 57600, false),
    ];
    let peaks = card_deck::voice_peaks(&files[0], 0, &windows);
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert!(log.lost == 0 && log.answers.is_empty());
    let mut bytes = Vec::new();
    orange_sessions::export(&db, 1, &id, &mut bytes).unwrap();
    let export = String::from_utf8(bytes).unwrap();
    for secret in ["试播杯", "三百毫升", LINE] {
        assert!(!export.contains(secret));
    }
    println!(
        "Room narration evidence {}",
        json!({"peaks":peaks,"windows_48k":windows,"redacted":true,"silent_on_reopen":true})
    );
}

fn launch(d: &mut Desk, r: &Session) -> Snapshot {
    d.click(r, "核对整组轮播…");
    d.click(r, "确认开始信息卡轮播");
    assert!(r.snapshot().card["id"].is_null());
    assert!(d.cards.as_ref().unwrap().1.reviewing());
    d.click(r, "下一张");
    d.click(r, "确认开始信息卡轮播");
    let first = visible(d, r);
    assert_eq!(first.card["rotation"]["index"], 1);
    first
}
pub(super) fn exercise(
    d: &mut Desk,
    r: &mut Session,
    initial: &Snapshot,
    dir: &Path,
    sinks: &mut [Receiver],
) {
    d.cards = Some(reopen());
    for label in [
        "信息卡编排 · 0 张",
        "添加信息卡",
        "从已审核商品或知识填入…",
        "商品 · cup · 试播杯",
        "复制选中卡",
        "青绿",
        "向右滚动",
        "上方",
        "保存本房间卡组",
    ] {
        d.click(r, label);
    }
    let (store, panel) = d.cards.as_ref().unwrap();
    assert!(!panel.dirty());
    let (rev, saved) = store.card_deck().unwrap();
    let mut saved = saved.unwrap();
    assert_eq!(saved.cards.len(), 2);
    assert_eq!(saved.cards[0].title, "试播杯");
    assert_eq!(
        saved.cards[1].scroll,
        Some(orange_program::scene::ticker::Direction::Right)
    );
    assert_eq!(saved.cards[1].position, Position::Upper);
    // Apply a short timed draft from a second editor, then reopen.
    saved.rounds = 2;
    saved.gap_seconds = 1;
    for card in &mut saved.cards {
        card.seconds = 3;
    }
    let other = RoomStore::open().unwrap();
    other
        .save_card_deck(other.active_id(), rev, Some(&saved))
        .unwrap();
    d.click(r, "移除选中卡");
    d.click(r, "保存本房间卡组");
    assert!(d.cards.as_ref().unwrap().1.dirty());
    assert_eq!(other.card_deck().unwrap().1.as_ref(), Some(&saved));
    d.cards = Some(reopen());
    assert_eq!(d.cards.as_ref().unwrap().1.saved_cards(), saved.cards);
    assert!(r.snapshot().card["id"].is_null());

    let first = launch(d, r);
    let start = first.card["start_sample_48k"].as_u64().unwrap();
    d.click(r, "移除选中卡");
    d.click(r, "保存本房间卡组");
    assert_eq!(other.card_deck().unwrap().1.unwrap().cards.len(), 1);
    let second_round = pump(d, r, |s| s.card["rotation"]["round"] == 2);
    assert_eq!(second_round.card["rotation"]["total"], 2);
    pump(d, r, |s| s.card["last"] == "complete");
    pump(d, r, |s| through(s) > start + 758400);
    other
        .save_card_deck(
            other.active_id(),
            other.card_deck().unwrap().0,
            Some(&saved),
        )
        .unwrap();
    d.cards = Some(reopen());
    let running = launch(d, r);
    let held = running.card["start_sample_48k"].as_u64().unwrap();
    d.click(r, "暂停信息卡");
    let paused = pump(d, r, |s| s.card["rotation"]["paused"] == true);
    let stale = json!({"command":"edit_card_deck","session_id":r.1,"id":running.card["id"],
        "expected":running.card["rotation"]["revision"],"operation":Edit::Next});
    assert!(request(r.0.address, &r.0.token, stale).is_err());
    let later = pump(d, r, |s| through(s) > through(&paused) + 180480);
    assert_eq!(later.card["remaining_ms"], paused.card["remaining_ms"]);
    assert!(
        later.recording["duration_ms"].as_u64().unwrap()
            > paused.recording["duration_ms"].as_u64().unwrap() + 3000
    );
    d.click(r, "继续信息卡");
    pump(d, r, |s| s.card["rotation"]["paused"] == false);
    d.click(r, "提前切到下一张");
    let next = pump(d, r, |s| s.card["rotation"]["index"] == 2);
    assert_eq!(next.card["ticker"], "right");
    let skipped = through(&next);
    pump(d, r, |s| through(s) > skipped + 38400);
    d.click(r, "立即撤下");
    let hidden = pump(d, r, |s| s.card["id"].is_null());
    let cleared = through(&hidden);
    assert_eq!(hidden.card["last"], "hidden");
    pump(d, r, |s| through(s) > cleared + 38400);
    d.click(r, "核对单张上屏…");
    assert!(r.snapshot().card["id"].is_null());
    d.click(r, "确认单张上屏");
    let one = visible(d, r);
    let single = one.card["start_sample_48k"].as_u64().unwrap();
    assert!(one.card["rotation"].is_null());
    d.click(r, "清除已保存卡组…");
    d.click(r, "确认清除卡组");
    assert!(other.card_deck().unwrap().1.is_none());
    assert_eq!(r.snapshot().card["id"], one.card["id"]);
    let done = pump(d, r, |s| through(s) > single + 201600);
    assert_eq!(done.card["last"], "expired");
    assert_eq!(done.scene["version"], initial.scene["version"]);
    assert_eq!(done.destinations.len(), 2);
    for dest in &done.destinations {
        assert!(
            initial
                .destinations
                .iter()
                .any(|v| v.destination == dest.destination && v.connection == dest.connection)
        );
    }
    let raw = request(r.0.address, &r.0.token, json!({"command":"snapshot"}))
        .unwrap()
        .unwrap();
    d.panel.close();
    r.send(Action::Stop).unwrap();
    let id = std::mem::take(&mut r.1);
    for sink in sinks {
        finish(sink);
    }
    let files = movies(dir);
    assert_eq!(files.len(), 1);
    let marks = [start, held, skipped, cleared, single];
    let mut outputs = vec![inspect_deck(&files[0], false, 0, marks)];
    for (name, target, portrait) in [
        ("one.flv", "output-1", false),
        ("two.flv", "output-2", true),
    ] {
        let dest = raw["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == target)
            .unwrap();
        outputs.push(inspect_deck(
            &dir.join(name),
            portrait,
            dest["source_origin_ms"].as_u64().unwrap() * 48,
            marks,
        ));
    }
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(log.lost, 0);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let events = log
        .events
        .iter()
        .filter(|e| e.2 == "live_card")
        .map(|e| &e.3)
        .collect::<Vec<_>>();
    assert!(events.iter().any(
        |e| e.contains("信息卡轮播结束") && e.ends_with(&format!("{} ms", start / 48 + 15000))
    ));
    assert!(
        events
            .iter()
            .any(|e| e.contains("向右滚动") && e.contains("第 2/2 张"))
    );
    let mut bytes = Vec::new();
    orange_sessions::export(&db, 1, &id, &mut bytes).unwrap();
    let exported = String::from_utf8(bytes).unwrap();
    for v in [
        "试播杯",
        "三百毫升",
        "studio-check",
        first.card["id"].as_str().unwrap(),
    ] {
        assert!(!exported.contains(v));
    }
    eprintln!(
        "Room deck evidence {}",
        json!({"events":events.len(),"outputs":outputs,"first_48k":start,"end_48k":start+720000,"second_48k":held,"early_next_48k":skipped,"hidden_48k":cleared,"single_48k":single,"paused_for_48k":through(&later)-through(&paused),"paused_remaining_ms":later.card["remaining_ms"],"changed_draft_isolated":true,"stale_save_refused":true,"stale_next_refused":true,"connections_kept":true,"redacted":true})
    );
}
