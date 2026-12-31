//! Single real packaged worker, two mock inputs, two independent loopback
//! receivers. The approved question and the approved results are distinct
//! on-air actions. No vote, viewer identity or raw comment goes to the worker.
use super::*;
use crate::production::{
    chat::cards::tests::output::card_pixels,
    tests::{begin, destination, finish, listen, movies, path, prepare, stop, wait},
};
use crate::relay::scenes::Editor;
use orange_program::{
    canvas::Canvas,
    scene::{Deck, ImageStore},
};
use std::{fs, net::TcpListener, path::Path, thread};

fn pump(desk: &mut Desk, run: &Run, test: impl Fn(&Round) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(22);
    loop {
        let s = run.state().snapshot;
        desk.tick(&s, run);
        let r = desk
            .polls
            .round
            .as_ref()
            .unwrap_or_else(|| panic!("poll cancelled: {}", desk.polls.note));
        if test(r) {
            return s;
        }
        assert!(Instant::now() < until, "phase {:?}", r.phase);
        thread::sleep(Duration::from_millis(65));
    }
}
fn inspect(file: &Path, portrait: bool, origin: u64, first: u64, second: u64, third: u64) -> Value {
    let (frames, pixels) = card_pixels(file, portrait, origin);
    let mut visible = Vec::new();
    for (sample, upper) in [
        (first + 24000, false),
        (first + 9 * 48000, false),
        (third + 4 * 48000, true),
        (second + 24000, true),
    ] {
        let counts = pixels(sample, upper);
        assert!(counts[0] > 10 && counts[1] > 4, "{portrait} {counts:?}");
        assert_eq!(pixels(sample, !upper), [0, 0]);
        visible.push(counts);
    }
    for at in [first - 14400, first + 11 * 48000, second - 14400] {
        assert_eq!(pixels(at, false), [0, 0]);
        assert_eq!(pixels(at, true), [0, 0]);
    }
    json!({"portrait":portrait,"frames":frames,"origin_sample":origin,"text_and_accent_pixels":visible,"quiet_checks":3})
}

#[test]
#[ignore = "packaged worker, temporary profile and loopback FFmpeg receivers"]
fn dual_chat_moderated_poll_and_confirmed_results_reach_both_layouts() {
    let (dir, _, mut panel) = prepare("audience-poll");
    let mut deck = Deck::default();
    deck.scenes[0].layers.clear();
    deck.scenes[0].tone = false;
    deck.scenes[0].background = [6, 7, 9];
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(sockets);
    let mut left = destination(&a, Canvas::Landscape);
    left.platform = Platform::Youtube;
    let mut right = destination(&b, Canvas::Portrait);
    right.platform = Platform::Twitch;
    panel.destinations = vec![left, right];
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let s = wait(run, |s| {
        Stamp::read(s).is_some()
            && connection(s, 1).is_some()
            && connection(s, 2).is_some()
            && s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1600
    });
    let session = s["session_id"].as_str().unwrap().to_owned();
    let d = &mut panel.chat;
    let [youtube, twitch] = subscribe(d);
    let saved = super::followup::fixture();
    let mut cards = crate::production::playlist::CardLibrary::default();
    cards.update(&saved.cards);
    d.polls.form.cards.0[1] = Some(super::super::followup::Key(cards.rows()[1].0));
    d.polls.form.seconds = 10;
    let ctx = egui::Context::default();
    d.polls.preview(&ctx, &d.sources, &s).unwrap();
    assert!(s["card"]["id"].is_null());
    let mut command = Value::Null;
    d.polls
        .submit(&d.sources, &s, |v| {
            command = v.clone();
            run.try_command(v)
        })
        .unwrap();
    assert!(!command.to_string().contains("小红球"));
    let active = pump(d, run, |r| r.phase == Phase::Open);
    let first = active["card"]["start_sample_48k"].as_u64().unwrap();
    assert!(active["card"]["poll"]["counts"].is_null());
    assert_eq!(active["card"]["poll"]["inputs"], 2);
    assert!(!active.to_string().contains("下一站"));
    let mut bad = command.clone();
    bad["edit"]["expected"] = active["card"]["revision"].clone();
    bad["edit"]["issued_ms"] = active["card"]["now_ms"].clone();
    bad["edit"]["id"] = "b".repeat(32).into();
    bad["edit"]["spec"]["sources"] = json!([]);
    assert!(run.fixture_command(bad).is_err());
    youtube
        .try_send(page(vec![
            vote("shared", "shared", "1"),
            vote("again", "shared", "4"),
            vote("removed", "alternate", "2"),
            vote("another", "other", " ３ "),
            vote("other", "fourth", "2"),
            vote("normal", "person", "private-comment"),
        ]))
        .unwrap();
    for event in [
        vote("shared", "shared", "2"),
        vote("second", "private-voter", "2"),
        vote("last", "late", "4"),
    ] {
        twitch
            .try_send(Update::Twitch(Notice::Event(event)))
            .unwrap();
    }
    pump(d, run, |r| r.totals == [1, 4, 1, 1]);
    assert!(
        d.sources[&1]
            .inbox
            .pending
            .iter()
            .any(|m| m.text == "private-comment")
    );
    assert!(d.sources[&2].inbox.pending.iter().all(|m| m.text != "2"));
    youtube
        .try_send(page(vec![Event::Remove("removed".into())]))
        .unwrap();
    twitch
        .try_send(Update::Twitch(Notice::Event(Event::Ban {
            author_id: "late".into(),
            at: Utc::now(),
            seconds: None,
        })))
        .unwrap();
    pump(d, run, |r| r.totals == [1, 3, 1, 0]);
    let before = now_ms();
    let expired = pump(d, run, |r| matches!(r.phase, Phase::Draining(_)));
    assert_eq!(expired["card"]["last"], "expired");
    thread::sleep(Duration::from_millis(350));
    youtube
        .try_send(page(vec![
            text_at("delayed", "final", "3", before),
            vote("out", "outside", "4"),
        ]))
        .unwrap();
    let done = pump(d, run, |r| r.phase == Phase::Closed);
    let totals = &d.polls.round.as_ref().unwrap().totals;
    assert_eq!(totals, &[1, 3, 2, 0]);
    assert!(d.sources.values().all(|src| src.inbox.totals().is_err()));
    assert!(done["card"]["id"].is_null());
    assert_eq!(done["recording"]["state"], "recording");
    d.polls.preview(&ctx, &d.sources, &done).unwrap();
    assert!(run.state().snapshot["card"]["id"].is_null());
    d.polls
        .submit(&d.sources, &done, |v| {
            assert!(!v.to_string().contains("private-"));
            run.try_command(v)
        })
        .unwrap();
    let result = pump(d, run, |r| r.phase == Phase::Closed);
    let second = result["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(result["card"]["poll"]["counts"], json!([1, 3, 2, 0]));
    assert!(!result.to_string().contains("橘猫"));
    assert!(second >= first + 14 * 48000);
    for n in [1, 2] {
        assert_eq!(connection(&s, n), connection(&result, n));
    }
    thread::sleep(Duration::from_millis(1300));
    let before = run.state().snapshot;
    d.polls
        .preview_followup(&ctx, &d.sources, &before, &cards)
        .unwrap();
    assert_eq!(run.state().snapshot["card"]["id"], result["card"]["id"]);
    d.polls
        .submit_followup(&d.sources, &before, &cards, |cmd| {
            assert_eq!(cmd["edit"]["spec"], json!(saved.cards[1]));
            for excluded in [
                "sources",
                "counts",
                "continuation",
                "private-",
                "card_sha256",
                "read_aloud",
            ] {
                assert!(!cmd.to_string().contains(excluded));
            }
            run.try_command(cmd)
        })
        .unwrap();
    let notice = wait(run, |s| {
        s["card"]["ticker"] == "left" && s["card"]["start_sample_48k"].is_u64()
    });
    d.tick(&notice, run);
    let third = notice["card"]["start_sample_48k"].as_u64().unwrap();
    assert!(notice["card"]["poll"].is_null() && notice["card"]["origin"].is_null());
    assert_eq!(notice["scene"]["version"], s["scene"]["version"]);
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [1, 3, 2, 0]);
    d.polls.cancel(&mut d.sources, "");
    d.tick(&notice, run);
    let held = wait(run, |s| {
        s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) > third + 240000
    });
    assert_eq!(held["card"]["id"], notice["card"]["id"]);
    for n in [1, 2] {
        assert_eq!(connection(&s, n), connection(&held, n));
    }
    run.fixture_command(json!({"command":"hide_card","id":notice["card"]["id"]}))
        .unwrap();
    wait(run, |s| s["card"]["last"] == "hidden");
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &session).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let events = log
        .events
        .iter()
        .filter(|e| e.2 == "live_card")
        .map(|e| e.3.clone())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 6);
    assert!(events.iter().any(|e| e.contains("向左滚动")));
    assert!(events.iter().any(|note| note.contains("1 / 3 / 2 / 0")));
    let mut diag = Vec::new();
    orange_sessions::export(&root, 1, &session, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for private in [
        "private-",
        "shared",
        "fixture-",
        "小红球",
        "豆豆",
        "下一站",
        "橘猫",
        "studio-check",
        "127.0.0.1",
        command["edit"]["id"].as_str().unwrap(),
    ] {
        assert!(!diag.contains(private));
    }
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let origin = |i: usize| s["destinations"][i]["source_origin_ms"].as_u64().unwrap() * 48;
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"fps":25,"starts_48k":[first,second,third],"followup_separately_approved":true,"remained_after_vote_closed":true,
        "history":events,"initial":[1,4,1,1],"moderated":[1,3,1,0],"final":[1,3,2,0],"delay_window_seconds":5,
        "retries":0,"lost":0,"privacy_checked":true,"rehearsal_on_live_refused":true,"result_approval_required":true,
        "recording":inspect(&videos[0],false,0,first,second,third),
        "wide":inspect(&dir.join("wide.flv"),false,origin(0),first,second,third),
        "tall":inspect(&dir.join("tall.flv"),true,origin(1),first,second,third)});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Poll {report}");
}
