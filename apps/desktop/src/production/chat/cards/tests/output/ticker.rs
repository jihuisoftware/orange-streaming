//! Compare motion, fixed label, expiry, moderation and clean output on a real
//! scene programme. Only the chat source and artwork are synthetic.
use super::*;
use orange_program::video::Rate;

fn inspect(
    file: &Path,
    rate: Rate,
    portrait: bool,
    clean: bool,
    origin: u64,
    starts: [u64; 2],
    off: u64,
) -> Value {
    let (w, h) = if portrait {
        (270usize, 480usize)
    } else {
        (480, 270)
    };
    let raw =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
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
    let step = rate.samples() as u64;
    let origin = (origin + step / 2) / step * step;
    let frames = raw.stdout.chunks_exact(w * h * 3);
    assert!(frames.remainder().is_empty() && frames.len() > 100);
    let mut marks = [[None; 3]; 2];
    let mut after = 0;
    let count = frames.len();
    for (i, frame) in frames.enumerate() {
        let time = origin + i as u64 * step;
        if clean || time < starts[0] || time >= off + 9600 {
            assert!(frame.iter().all(|&c| c < 65), "unexpected pixels at {time}");
            if time >= off + 9600 {
                after += 1;
            }
            continue;
        }
        for (pass, &at) in starts.iter().enumerate() {
            for (index, t) in [48000, 96000, 144000].into_iter().enumerate() {
                if time != at + t {
                    continue;
                }
                let mut n = 0;
                let mut sum = 0;
                let mut badge = 0;
                for (j, &[r, g, b]) in frame.as_chunks::<3>().0.iter().enumerate() {
                    if r > 130 && g > 130 && b > 130 {
                        n += 1;
                        sum += j % w;
                    }
                    if g > 145 && g > r.saturating_add(65) && j % w < w / 4 {
                        badge += 1;
                    }
                }
                assert!(
                    n > 15 && badge > 35,
                    "missing ticker at {time}: {n}, {badge}"
                );
                marks[pass][index] = Some(sum / n);
            }
        }
    }
    assert!(after >= 6);
    if !clean {
        for (i, row) in marks.iter().enumerate() {
            let [a, b, c] = row.map(Option::unwrap);
            assert!(
                if i == 0 {
                    a > b && b > c
                } else {
                    a < b && b < c
                },
                "pass {i} {row:?}"
            );
            assert!(a.abs_diff(c) > w / 4);
        }
    }
    json!({"portrait":portrait,"clean":clean,"frames":count,"centres_px":marks,"width":w,"clear_after":after})
}

enum Scenario {
    Moderated,
    Disconnect,
    Saved,
}

// Reuse the same card in two programmes. First run it in a mixed deck,
// then take a scene with a delayed copy moving in the other direction.
fn saved_passes(run: &Run, scene: &orange_program::scene::Scene) -> ([u64; 2], u64) {
    use orange_program::scene::{card::deck::Deck as Cards, transition::Transition};
    let s = run.state().snapshot;
    assert_eq!(s["card"]["deck_tickers"], true);
    let stamp = Stamp::read(&s).unwrap();
    let mut spec = Spec {
        title: "公告".into(),
        text: "MMMMMM".into(),
        accent: Accent::Jade,
        seconds: 4,
        scroll: Some(Direction::Left),
        ..Default::default()
    };
    let cards = Cards {
        cards: vec![
            spec.clone(),
            Spec {
                text: "Private still".into(),
                seconds: 3,
                ..Default::default()
            },
        ],
        gap_seconds: 1,
        ..Default::default()
    };
    let wire = serde_json::to_vec(&cards).unwrap();
    let deck = Cards::from_json(&wire).unwrap();
    run.fixture_command(json!({"command":"show_card","edit":{
        "id":nonce().unwrap(),"scene":stamp.scene,"gate":stamp.gate,"expected":stamp.version,
        "issued_ms":s["card"]["now_ms"],"origin":null,"spec":deck}}))
        .unwrap();
    let first = shown(run, 1);
    assert_eq!(first["card"]["ticker"], "left");
    let start = first["card"]["start_sample_48k"].as_u64().unwrap();
    let gap = wait(run, |s| s["card"]["rotation"]["gap"] == true);
    assert!(gap["card"]["ticker"].is_null());
    let still = wait(run, |s| s["card"]["rotation"]["index"] == 2);
    assert!(still["card"]["ticker"].is_null());
    let s = wait(run, |s| s["card"]["last"] == "complete");
    spec.scroll = Some(Direction::Right);
    let item = json!({"scene":scene,"captures":scene.bindings(),"transition":Transition::default(),
        "hold":{"kind":"seconds","seconds":7},"cue":{"card":1,"delay_seconds":1}});
    run.fixture_command(json!({"command":"start_playlist","playlist":{
        "items":[item],"rounds":1,"expected":s["scene"]["version"],"gate":s["standby"]["revision"],
        "prior":0,"automatic":0,"cards":[spec],"card_epoch":s["scene"]["card_sync"]["epoch"]}}))
        .unwrap();
    let active = wait(run, |s| s["scene"]["playlist"]["card"]["visible"] == true);
    let cue = &active["scene"]["playlist"]["card"];
    assert_eq!(cue["ticker"], "right");
    let due = cue["due_sample_48k"].as_u64().unwrap();
    let off = due + 4 * 48000;
    wait(run, |s| {
        s["scene"]["playlist"]["card"].is_null()
            && s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) >= off
    });
    ([start, due], off)
}

fn trial(rate: Rate, scenario: Scenario) -> Value {
    let disconnect = matches!(scenario, Scenario::Disconnect);
    let saved = matches!(scenario, Scenario::Saved);
    let (dir, _, mut panel) = prepare(&format!("live-ticker-{disconnect}-{saved}-{}", rate.fps()));
    let mut deck = Deck::default();
    deck.scenes[0].layers.clear();
    deck.scenes[0].tone = false;
    deck.scenes[0].background = [6, 7, 9];
    let scene = deck.scenes[0].clone();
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
    panel.profile.rate = rate;
    panel.recording.as_mut().unwrap().clean = true;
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
    let _connections = (!saved).then(|| [connect(desk, 1), connect(desk, 2)]);
    assert_eq!(initial["card"]["ticker_version"], 1);
    if disconnect {
        desk.cards
            .select(
                &desk.sources,
                &initial,
                RowId {
                    target: 2,
                    serial: 0,
                },
            )
            .unwrap();
        let draft = desk.cards.draft.as_mut().unwrap();
        draft.spec.text = "A public question".into();
        draft.direction = Some(Direction::Left);
        let displayed = confirm(desk, &initial, &ctx, run);
        let on = shown(run, 1);
        assert_eq!(on["card"]["id"], displayed["edit"]["id"]);
        assert_eq!(on["card"]["origin"]["target"], 2);
        pump_for(desk, run, 850);
        // Stop the origin without asking the desk to retire its lease.
        // The worker must clear that ticker while the other receiver runs.
        run.fixture_command(json!({"command":"set_enabled","id":"target-2","enabled":false}))
            .unwrap();
        let clear = wait(run, |s| s["card"]["last"] == "source_lost");
        assert!(clear["card"]["id"].is_null());
        assert_eq!(connection(&clear, 1), connection(&initial, 1));
        assert!(connection(&clear, 2).is_none());
        let at = clear["mix"]["input_mute"]["through_48k"].as_u64().unwrap();
        let start = on["card"]["start_sample_48k"].as_u64().unwrap();
        assert!(at < start + 3 * 48000);
        thread::sleep(Duration::from_millis(750));
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let origin = initial["destinations"][0]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        let file = dir.join("wide.flv");
        let (_, pixels) = card_pixels(&file, false, origin);
        assert!(pixels(start + 38400, false)[1] > 5);
        assert_eq!(pixels(at + 19200, false), [0, 0]);
        return json!({"reason":"source_lost","healthy_connection_preserved":true,
            "start_48k":start,"hidden_by_48k":at,"clear_pixels_checked":true});
    }
    let (marks, off) = if saved {
        saved_passes(run, &scene)
    } else {
        let mut marks = [0; 2];
        for (i, direction) in [Direction::Left, Direction::Right].into_iter().enumerate() {
            let s = run.state().snapshot;
            if i == 0 {
                manual(desk, 4);
            } else {
                desk.cards
                    .reply(
                        &desk.sources,
                        &s,
                        RowId {
                            target: 1,
                            serial: 0,
                        },
                    )
                    .unwrap();
            }
            let draft = desk.cards.draft.as_mut().unwrap();
            draft.spec.text = "MMMMMM".into();
            draft.spec.seconds = 4;
            draft.spec.accent = Accent::Jade;
            draft.direction = Some(direction);
            let cmd = confirm(desk, &s, &ctx, run);
            assert!(!cmd.to_string().contains("private-"));
            let on = shown(run, 1 + 2 * i as u64);
            assert_eq!(on["card"]["ticker"], json!(direction));
            assert_eq!(on["card"]["reply"] == true, i == 1);
            assert!(!on.to_string().contains("MMMMMM"));
            marks[i] = on["card"]["start_sample_48k"].as_u64().unwrap();
            desk.tick(&on, run);
            if i == 0 {
                wait(run, |v| v["card"]["last"] == "expired");
            } else {
                pump_for(desk, run, 3300);
                assert_eq!(run.state().snapshot["card"]["id"], cmd["edit"]["id"]);
                desk.sources.get_mut(&1).unwrap().inbox.apply(
                    vec![Event::Remove("fixture-id".into())],
                    0,
                    now(),
                );
                desk.tick(&run.state().snapshot, run);
            }
        }
        let hidden = wait(run, |s| s["card"]["last"] == "hidden");
        let off = hidden["mix"]["input_mute"]["through_48k"].as_u64().unwrap();
        assert!(off < marks[1] + 4 * 48000);
        (marks, off)
    };
    pump_for(desk, run, 830);
    let done = run.state().snapshot;
    for i in 0..2 {
        assert_eq!(connection(&done, i + 1), connection(&initial, i + 1));
        assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        inspect(
            &dir.join("wide.flv"),
            rate,
            false,
            false,
            origin(0),
            marks,
            off,
        ),
        inspect(
            &dir.join("tall.flv"),
            rate,
            true,
            false,
            origin(1),
            marks,
            off,
        ),
        inspect(&files[0], rate, false, true, 0, marks, off),
    ];
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &id).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0);
    let mut data = Vec::new();
    orange_sessions::export(&root, 1, &id, &mut data).unwrap();
    let report = String::from_utf8(data).unwrap();
    for private in [
        "private-",
        "MMMMMM",
        "Private still",
        "fixture-id",
        "studio-check",
        "127.0.0.1",
    ] {
        assert!(!report.contains(private));
    }
    for label in ["向左滚动", "向右滚动"] {
        let linked = saved && label == "向右滚动";
        let kind = if linked { "scene_card" } else { "live_card" };
        assert_eq!(
            log.events
                .iter()
                .filter(|e| e.2 == kind && e.3.contains(label))
                .count(),
            if linked { 3 } else { 2 }
        );
    }
    json!({"fps":rate.fps(),"outputs":outputs,"start_48k":marks,"hidden_by_48k":off,
        "skips":0,"retries":0,"clean_omits_both":true,"redacted":true})
}

#[test]
#[ignore = "packaged worker, local receivers and FFmpeg"]
fn saved_tickers_rotate_and_follow_a_scene_on_both_outputs() {
    println!(
        "Saved ticker evidence {}",
        trial(Rate::Fps25, Scenario::Saved)
    );
}

#[test]
#[ignore = "packaged worker, local receivers, simulated chat and FFmpeg"]
fn live_ticker_runs_both_directions_and_withdraws_a_moderated_reply() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        println!(
            "Ticker output evidence {}",
            trial(rate, Scenario::Moderated)
        );
    }
}

#[test]
#[ignore = "packaged worker, local receivers, simulated chat and FFmpeg"]
fn live_ticker_leaves_both_canvases_when_its_source_disconnects() {
    println!(
        "Ticker disconnect evidence {}",
        trial(Rate::Fps25, Scenario::Disconnect)
    );
}
