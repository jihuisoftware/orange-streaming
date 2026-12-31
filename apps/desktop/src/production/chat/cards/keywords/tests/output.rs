//! Two provider streams are simulated, both RTMP listeners and the MP4 use
//! the actual local worker. The source text can never be used as the body.
use super::super::super::tests::output::card_pixels;
use super::*;
use crate::production::{
    tests::{begin, destination, finish, listen, movies, path, prepare, stop, wait},
    worker::Run,
};
use crate::relay::scenes::Editor;
use orange_program::{canvas::Canvas, scene::ImageStore};
use std::{net::TcpListener, path::Path, thread};

pub(super) fn pump(d: &mut Desk, r: &Run, ready: impl Fn(&Value) -> bool) -> Value {
    let limit = Instant::now() + Duration::from_secs(14);
    loop {
        let s = r.state().snapshot;
        d.tick(&s, r);
        if ready(&s) {
            return s;
        }
        assert!(Instant::now() < limit, "{} {}", s["card"], d.keywords.note);
        thread::sleep(Duration::from_millis(50));
    }
}
fn inspect(file: &Path, origin: u64, portrait: bool, marks: [u64; 4]) -> Value {
    let (frames, pixels) = card_pixels(file, portrait, origin);
    let [a, off, b, end] = marks;
    let mut pairs = vec![];
    for (t, upper) in [(a + 192000, true), (b + 48000, false)] {
        let n = pixels(t, upper);
        assert!(n[0] > 10 && n[1] > 4, "{t} {n:?}");
        assert_eq!(pixels(t, !upper), [0, 0]);
        pairs.push(n);
    }
    for t in [a - 19200, off + 19200, end + 19200] {
        assert_eq!(pixels(t, true), [0, 0]);
        assert_eq!(pixels(t, false), [0, 0]);
    }
    json!({"frames":frames,"portrait":portrait,"visible":pairs,"clear":3})
}

#[test]
#[ignore = "packaged worker, two local receivers, simulated chat sources and FFmpeg"]
fn keyword_deletion_and_feed_loss_withdraw_only_approved_replies() {
    let (dir, _, mut panel) = prepare("keyword-test");
    let mut deck = orange_program::scene::Deck::default();
    deck.scenes[0].layers.clear();
    deck.scenes[0].tone = false;
    deck.scenes[0].background = [6, 7, 9];
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(sockets);
    assert_ne!(a, b);
    let mut left = destination(&a, Canvas::Landscape);
    let mut right = destination(&b, Canvas::Portrait);
    left.platform = Platform::Youtube;
    right.platform = Platform::Twitch;
    panel.destinations = vec![left, right];
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        Stamp::read(s).is_some()
            && connection(s, 1).is_some()
            && connection(s, 2).is_some()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
    });
    let id = initial["session_id"].as_str().unwrap().to_owned();
    let desk = &mut panel.chat;
    let _one = connect(desk, 1);
    let two = connect(desk, 2);
    for src in desk.sources.values_mut() {
        src.reading = true;
    }
    let library = cards();
    let mut selection = select(&library);
    selection.targets.insert(2);
    selection.aliases.insert(library.rows()[0].0, "桔子".into());
    selection
        .aliases
        .insert(library.rows()[1].0, "Doudou".into());
    selection.limits.seconds = 5;
    let through = |s: &Value| s["mix"]["input_mute"]["through_48k"].as_u64().unwrap();
    let invalid = json!({"command":"show_card","edit":{"id":nonce().unwrap(),"expected":initial["card"]["revision"],
        "scene":initial["scene"]["version"],"gate":initial["standby"]["revision"],"issued_ms":initial["card"]["now_ms"],
        "origin":null,"keyword_reply":true,"spec":library.rows()[0].1}});
    assert!(run.fixture_command(invalid).is_err());
    accept(desk, 1, message("old", "prior", "橘子"));
    approve(desk, &initial, &selection, &library);
    accept(desk, 2, message("wrong", "no", "豆豆？"));
    pump(desk, run, |s| through(s) > through(&initial) + 28800);
    assert!(run.state().snapshot["card"]["id"].is_null());
    accept(desk, 1, message("private-selected", "shared", "  dOuDou  "));
    let first = pump(desk, run, |s| s["card"]["start_sample_48k"].is_u64());
    let a = first["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(first["card"]["keyword_reply"], true);
    assert_eq!(first["card"]["origin"]["target"], 1);
    assert_eq!(first["card"]["ticker"], "left");
    assert!(first["card"]["read_aloud"].is_null());
    let mut overwrite = Rule::from_card(&library.rows()[0].1, false)
        .unwrap()
        .command(
            &first,
            &Stamp::read(&first).unwrap(),
            Pin {
                row: RowId {
                    target: 1,
                    serial: 0,
                },
                link: connection(&first, 1).unwrap(),
            },
            &nonce().unwrap(),
        )
        .unwrap();
    assert!(run.fixture_command(overwrite.clone()).is_err());
    accept(desk, 2, message("busy", "other", "橘子"));
    let renewed = pump(desk, run, |s| through(s) > a + 216000);
    assert_eq!(renewed["card"]["id"], first["card"]["id"]);
    accept(desk, 1, Event::Remove("private-selected".into()));
    let hidden = pump(desk, run, |s| s["card"]["last"] == "hidden");
    let off = through(&hidden);
    pump(desk, run, |s| through(s) > off + 81600);
    let current = run.state().snapshot;
    assert!(current["card"]["id"].is_null());
    overwrite["edit"]["expected"] = current["card"]["revision"].clone();
    overwrite["edit"]["issued_ms"] = current["card"]["now_ms"].clone();
    overwrite["edit"]["read_aloud"] = json!([1]);
    assert!(run.fixture_command(overwrite).is_err());
    accept(desk, 2, message("private-second", "shared", "桔子"));
    let second = pump(desk, run, |s| s["card"]["start_sample_48k"].is_u64());
    let b = second["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(second["card"]["origin"]["target"], 2);
    assert_eq!(second["card"]["keyword_reply"], true);
    assert!(second["card"]["ticker"].is_null());
    pump(desk, run, |s| through(s) > b + 72000);
    drop(two);
    let lost = pump(desk, run, |s| s["card"]["id"].is_null());
    assert!(desk.keywords.active.is_none());
    let end = through(&lost);
    let done = pump(desk, run, |s| through(s) > end + 57600);
    assert_eq!(done["scene"]["version"], initial["scene"]["version"]);
    for target in 1..=2 {
        assert_eq!(connection(&done, target), connection(&initial, target));
        assert_eq!(
            done["destinations"][target - 1]["quality"]["skipped_frames"],
            0
        );
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let video = movies(&dir);
    assert_eq!(video.len(), 1);
    let origin = |index: usize| {
        initial["destinations"][index]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &id).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let events = log
        .events
        .iter()
        .filter(|e| e.2 == "live_card" && e.3.contains("关键词回应"))
        .count();
    assert_eq!(events, 4);
    let mut data = vec![];
    orange_sessions::export(&root, 1, &id, &mut data).unwrap();
    let export = String::from_utf8(data).unwrap();
    for private in [
        "private-",
        "shared",
        "小红球",
        "橘子",
        "豆豆",
        "studio-check",
        "dOuDou",
        "Doudou",
        "桔子",
    ] {
        assert!(!export.contains(private));
    }
    let marks = [a, off, b, end];
    let outputs = [
        inspect(&video[0], 0, false, marks),
        inspect(&dir.join("wide.flv"), origin(0), false, marks),
        inspect(&dir.join("tall.flv"), origin(1), true, marks),
    ];
    println!(
        "Keyword delivery {}",
        json!({"marks_48k":marks,"outputs":outputs,"events":events,"retries":0,"skipped":0,"redacted":true,
        "alias_matches":2,"preexisting_ignored":true,"deletion_withdrawn":true,"feed_loss_stopped":true,"occupied_rejected":true,"speech_rejected":true})
    );
}
