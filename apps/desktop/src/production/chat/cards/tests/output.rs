//! Two mocked chat targets, a private recording and two independent
//! listeners. The programme has no avatar, speech engine or model.
mod ticker;
use super::*;
use crate::production::{
    Platform,
    tests::{begin, destination, finish, listen, movies, path, prepare, stop, wait},
};
use crate::relay::scenes::Editor;
use orange_program::{
    canvas::Canvas,
    scene::{Deck, ImageStore},
};
use std::{fs, net::TcpListener, path::Path, process::Command, thread};

fn shown(run: &Run, rev: u64) -> Value {
    wait(run, |s| {
        s["card"]["revision"] == rev && s["card"]["start_sample_48k"].is_u64()
    })
}

fn confirm(desk: &mut Desk, s: &Value, ctx: &egui::Context, run: &Run) -> Value {
    desk.cards.draft.as_mut().unwrap().review(ctx, s).unwrap();
    let mut send = Value::Null;
    desk.cards
        .submit(&desk.sources, s, |cmd| {
            send = cmd.clone();
            run.try_command(cmd)
        })
        .unwrap();
    send
}

fn manual(desk: &mut Desk, seconds: u16) {
    desk.cards.draft = Some(Draft::new(
        Spec {
            title: "公告".into(),
            text: "Preview only 直播信息".into(),
            seconds,
            ..Default::default()
        },
        None,
    ));
}

fn pump_for(desk: &mut Desk, run: &Run, ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        let s = run.state().snapshot;
        desk.tick(&s, run);
        thread::sleep(Duration::from_millis(55));
    }
}

// Inspect the two safe areas independently. The programme is otherwise
// dark. Count bright glyphs and saturated accents, not just a changed frame.
pub(crate) fn card_pixels(
    file: &Path,
    portrait: bool,
    origin: u64,
) -> (usize, impl Fn(u64, bool) -> [usize; 2]) {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let raw =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-xerror", "-i"])
            .arg(file)
            .args([
                "-an",
                "-vf",
                &format!("scale={w}:{h}:flags=area"),
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
    assert!(raw.status.success());
    let stride = w * h * 3;
    let frames = raw.stdout.len() / stride;
    let counts = move |sample: u64, upper: bool| {
        let i = ((sample - origin) / 1920) as usize;
        let (from, to) = if upper {
            (h / 5, h * 45 / 100)
        } else {
            (h * 52 / 100, h * 78 / 100)
        };
        let frame = &raw.stdout[i * stride..(i + 1) * stride];
        let area = &frame[from * w * 3..to * w * 3];
        let mut white = 0;
        let mut accent = 0;
        for &[r, g, b] in area.as_chunks::<3>().0 {
            if r > 110 && g > 110 && b > 110 {
                white += 1;
            }
            if (upper && g > 105 && g > r.saturating_add(48))
                || (!upper && r > 140 && r > b.saturating_add(64))
            {
                accent += 1;
            }
        }
        [white, accent]
    };
    (frames, counts)
}

// This fixture runs at 25 fps. The next operator action may be accepted
// less than 200 ms after expiry. Check every intervening programme frame
// and leave the new card's first frame to its own visibility checks.
fn expired_frames(first: u64, second: u64) -> impl ExactSizeIterator<Item = u64> {
    let expiry = first + 3 * 48000;
    assert!(second > expiry);
    assert_eq!((second - expiry) % 1920, 0);
    (0..((second - expiry) / 1920) as usize).map(move |i| expiry + i as u64 * 1920)
}

#[test]
fn expiry_samples_stop_before_a_newly_approved_card() {
    assert_eq!(
        expired_frames(74880, 222720).collect::<Vec<_>>(),
        [218880, 220800]
    );
    assert!(expired_frames(74880, 232320).any(|at| at == 228480));
}

fn inspect(file: &Path, portrait: bool, origin: u64, marks: [u64; 4]) -> Value {
    let (frames, counts) = card_pixels(file, portrait, origin);
    let mut samples = vec![];
    for (n, start) in marks.into_iter().enumerate() {
        let upper = n == 1 || n == 3;
        let at = start + 24000;
        let found = counts(at, upper);
        assert!(
            found[0] > 10 && found[1] > 4,
            "{n} portrait={portrait} {found:?}"
        );
        assert_eq!(counts(at, !upper), [0, 0]);
        samples.push(found);
    }
    let gap = expired_frames(marks[0], marks[1]);
    let checked = gap.len();
    for at in gap {
        for upper in [true, false] {
            assert_eq!(
                counts(at, upper),
                [0, 0],
                "graphic after expiry at {at}, upper={upper}, portrait={portrait}"
            );
        }
    }
    let quiet = [
        marks[0] - 9600,
        marks[1] + 148800,
        marks[2] - 9600,
        marks[3] - 9600,
        marks[3] + 168000,
    ];
    for (i, at) in quiet.into_iter().enumerate() {
        // The second card is still pinned at 3.1 s because the controller
        // renews it. The fourth has no renewal and must disappear.
        let visible = counts(at, true)[0] + counts(at, false)[0];
        if i == 1 {
            assert!(visible > 10);
        } else {
            assert_eq!(visible, 0, "unexpected graphic {i} {at}");
        }
    }
    json!({"portrait":portrait,"frames":frames,"origin_sample":origin,"text_and_accent_pixels":samples,"quiet_checks":4+checked,"expiry_frames":checked,"renewed_after_three_seconds":true})
}

#[test]
#[ignore = "packaged local worker, system text font and two local FFmpeg listeners"]
fn manual_and_moderated_cards_share_the_programme_clock() {
    live_cards(false, false)
}

#[test]
#[ignore = "packaged worker and two local FFmpeg receivers"]
fn muting_a_viewer_retires_exactly_their_live_comment_card() {
    live_cards(true, false)
}

#[test]
#[ignore = "packaged worker, isolated studio and two local FFmpeg receivers"]
fn on_screen_replies_follow_one_viewer_and_never_start_speech() {
    live_cards(true, true)
}

fn live_cards(mute: bool, reply: bool) {
    let (dir, _, mut panel) = prepare(if reply {
        "screen-replies"
    } else if mute {
        "muted-cards"
    } else {
        "live-cards"
    });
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
    let ctx = egui::Context::default();
    let desk = &mut panel.chat;
    let _one = connect(desk, 1);
    let _two = connect(desk, 2);
    manual(desk, 3);
    let first = confirm(desk, &initial, &ctx, run);
    let one = shown(run, 1);
    desk.tick(&one, run);
    // An old revision cannot restart the duration on the same or a different card.
    let mut replay = first.clone();
    replay["edit"]["id"] = "a".repeat(32).into();
    replay["edit"]["issued_ms"] = one["card"]["now_ms"].clone();
    run.send(replay);
    let expired = wait(run, |s| s["card"]["last"] == "expired");
    assert_eq!(expired["card"]["revision"], 2);
    let pin = |target| RowId { target, serial: 0 };
    use orange_program::team::shortlist::Change;
    assert!(desk.reorder(pin(2), Change::Add));
    assert!(desk.reorder(pin(1), Change::Add));
    assert!(desk.reorder(pin(1), Change::First));
    assert_eq!(desk.shortlist(), [pin(1), pin(2)]);
    assert_eq!(run.state().snapshot["card"]["revision"], 2);
    for label in ["多人同问", "查看原文"] {
        assert!(desk.click_question(&ctx, &expired, label, 0).is_none());
    }
    assert_eq!(run.state().snapshot["card"]["revision"], 2);
    assert!(desk.cards.draft.is_none());
    use crate::production::chat::AudienceAction;
    let label = if reply {
        "回复上屏"
    } else {
        "编辑上屏"
    };
    let chosen = match desk.click_question(&ctx, &expired, label, 0) {
        Some((id, AudienceAction::ReplyCard)) if reply => {
            desk.cards.reply(&desk.sources, &expired, id).unwrap();
            id
        }
        Some((id, AudienceAction::Card)) if !reply => {
            desk.cards.select(&desk.sources, &expired, id).unwrap();
            id
        }
        _ => panic!("missing selection from repeated questions"),
    };
    assert_eq!(chosen, desk.shortlist()[0]);
    let draft = desk.cards.draft.as_mut().unwrap();
    draft.spec.position = Position::Upper;
    draft.spec.accent = Accent::Jade;
    if reply {
        assert_eq!(draft.reply_to.as_deref(), Some("private-question"));
        assert!(draft.spec.text.is_empty());
        draft.spec.text = "Available in orange.".into();
    } else {
        draft.spec.text = "Which colour is available?".into();
    }
    let approved = confirm(desk, &expired, &ctx, run);
    assert!(!approved.to_string().contains("private-"));
    assert!(!desk.sources[&1].inbox.pending[0].screen_reply);
    let two = shown(run, 3);
    desk.tick(&two, run);
    assert_eq!(two["card"]["reply"] == true, reply);
    assert_eq!(desk.sources[&1].inbox.pending[0].screen_reply, reply);
    assert!(!desk.sources[&2].inbox.pending[0].screen_reply);
    assert!(!two.to_string().contains("Available in orange"));
    assert_eq!(
        two["card"]["origin"]["connection"],
        connection(&initial, 1).unwrap()
    );
    assert!(!two.to_string().contains("Which colour"));
    run.send(json!({"command":"hide_card","id":first["edit"]["id"]}));
    if mute {
        desk.begin_mute(pin(2), &two);
        desk.confirm_mute(&two).unwrap();
    } else {
        desk.sources.get_mut(&2).unwrap().inbox.apply(
            vec![Event::Remove("fixture-id".into())],
            0,
            now(),
        );
    }
    pump_for(desk, run, 3650);
    assert_eq!(desk.shortlist(), [pin(1)]);
    assert_eq!(run.state().snapshot["card"]["id"], approved["edit"]["id"]);
    if mute {
        let state = run.state().snapshot;
        desk.begin_mute(pin(1), &state);
        desk.confirm_mute(&state).unwrap();
        assert!(
            desk.sources[&1].inbox.mutes().len() == 1 && desk.sources[&2].inbox.mutes().len() == 1
        );
    } else {
        desk.sources.get_mut(&1).unwrap().inbox.apply(
            vec![Event::Remove("fixture-id".into())],
            0,
            now(),
        );
    }
    desk.tick(&run.state().snapshot, run);
    wait(run, |s| s["card"]["last"] == "hidden");
    assert!(desk.shortlist().is_empty());
    pump_for(desk, run, 450);
    manual(desk, 0);
    confirm(desk, &run.state().snapshot, &ctx, run);
    let three = shown(run, 5);
    pump_for(desk, run, 800);
    run.send(
        json!({"command":"set_standby","expected":three["standby"]["revision"],"active":true}),
    );
    let cover = wait(run, |s| {
        s["card"]["last"] == "covered" && s["standby"]["pending"] == false
    });
    run.send(json!({"command":"set_standby","active":false,"expected":cover["standby"]["revision"],"scene_version":cover["scene"]["version"]}));
    wait(run, |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    pump_for(desk, run, 550);
    assert!(run.state().snapshot["card"]["id"].is_null());
    let src = desk.sources.get_mut(&1).unwrap();
    src.inbox.apply(
        vec![Event::Text {
            id: "fixture-next".into(),
            author_id: "fixture-user".into(),
            author: "fixture-name".into(),
            text: "fixture-body".into(),
            at: chrono::Utc::now(),
        }],
        src.start,
        now(),
    );
    let s = run.state().snapshot;
    let final_row = RowId {
        target: 1,
        serial: 1,
    };
    if reply {
        desk.cards.reply(&desk.sources, &s, final_row).unwrap();
        desk.cards.draft.as_mut().unwrap().spec.text = "The next stop is the cat.".into();
    } else {
        desk.cards.select(&desk.sources, &s, final_row).unwrap();
    }
    let draft = desk.cards.draft.as_mut().unwrap();
    draft.spec.position = Position::Upper;
    draft.spec.accent = Accent::Jade;
    confirm(desk, &s, &ctx, run);
    let four = shown(run, 7);
    let done = wait(run, |s| s["card"]["last"] == "controller_lost");
    thread::sleep(Duration::from_millis(1100));
    for target in [1, 2] {
        assert_eq!(connection(&initial, target), connection(&done, target));
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let marks = [one, two, three, four].map(|v| v["card"]["start_sample_48k"].as_u64().unwrap());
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
    let cards = log.events.iter().filter(|e| e.2 == "live_card").count();
    assert_eq!(cards, 8);
    assert_eq!(
        log.events
            .iter()
            .filter(|e| e.2 == "live_card" && e.3.contains("主播回复"))
            .count(),
        if reply { 4 } else { 0 }
    );
    let mut diag = Vec::new();
    orange_sessions::export(&root, 1, &id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for content in [
        "private-",
        "fixture-",
        "Preview only",
        "Which colour",
        "Available in orange",
        "The next stop is the cat",
        "studio-check",
        "127.0.0.1",
        approved["edit"]["id"].as_str().unwrap(),
    ] {
        assert!(!diag.contains(content));
    }
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"fps":25,"local_mute":mute,"reply":reply,"starts_48k":marks,"events":cards,"role":false,"model":false,
        "retries":0,"lost":0,"withdrawal_scoped":true,"shortlist_scoped":true,"grouped_accounts":2,"grouped_original_selected":true,"cleared_on_cover":true,"controller_expired":true,"privacy_checked":true,
        "recording":inspect(&video[0],false,0,marks),"wide":inspect(&dir.join("wide.flv"),false,origin(0),marks),"tall":inspect(&dir.join("tall.flv"),true,origin(1),marks)});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    if reply {
        println!("Screen reply evidence {report}");
    } else if mute {
        println!("Mute card evidence {report}");
    } else {
        println!("Live cards {report}");
    }
}

#[test]
#[ignore = "packaged scene recorder with two local MP4 parts"]
fn rehearsal_card_records_only_after_review_and_dies_on_pause() {
    rehearsal_card(false)
}

#[test]
#[ignore = "packaged worker and two MP4 parts in a disposable profile"]
fn rehearsal_reply_expires_on_pause_and_cannot_be_replayed() {
    rehearsal_card(true)
}

fn rehearsal_card(reply: bool) {
    let (dir, _, mut panel) = prepare(if reply {
        "practice-reply"
    } else {
        "practice-card"
    });
    let mut deck = Deck::default();
    deck.scenes[0].layers.clear();
    deck.scenes[0].tone = false;
    deck.scenes[0].background = [6, 7, 9];
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["card"]["practice"]["link"].is_i64()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1200
    });
    let desk = &mut panel.chat;
    desk.tick(&initial, run);
    desk.sources
        .get_mut(&0)
        .unwrap()
        .simulate("本地模拟问题")
        .unwrap();
    let id = RowId {
        target: 0,
        serial: 0,
    };
    if reply {
        desk.cards.reply(&desk.sources, &initial, id).unwrap();
        let draft = desk.cards.draft.as_mut().unwrap();
        assert_eq!(draft.spec.title, "模拟回复");
        assert!(draft.spec.text.is_empty());
        draft.spec.text = "下一站是猫咪小屋。".into();
    } else {
        desk.cards.select(&desk.sources, &initial, id).unwrap();
        assert_eq!(desk.cards.draft.as_ref().unwrap().spec.title, "模拟提问");
    }
    let draft = desk.cards.draft.as_mut().unwrap();
    draft.spec.position = Position::Upper;
    draft.spec.accent = Accent::Jade;
    draft.spec.seconds = 25;
    assert!(run.state().snapshot["card"]["id"].is_null());
    let mut replay = confirm(desk, &initial, &egui::Context::default(), run);
    let visible = shown(run, 1);
    let start = visible["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(visible["card"]["origin"]["target"], 0);
    assert_eq!(visible["card"]["reply"] == true, reply);
    assert!(!replay.to_string().contains("本地模拟问题") || !reply);
    assert!(!visible.to_string().contains("本地模拟问题"));
    pump_for(desk, run, 1300);
    // No desktop tick after this point until the worker itself revokes the card.
    let rec = visible["recording"]["run"].clone();
    run.send(json!({"command":"pause_recording","paused":true,"expected_run":rec}));
    wait(run, |s| {
        s["recording"]["state"] == "paused"
            && s["card"]["id"].is_null()
            && s["card"]["practice"].is_null()
    });
    run.send(json!({"command":"pause_recording","paused":false,"expected_run":rec}));
    let resumed = wait(run, |s| {
        s["recording"]["parts"] == 2 && s["card"]["practice"]["link"].is_i64()
    });
    assert_ne!(
        resumed["card"]["practice"]["link"],
        initial["card"]["practice"]["link"]
    );
    desk.tick(&resumed, run);
    assert!(desk.rows().is_empty());
    replay["edit"]["id"] = "b".repeat(32).into();
    replay["edit"]["issued_ms"] = resumed["card"]["now_ms"].clone();
    replay["edit"]["expected"] = resumed["card"]["revision"].clone();
    assert!(run.fixture_command(replay).is_err());
    pump_for(desk, run, 1250);
    assert!(run.state().snapshot["card"]["id"].is_null());
    stop(&mut panel);
    let files = movies(&dir);
    assert_eq!(files.len(), 2);
    let (first, area) = card_pixels(&files[0], false, 0);
    let (second, after) = card_pixels(&files[1], false, 0);
    let before = area(start - 24000, true);
    let on = area(start + 24000, true);
    let clear = after(24000, true);
    assert_eq!(before, [0, 0]);
    assert!(on[0] > 10 && on[1] > 4, "{on:?}");
    assert_eq!(clear, [0, 0]);
    eprintln!(
        "Rehearsal card evidence {}",
        json!({"reply":reply,"frames":[first,second],"before":before,
        "visible":on,"resumed":clear,"stale_edit_rejected":true,"start_sample":start})
    );
}
