//! Operator clicks, real programme clock, private MP4 and optional loopback RTMP.
//! Only the two provider event streams are simulated.
mod followup;
mod keywords;
mod rotation;
use super::*;
use crate::production::chat::cards::card_pixels;

fn pump(desk: &mut Desk, run: &Session, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let until = Instant::now() + Duration::from_secs(14);
    loop {
        let s = run.snapshot();
        desk.panel.poll(Some(&s), &desk.catalog);
        if test(&s) {
            return s;
        }
        assert!(
            Instant::now() < until,
            "unexpected display {} {}",
            s.source,
            s.card
        );
        thread::sleep(Duration::from_millis(45));
    }
}
fn through(s: &Snapshot) -> u64 {
    s.mix["input_mute"]["through_48k"].as_u64().unwrap()
}
fn visible(desk: &mut Desk, run: &Session) -> Snapshot {
    pump(desk, run, |s| s.card["start_sample_48k"].is_u64())
}
fn hold(desk: &mut Desk, run: &Session, s: &Snapshot) -> u64 {
    let start = s.card["start_sample_48k"].as_u64().unwrap();
    let renewed = pump(desk, run, |v| through(v) > start + 176000);
    assert_eq!(renewed.card["id"], s.card["id"], "{}", renewed.card);
    start
}
fn inspect(
    file: &std::path::Path,
    portrait: bool,
    origin: u64,
    marks: [u64; 3],
    quiet: [u64; 4],
) -> Value {
    let (frames, pixels) = card_pixels(file, portrait, origin);
    let mut samples = vec![];
    for (i, at) in marks.into_iter().enumerate() {
        let upper = i == 2;
        for delta in [24000, 153600] {
            let found = pixels(at + delta, upper);
            assert!(
                found[0] > 10 && found[1] > 4,
                "{i} {portrait} {delta} {found:?}"
            );
            assert_eq!(pixels(at + delta, !upper), [0, 0]);
            samples.push(found);
        }
    }
    for at in quiet {
        assert_eq!(pixels(at, false), [0, 0], "lower {portrait} {at}");
        assert_eq!(pixels(at, true), [0, 0], "upper {portrait} {at}");
    }
    json!({"portrait":portrait,"origin_48k":origin,"frames":frames,"text_and_accent_pixels":samples,"quiet_checks":quiet.len()})
}
fn vote(id: &str, author: &str, value: &str) -> Message {
    Message::Text {
        id: id.into(),
        author_id: author.into(),
        author: "private-voter".into(),
        text: value.into(),
        at: chrono::Utc::now(),
    }
}
enum Scenario {
    Recording,
    Practice,
    PracticeReply,
    Followup,
    Keywords,
    KeywordPresenter,
    ReadNotice,
    PracticeTicker,
    HeldReply,
    Chat,
    Reply,
    Runoff,
    Rotation,
}
fn exercise_graphics(scenario: Scenario) {
    let held_review = matches!(scenario, Scenario::HeldReply);
    let runoff = matches!(scenario, Scenario::Runoff);
    let live = matches!(
        scenario,
        Scenario::Chat
            | Scenario::HeldReply
            | Scenario::Reply
            | Scenario::Runoff
            | Scenario::Rotation
    );
    let ticker = matches!(scenario, Scenario::PracticeTicker);
    let practice = ticker || matches!(scenario, Scenario::Practice | Scenario::PracticeReply);
    let reply = matches!(
        scenario,
        Scenario::Reply | Scenario::PracticeReply | Scenario::HeldReply
    );
    let rotation = matches!(scenario, Scenario::Rotation);
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home);
    let reaction = matches!(scenario, Scenario::KeywordPresenter);
    let dir = home.join(if reaction {
        "graphics-keyword-actor"
    } else if matches!(scenario, Scenario::Keywords) {
        "graphics-keywords"
    } else if matches!(scenario, Scenario::Followup) {
        "graphics-followup"
    } else if matches!(scenario, Scenario::ReadNotice) {
        "graphics-narration"
    } else if ticker {
        "graphics-ticker"
    } else if held_review {
        "graphics-held-reply"
    } else if runoff {
        "graphics-runoff"
    } else if rotation {
        "graphics-rotation"
    } else if practice && reply {
        "graphics-practice-reply"
    } else if reply {
        "graphics-reply"
    } else if practice {
        "graphics-practice"
    } else if live {
        "graphics-live"
    } else {
        "graphics-recording"
    });
    std::fs::create_dir(&dir).unwrap();
    let manager = Manager {
        executable: path("ORANGE_TEST_MEDIA_WORKER"),
        input: "127.0.0.1:0".parse().unwrap(),
        address: port(),
        token: crate::secrets::token().unwrap(),
        ingest_key: "local".into(),
    };
    let id = crate::secrets::token().unwrap();
    let catalog = Catalog {
        cards: vec![Card {
            kind: Type::Product,
            code: "cup".into(),
            title: "试播杯".into(),
            facts: "试播杯是橙色的，容量三百毫升。".into(),
            script: LINE.into(),
            approved: true,
            ..Default::default()
        }],
    };
    let mut deck = orange_program::scene::Deck::default();
    if runoff {
        deck.create(false).unwrap();
        deck.create(false).unwrap();
        deck.selected = 1;
        deck.validate().unwrap();
    }
    deck.scenes[0].layers.clear();
    deck.scenes[0].tone = false;
    deck.scenes[0].background = [5, 7, 9];
    let presenter = if reaction {
        let asset = orange_avatar::Asset::Builtin {
            id: "studio-fox".into(),
        };
        deck.scenes[0]
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        Some(Box::new(NativeStart {
            asset,
            name: "Fox".into(),
            opening: String::new(),
            rundown: Default::default(),
        }))
    } else {
        None
    };
    let source = StartSource::Scene(deck.current().clone(), presenter);
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: 1,
        revision: 1,
        title: "Audience".into(),
        actor_key: "scene".into(),
    };
    let recording: Recording = serde_json::from_value(
        json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":120}),
    )
    .unwrap();
    let mut sinks = vec![];
    let mut targets = vec![];
    for (i, (name, platform, canvas)) in [
        ("one", Platform::Youtube, Canvas::Landscape),
        ("two", Platform::Twitch, Canvas::Portrait),
    ]
    .into_iter()
    .enumerate()
    {
        if !live {
            continue;
        }
        let address = port().to_string();
        sinks.push(listen(&dir, &address, name));
        targets.push((
            format!("output-{}", i + 1),
            Target {
                trust_anchor: None,
                combined: String::new(),
                canvas,
                platform,
                server: format!("rtmp://{address}/live"),
                key: "studio-check".into(),
            },
        ));
    }
    manager
        .start(
            targets,
            source,
            Some(session),
            Some(recording),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
    let mut run = Session(&manager, id.clone());
    let initial = run.wait(|s| {
        s.card["room_lease"] == true
            && s.destinations.len() == if !live { 0 } else { 2 }
            && s.destinations.iter().all(|d| d.current(0).is_some())
            && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1050
    });
    let links = initial
        .destinations
        .iter()
        .map(|d| d.connection)
        .collect::<Vec<_>>();
    let mut desk = Desk {
        ctx: egui::Context::default(),
        panel: Panel::new(&manager),
        catalog: catalog.clone(),
        draft: String::new(),
        cards: None,
        editor: Some(crate::relay::scenes::Editor::new(deck)),
    };
    desk.ctx.style_mut(|style| style.animation_time = 0.);
    desk.panel.poll(Some(&initial), &catalog);

    if reaction {
        keywords::react(&mut desk, &mut run, &dir);
        return;
    }
    if matches!(scenario, Scenario::Keywords) {
        keywords::exercise(&mut desk, &mut run, &initial, &dir);
        return;
    }
    if matches!(scenario, Scenario::Followup) {
        followup::exercise(&mut desk, &mut run, &initial, &dir);
        return;
    }
    if matches!(scenario, Scenario::ReadNotice) {
        rotation::spoken(&mut desk, &mut run, &dir);
        return;
    }
    if practice {
        assert!(initial.card["practice"]["link"].is_i64());
        desk.click(&run, "模拟评论排练 · 0 条待选");
        desk.click(&run, "模拟提问 · 小狗");
        if reply {
            for button in [
                "回复上屏",
                "从已审核商品或知识填入…",
                "商品 · cup · 试播杯",
                "橙色",
                "预览横竖屏",
            ] {
                desk.click(&run, button);
            }
            assert!(run.snapshot().card["id"].is_null());
            desk.click(&run, "确认回复上屏");
        } else if ticker {
            for button in [
                "编辑上屏",
                "向左滚动",
                "预览横竖屏",
                "暂停预览",
                "继续预览",
                "返回修改",
                "向右滚动",
                "预览横竖屏",
            ] {
                desk.click(&run, button);
                assert!(run.snapshot().card["id"].is_null());
            }
            desk.click(&run, "确认上屏");
        } else {
            for button in ["编辑上屏", "预览横竖屏", "确认上屏"] {
                desk.click(&run, button);
            }
        }
        let shown = visible(&mut desk, &run);
        assert_eq!(shown.card["origin"]["target"], 0);
        assert_eq!(shown.card["reply"] == true, reply);
        let start = shown.card["start_sample_48k"].as_u64().unwrap();
        if ticker {
            assert_eq!(shown.card["ticker"], "right");
        }
        pump(&mut desk, &run, |s| {
            through(s) > start + if ticker { 108000 } else { 48000 }
        });
        desk.click(&run, "撤回全部模拟评论");
        let off = pump(&mut desk, &run, |s| s.card["last"] == "hidden");
        let cleared = through(&off) + 24000;
        pump(&mut desk, &run, |s| through(s) > cleared + 24000);
        run.send(Action::Stop).unwrap();
        run.1.clear();
        let files = movies(&dir);
        assert_eq!(files.len(), 1);
        let (frames, pixels) = card_pixels(&files[0], false, 0);
        let counts = [
            pixels(start - 14400, false),
            pixels(start + if ticker { 84000 } else { 24000 }, false),
            pixels(cleared, false),
        ];
        assert_eq!(counts[0], [0, 0]);
        assert!(counts[1][0] > 10 && counts[1][1] > 4);
        assert_eq!(counts[2], [0, 0]);
        let db = orange_sessions::user_data().unwrap();
        let log = orange_sessions::record(&db, 1, &id).unwrap();
        assert!(log.answers.is_empty() && log.outputs.is_empty() && log.lost == 0);
        let mut bytes = Vec::new();
        orange_sessions::export(&db, 1, &id, &mut bytes).unwrap();
        let export = String::from_utf8(bytes).unwrap();
        if reply {
            assert!(
                log.events
                    .iter()
                    .any(|e| e.2 == "live_card" && e.3.contains("模拟回复"))
            );
        }
        for private in ["小狗", "模拟观众", "practice-1", "试播杯", "三百毫升"] {
            assert!(!export.contains(private));
        }
        eprintln!(
            "{} {}",
            if ticker {
                "Room ticker evidence"
            } else {
                "Rehearsal room evidence"
            },
            json!({"reply":reply,"frames":frames,"pixel_counts":counts,"start_sample":start,
            "withdrawn_by_sample":through(&off),"destinations":log.outputs.len(),"private_export_checked":true})
        );
        return;
    }
    if rotation {
        rotation::exercise(&mut desk, &mut run, &initial, &dir, &mut sinks);
        return;
    }
    let feeds = live.then(|| (desk.feed(1, ""), desk.feed(2, "")));
    if let Some((y, t)) = &feeds {
        y(Message::Remove("missing".into()));
        if held_review {
            for label in [
                "观众评论 · 0 条",
                "目标 2 · Twitch",
                "评论暂存",
                "先暂存所有新评论",
            ] {
                desk.click(&run, label);
            }
            t(text("private-deleted"));
            desk.click(&run, "移入待选…");
            t(Message::Remove("private-deleted".into()));
            t(text("private-row"));
            desk.click(&run, "移入待选…");
            desk.click(&run, "取消暂存操作");
            assert!(run.snapshot().card["id"].is_null());
            for label in ["移入待选…", "确认移入待选", "评论暂存"] {
                desk.click(&run, label);
            }
            assert!(run.snapshot().card["id"].is_null());
        } else {
            t(text("private-row"));
            desk.click(&run, "观众评论 · 1 条");
        }
        if reply {
            for label in [
                "回复上屏",
                "从已审核商品或知识填入…",
                "商品 · cup · 试播杯",
                "橙色",
            ] {
                desk.click(&run, label);
            }
        } else {
            desk.click(&run, "编辑上屏");
        }
    } else {
        desk.click(&run, "编辑上屏文字…");
        desk.click(&run, "从已审核商品或知识填入…");
        desk.click(&run, "商品 · cup · 试播杯");
        desk.click(&run, "保持到手动撤下");
    }
    desk.click(&run, "预览横竖屏");
    assert!(desk.panel.editing_card() && run.snapshot().card["id"].is_null());
    desk.click(
        &run,
        if reply {
            "确认回复上屏"
        } else {
            "确认上屏"
        },
    );
    let first = visible(&mut desk, &run);
    assert_eq!(first.card["reply"] == true, reply);
    if live {
        assert_eq!(first.card["origin"]["target"], 2);
        let output = initial
            .destinations
            .iter()
            .find(|d| d.destination == "output-2")
            .unwrap();
        assert_eq!(first.card["origin"]["connection"], json!(output.connection));
    }
    let a = hold(&mut desk, &run, &first);
    let off = if let Some((_, t)) = &feeds {
        t(Message::Remove("private-row".into()));
        let off = pump(&mut desk, &run, |s| s.card["id"].is_null());
        assert!(through(&off) < a + 6 * 48000);
        off
    } else {
        // Drop heartbeats without closing the session or sending hide.
        let off = run.wait(|s| s.card["id"].is_null());
        assert_eq!(off.card["last"], "controller_lost");
        off
    };
    let quiet1 = through(&off) + 19200;
    pump(&mut desk, &run, |s| through(s) > quiet1 + 14400);
    desk.click(&run, "观众投票");
    desk.click(&run, "宠物街示例");
    desk.click(&run, "关联预览场景（可选）");
    desk.click(&run, "按场景顺序关联");
    desk.click(&run, "预览投票");
    assert!(run.snapshot().card["id"].is_null());
    desk.click(&run, "确认上屏并开始投票");
    let first_question = visible(&mut desk, &run);
    let question = if runoff {
        let (y, t) = feeds.as_ref().unwrap();
        thread::sleep(Duration::from_millis(130));
        y(vote("tie-first", "a", "2"));
        t(vote("tie-other", "a", "4"));
        hold(&mut desk, &run, &first_question);
        desk.click(&run, "提前结束投票");
        let closed = pump(&mut desk, &run, |s| s.card["id"].is_null());
        pump(&mut desk, &run, |s| through(s) > through(&closed) + 260000);
        desk.click(&run, "预览并列加赛");
        assert!(run.snapshot().card["id"].is_null());
        desk.click(&run, "确认上屏并开始加赛");
        let next = visible(&mut desk, &run);
        assert_ne!(first_question.card["id"], next.card["id"]);
        assert_eq!(
            next.card["poll"]["continuation"]["originals"],
            json!([2, 4])
        );
        assert_eq!(next.card["poll"]["choices"], 2);
        next
    } else {
        first_question
    };
    let inputs = if live { 2 } else { 0 };
    assert_eq!(question.card["poll"]["inputs"], inputs);
    thread::sleep(Duration::from_millis(130));
    if let Some((y, t)) = &feeds {
        y(vote("shared", "a", "2"));
        y(vote("repeat", "a", "4"));
        y(vote("second", "b", "1"));
        y(vote("deleted", "c", "3"));
        t(vote("shared", "a", "２"));
        t(vote("banned", "d", "4"));
        desk.draw(&run, vec![]);
        y(Message::Remove("deleted".into()));
        t(Message::Ban {
            author_id: "d".into(),
            at: chrono::Utc::now(),
            seconds: None,
        });
    } else {
        for digit in [1, 2, 2] {
            desk.click(&run, &format!("模拟投 {digit}"));
        }
    }
    let b = hold(&mut desk, &run, &question);
    desk.click(&run, "提前结束投票");
    let end = pump(&mut desk, &run, |s| s.card["id"].is_null());
    let quiet2 = through(&end) + 19200;
    pump(&mut desk, &run, |s| through(s) > quiet2 + 14400);
    assert!(!desk.editor.as_ref().unwrap().pending());
    desk.click(&run, "预览领先场景");
    assert!(desk.editor.as_ref().unwrap().pending());
    desk.click(&run, "预览投票结果");
    assert!(run.snapshot().card["id"].is_null());
    desk.click(&run, "确认发布投票结果");
    let result = visible(&mut desk, &run);
    let counts = if runoff {
        json!([1, 2])
    } else {
        json!([1, 2, 0, 0])
    };
    assert_eq!(result.card["poll"]["counts"], counts);
    if runoff {
        assert_eq!(result.card["poll"]["continuation"]["round"], 2);
        assert_eq!(result.card["poll"]["continuation"]["kind"], "runoff");
    }
    let c = hold(&mut desk, &run, &result);
    let raw = request(
        manager.address,
        &manager.token,
        json!({"command":"snapshot"}),
    )
    .unwrap()
    .unwrap();
    desk.panel.close();
    let closed = run.wait(|s| s.card["id"].is_null());
    assert!(through(&closed) < c + 6 * 48000);
    let quiet3 = through(&closed) + 19200;
    let done = run.wait(|s| through(s) > quiet3 + 19200);
    assert_eq!(done.scene["version"], initial.scene["version"]);
    assert_eq!(
        done.destinations
            .iter()
            .map(|d| d.connection)
            .collect::<Vec<_>>(),
        links
    );
    run.send(Action::Stop).unwrap();
    run.1.clear();
    for sink in &mut sinks {
        finish(sink);
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let marks = [a, b, c];
    let quiet = [a - 14400, quiet1, quiet2, quiet3];
    let mut outputs = vec![inspect(&files[0], false, 0, marks, quiet)];
    if live {
        for (name, target, portrait) in [
            ("one.flv", "output-1", false),
            ("two.flv", "output-2", true),
        ] {
            let destination = raw["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["destination"] == target)
                .unwrap();
            outputs.push(inspect(
                &dir.join(name),
                portrait,
                destination["source_origin_ms"].as_u64().unwrap() * 48,
                marks,
                quiet,
            ));
        }
    }
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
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
        .map(|e| &e.3)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), if runoff { 8 } else { 6 });
    if reply {
        assert_eq!(
            events
                .iter()
                .filter(|e| e.contains("主播回复 · 目标 2"))
                .count(),
            2
        );
    }
    if runoff {
        assert!(
            events
                .iter()
                .any(|e| e.contains("原编号 2/4") && e.contains("票数 1 / 2"))
        );
    } else {
        assert!(events.iter().any(|e| e.contains("1 / 2 / 0 / 0")));
    }
    let mut bytes = Vec::new();
    orange_sessions::export(&db, 1, &id, &mut bytes).unwrap();
    let exported = String::from_utf8(bytes).unwrap();
    for private in [
        "private-",
        "shared",
        "试播杯",
        "橘猫",
        "studio-check",
        "fixture-channel",
    ] {
        assert!(!exported.contains(private));
    }
    eprintln!(
        "{} {}",
        if runoff {
            "Room runoff evidence"
        } else {
            "Room graphics evidence"
        },
        json!({"held_review":held_review,"reply":reply,"inputs":inputs,"counts":counts,"poll":result.card["poll"],"recording_first":true,"start_samples":marks,"first_hidden_sample":through(&off),"events":events.len(),"outputs":outputs,"scene_version_unchanged":true,"redacted":true})
    );
}

#[test]
#[ignore = "requires isolated Windows profile, packaged worker and FFmpeg"]
fn room_graphics_recording_only_product_lease_and_simulated_poll() {
    exercise_graphics(Scenario::Recording);
}

#[test]
#[ignore = "isolated Windows recording, packaged room worker and FFmpeg"]
fn live_ticker_in_room_requires_preview_and_withdraws_the_practice_question() {
    exercise_graphics(Scenario::PracticeTicker);
}

#[test]
#[ignore = "isolated Windows recording, packaged room worker and FFmpeg"]
fn room_rehearsal_withdraws_a_simulated_question_on_screen() {
    exercise_graphics(Scenario::Practice);
}
#[test]
#[ignore = "two simulated chat sources, a packaged Windows room and two loopback receivers"]
fn room_runoff_recounts_both_chats_and_matches_both_canvases() {
    exercise_graphics(Scenario::Runoff);
}
#[test]
#[ignore = "requires isolated Windows profile, packaged worker and FFmpeg"]
fn room_graphics_two_feeds_moderation_and_poll() {
    exercise_graphics(Scenario::Chat);
}
#[test]
#[ignore = "isolated Windows recording, packaged worker and FFmpeg"]
fn room_rehearsal_publishes_reviewed_facts_as_a_reply_and_withdraws_it() {
    exercise_graphics(Scenario::PracticeReply);
}
#[test]
#[ignore = "isolated Windows room, packaged worker and two local receivers"]
fn room_visual_reply_follows_the_origin_then_yields_to_a_poll() {
    exercise_graphics(Scenario::Reply);
}
#[test]
#[ignore = "isolated Windows room, packaged worker and FFmpeg"]
fn room_keyword_greeting_on_a_glb_stops_when_the_reply_is_withdrawn() {
    exercise_graphics(Scenario::KeywordPresenter);
}

#[test]
#[ignore = "Windows room, temporary profile, packaged worker and FFmpeg"]
fn room_keyword_replies_require_page_review_and_stop_on_request() {
    exercise_graphics(Scenario::Keywords);
}
#[test]
#[ignore = "isolated Windows room, packaged worker and FFmpeg"]
fn room_poll_followup_rehearses_a_runoff_then_confirms_the_original_card() {
    exercise_graphics(Scenario::Followup);
}

#[test]
#[ignore = "requires Windows Mandarin voice, isolated profile, packaged worker and FFmpeg"]
fn room_public_announcement_and_selected_deck_pages_require_new_voice_approval() {
    exercise_graphics(Scenario::ReadNotice);
}

#[test]
#[ignore = "requires isolated Windows profile, packaged worker and FFmpeg"]
fn room_graphics_saved_deck_reopens_rotates_and_clears() {
    exercise_graphics(Scenario::Rotation);
}

#[test]
#[ignore = "two fixture chat feeds, packaged worker, clean profile and loopback RTMP"]
fn room_comment_hold_releases_a_reply_and_keeps_poll_votes_independent() {
    exercise_graphics(Scenario::HeldReply);
}
