//! An offline presenter answers a selected viewer without a model. The desk
//! handles real egui interactions, the worker sees only the approved line.
use super::*;
use tokio::sync::mpsc;

fn pet_street() -> orange_program::materials::Catalog {
    let mut c = orange_program::materials::Catalog::default();
    assert_eq!(
        c.import_csv(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/templates/PetStreet.csv"
        )))
        .unwrap(),
        6
    );
    c
}

#[test]
fn pet_street_aliases_are_available_only_after_review() {
    let mut c = pet_street();
    assert!(c.published().cards.is_empty());
    let mut desk = Desk::default();
    desk.bind_materials(&c.cards);
    assert!(desk.library.cards.is_empty());
    for item in &mut c.cards {
        item.approved = true;
    }
    desk.bind_materials(&c.cards);
    for (query, code) in [
        ("小橘猫今年多大？", "PS-CAT"),
        ("小狗呢", "PS-DOG"),
        ("兔子在哪里", "PS-RABBIT"),
        ("鹦鹉叫什么名字", "PS-BIRD"),
        ("小红球是什么样的", "PS-BALL"),
        ("怎么投票", "PS-VOTE"),
    ] {
        assert_eq!(desk.library.lookup(query, None)[0].code, code);
    }
    c.cards.clear();
    assert_eq!(desk.library.cards.len(), 6);
}

pub(super) const LINE: &str = "谢谢你的提问，试播杯的颜色是橙色。";

#[test]
#[ignore = "packaged worker, local Mandarin synthesis and a loopback receiver"]
fn an_unattended_answer_stops_even_while_the_stream_is_healthy() {
    let (dir, editor, mut panel, asset) = setup_offline("comment-watch");
    let mut stream = add_target(
        &dir,
        &mut panel,
        Platform::Youtube,
        Canvas::Landscape,
        "wide",
    );
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| connection(s, 1).is_some());
    let link = connection(&initial, 1).unwrap();
    take_scene(run, &initial, &asset);
    let (tx, rx) = mpsc::channel(16);
    let source = panel.chat.sources.get_mut(&1).unwrap();
    source.video = "private-video".into();
    source.connect(Feed::new(rx).0);
    tx.try_send(Update::Page(page(vec![text(
        "first",
        "private-author",
        "private-text",
    )])))
    .unwrap();
    let ready = pump(&mut panel, |d, s| {
        d.rows().len() == 1
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    let revision = ready["handoff"]["revision"].as_u64().unwrap();
    let row = RowId {
        target: 1,
        serial: panel.chat.sources[&1].inbox.pending[0].serial,
    };
    let mut selection = Value::Null;
    panel
        .chat
        .submit_answer(row, &ready, revision, AnswerMode::Operator, None, |cmd| {
            selection = cmd;
            true
        })
        .unwrap();
    assert!(selection["watch_ms"].is_u64());
    let key = selection["request_id"].as_str().unwrap().to_owned();
    let ack = panel
        .active
        .as_ref()
        .unwrap()
        .fixture_command(selection)
        .unwrap();
    let turn = ack["generation"].as_u64().unwrap();
    let draft = held(&mut panel, 1);
    let started = draft["comment_watch"]["now_ms"].as_u64().unwrap();
    // Keep the real control loop alive beyond the initial five-second window.
    let renewed = pump(&mut panel, |_, s| {
        assert_eq!(s["cue"]["state"], "awaiting_review");
        s["comment_watch"]["now_ms"].as_u64().unwrap() > started + 5600
    });
    assert_eq!(renewed["comment_watch"]["active"]["generation"], turn);
    assert!(!renewed.to_string().contains(&key));
    let request = |k: &str, n: u64, g: u64, at: u64| json!({"command":"renew_comment","request_id":k,"generation":g,"number":n,"issued_ms":at});
    let now = renewed["comment_watch"]["now_ms"].as_u64().unwrap();
    let run = panel.active.as_ref().unwrap();
    for command in [
        request("wrong", 1, turn, now),
        request(&key, 2, turn, now),
        request(&key, 1, turn + 1, now),
        request(&key, 1, turn, started),
        request(&key, 1, turn, u64::MAX),
    ] {
        assert_eq!(run.fixture_command(command).unwrap()["renewed"], false);
    }
    let review = json!({"command":"review","generation":turn,"host_revision":revision,"text":LINE.repeat(6)});
    run.fixture_command(review.clone()).unwrap();
    let speaking = pump(&mut panel, |d, s| {
        s["cue"]["state"] == "speaking" && d.answer.is_none()
    });
    let began = speaking["cue"]["start_sample_48k"].as_u64().unwrap();
    // Stop all desk polls, without closing the feed or requesting a withdrawal.
    let run = panel.active.as_ref().unwrap();
    let stopped = wait(run, |s| s["cue"]["silenced"] == true);
    let receipt = &stopped["comment_watch"]["stop"];
    assert_eq!(receipt["number"], 1);
    assert_eq!(receipt["turn"], turn);
    assert_eq!(receipt["reason"], "expired");
    assert_eq!(receipt["sample_48k"], stopped["cue"]["silenced_sample_48k"]);
    let at = receipt["sample_48k"].as_u64().unwrap();
    assert!(at > began);
    assert_eq!(stopped["comment_watch"]["active"], Value::Null);
    assert_eq!(connection(&stopped, 1), Some(link));
    let late = stopped["comment_watch"]["now_ms"].as_u64().unwrap();
    assert_eq!(
        run.fixture_command(request(&key, 1, turn, late)).unwrap()["renewed"],
        false
    );
    assert!(run.fixture_command(review).is_err());
    let end = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48 > at + 60000
    });
    assert_eq!(connection(&end, 1), Some(link));
    stop(&mut panel);
    finish(&mut stream);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let peak = |path: &std::path::Path| {
        let audio = decoded(path, "audio");
        let pcm = audio.as_chunks::<2>().0;
        let loudest = |part: &[[u8; 2]]| {
            part.iter()
                .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                .max()
                .unwrap()
        };
        let high = loudest(pcm);
        let tail = loudest(&pcm[pcm.len() - 24000..]);
        assert!(high > 650 && tail <= 2);
        json!({"peak":high,"tail":tail,"samples":pcm.len()})
    };
    println!(
        "Comment watch evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"turn":turn,"renewed_for_ms":now-started,
        "spoken_samples":at-began,"receipt":receipt,"wrong_renewals_rejected":5,"late_renewal_rejected":true,
        "connection_kept":true,"recording":peak(&files[0]),"receiver":peak(&dir.join("wide.flv"))})
    );
}

#[test]
#[ignore = "packaged workers, local speech, two loopback listeners and forced target stop"]
fn losing_the_selected_output_stops_the_voice_even_without_a_desk_poll() {
    let (dir, editor, mut panel, asset) = setup_offline("manual-source-loss");
    let mut wide = add_target(
        &dir,
        &mut panel,
        Platform::Youtube,
        Canvas::Landscape,
        "healthy",
    );
    let mut tall = add_target(
        &dir,
        &mut panel,
        Platform::Twitch,
        Canvas::Portrait,
        "selected",
    );
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        connection(s, 1).is_some() && connection(s, 2).is_some()
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    let link = connection(&initial, 2).unwrap();
    take_scene(run, &initial, &asset);
    let ready = wait(run, |s| {
        s["scene"]["renderer_pid"].is_number() && s["scene"]["pending"] == false
    });
    let revision = ready["handoff"]["revision"].as_u64().unwrap();
    let request = json!({"command":"prepare_answer","request_id":nonce().unwrap(),"host_revision":revision,
        "comment":{"number":1,"target":2,"connection":link}});
    let accepted = run.fixture_command(request.clone()).unwrap();
    assert_eq!(run.fixture_command(request.clone()).unwrap(), accepted);
    let pending = wait(run, |s| s["cue"]["state"] == "awaiting_review");
    let review = json!({"command":"review","generation":pending["cue"]["generation"],
        "host_revision":revision,"text":LINE.repeat(2)});
    run.fixture_command(review.clone()).unwrap();
    wait(run, |s| s["cue"]["state"] == "speaking");
    thread::sleep(Duration::from_millis(850));
    run.fixture_command(json!({"command":"set_enabled","id":"target-2","enabled":false}))
        .unwrap();
    // No desk.tick(), withdrawal message or manual interrupt is sent.
    let stopped = wait(run, |s| {
        s["cue"]["state"] == "cancelled" && s["cue"]["silenced"] == true
    });
    assert_eq!(stopped["destinations"][1]["enabled"], false);
    assert_eq!(connection(&stopped, 1), connection(&initial, 1));
    assert_eq!(stopped["recording"]["state"], "recording");
    assert!(run.fixture_command(review).is_err());
    assert!(run.fixture_command(request).is_err());
    let before = stopped["recording"]["duration_ms"].as_u64().unwrap();
    let done = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > before + 1500
    });
    assert_eq!(connection(&done, 1), connection(&initial, 1));
    assert_eq!(done["cue"]["state"], "cancelled");
    stop(&mut panel);
    finish(&mut tall);
    finish(&mut wide);
    let levels = |file: &std::path::Path| {
        let track = decoded(file, "audio");
        let pcm = track.as_chunks::<2>().0;
        let peak = |items: &[[u8; 2]]| {
            items
                .iter()
                .map(|b| i16::from_le_bytes(*b).unsigned_abs())
                .max()
                .unwrap()
        };
        let voiced = peak(pcm);
        let tail = peak(&pcm[pcm.len() - 24000..]);
        assert!(voiced > 650 && tail <= 2, "{voiced} {tail}");
        json!({"samples":pcm.len(),"voice_peak":voiced,"final_half_second_peak":tail})
    };
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&home, 1, &session).unwrap();
    assert_eq!(log.answers.len(), 1);
    let answer = &log.answers[0];
    assert!(answer.manual && answer.approved_ms.is_some() && answer.state == "cancelled");
    assert_eq!(log.replay_summary.completed_approved, 0);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "duplicate_idempotent":true,"desk_withdrawal_sent":false,"approved_then_cancelled":true,
        "stale_commands_rejected":true,"healthy_connection_unchanged":true,"silenced_sample_48k":stopped["cue"]["silenced_sample_48k"],
        "recording":levels(&files[0]),"healthy":levels(&dir.join("healthy.flv"))});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Source loss {report}");
}

pub(super) fn draw(
    ctx: &egui::Context,
    p: &mut Panel,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            focused: true,
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180., 1950.),
            )),
            ..Default::default()
        },
        |ctx| {
            let run = p.active.as_ref().unwrap();
            let state = run.state();
            assert!(state.result.is_none());
            p.chat.tick(&state.snapshot, run);
            egui::CentralPanel::default().show(ctx, |ui| {
                p.speaker.show(ui, run, &state.snapshot, false, &p.chat);
                p.chat.show(ui, &state.snapshot, run, Some(&p.speaker));
            });
        },
    )
}

pub(super) fn click(ctx: &egui::Context, p: &mut Panel, label: &str) {
    for _ in 0..3 {
        draw(ctx, p, vec![]);
    }
    let frame = draw(ctx, p, vec![]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(line) = &s.shape
                && line.galley.job.text == label
            {
                let r = line.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then(|| r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    for pressed in [true, false] {
        draw(
            ctx,
            p,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}

pub(super) fn held(p: &mut Panel, number: u64) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    let s = pump(p, |_, s| {
        assert!(Instant::now() < until, "manual selection not accepted");
        s["cue"]["comment"]["number"] == number && s["cue"]["state"] == "awaiting_review"
    });
    assert_eq!(s["cue"]["draft"], "");
    assert_eq!(s["cue"]["manual"], true);
    assert!(
        s["cue"]["review_remaining_ms"]
            .as_u64()
            .is_some_and(|ms| (1..=60000).contains(&ms))
    );
    assert!(s["cue"]["material_refs"].is_null());
    assert!(p.chat.model.is_empty());
    assert!(!s["cue"].to_string().contains("private"));
    s
}

#[test]
#[ignore = "local recording and Windows or macOS Mandarin synthesis, no chats or model"]
fn insert_an_approved_product_line_without_a_chat_connection() {
    let mut library = pet_street();
    let product = library
        .cards
        .iter_mut()
        .find(|c| c.code == "PS-BALL")
        .unwrap();
    product.approved = true;
    let approved = product.script.clone();
    let (dir, editor, mut panel, asset) = with_materials("quick-product", json!(library));
    assert!(panel.destinations.is_empty());
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let first = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1200
    });
    take_scene(run, &first, &asset);
    let ready = wait(run, |s| {
        s["scene"]["renderer_pid"].is_number() && s["scene"]["pending"] == false
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    click(&ctx, &mut panel, "从已审资料填入插播内容");
    click(&ctx, &mut panel, "填入话术");
    thread::sleep(Duration::from_millis(500));
    let before = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(before["cue"]["generation"], ready["cue"]["generation"]);
    assert!(before["cue"]["utterance"].is_null());
    click(&ctx, &mut panel, "直接播报");
    let done = wait(panel.active.as_ref().unwrap(), |s| {
        s["cue"]["state"] == "finished"
    });
    assert_eq!(done["cue"]["utterance"], approved);
    assert!(done["cue"]["comment"].is_null());
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(done["destinations"], json!([]));
    assert_eq!(done["recording"]["state"], "recording");
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    stop(&mut panel);
    let clips = movies(&dir);
    assert_eq!(clips.len(), 1);
    let output = verify(&clips[0], at);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"model_configured":false,
        "destinations":0,"catalogue":"PetStreet.csv","approved_entries":1,"selection_did_not_speak":true,"start_sample_48k":at,
        "samples":done["cue"]["samples"],"recording":output});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Product announcement {report}");
}

#[path = "picked.rs"]
mod picked;

#[test]
#[ignore = "packaged workers, local Mandarin synthesis and two loopback FFmpeg listeners"]
fn selected_comment_to_manual_review_speech_and_archive() {
    manual_flow(Removal::Delete)
}

#[test]
#[ignore = "packaged workers, local Mandarin synthesis, YouTube and Twitch fixture messages"]
fn local_mute_cancels_the_review_without_silencing_the_other_chat() {
    manual_flow(Removal::Mute)
}

#[test]
#[ignore = "packaged workers, local Mandarin voice and two loopback FFmpeg receivers"]
fn lost_cursor_withdraws_the_selected_comment_and_keeps_both_outputs() {
    manual_flow(Removal::CursorLost)
}

enum Removal {
    Delete,
    Mute,
    CursorLost,
}

fn manual_flow(removal: Removal) {
    let mute = matches!(removal, Removal::Mute);
    let cursor_lost = matches!(removal, Removal::CursorLost);
    let (dir, editor, mut panel, asset) = setup_offline(if cursor_lost {
        "cursor-answers"
    } else if mute {
        "mute-answers"
    } else {
        "manual-answers"
    });
    let mut wide = add_target(
        &dir,
        &mut panel,
        Platform::Youtube,
        Canvas::Landscape,
        "youtube",
    );
    let mut tall = add_target(
        &dir,
        &mut panel,
        Platform::Twitch,
        Canvas::Portrait,
        "twitch",
    );
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        connection(s, 1).is_some() && connection(s, 2).is_some()
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    let links = [1, 2].map(|i| connection(&initial, i).unwrap());
    take_scene(run, &initial, &asset);
    let [youtube, twitch] = [1, 2].map(|target| {
        let (tx, rx) = mpsc::channel(16);
        let source = panel.chat.sources.get_mut(&target).unwrap();
        source.video = "private-video".into();
        source.login = "private-owner".into();
        source.connect(Feed::new(rx).0);
        tx
    });
    youtube
        .try_send(Update::Page(page(vec![text(
            "same",
            "author-private",
            "试播杯是什么颜色？private-question",
        )])))
        .unwrap();
    twitch.try_send(Update::Twitch(Notice::Ready)).unwrap();
    let state = pump(&mut panel, |d, s| {
        d.rows().len() == 1
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    assert_eq!(state["manual_answer_version"], 1);
    let ctx = egui::Context::default();
    ctx.style_mut(|st| st.animation_time = 0.);
    click(&ctx, &mut panel, "观众评论 · 1 条待选 · 2 路已连接或授权中");
    click(&ctx, &mut panel, "加入候选");
    click(&ctx, &mut panel, "只看候选");
    assert_eq!(panel.chat.shortlist().len(), 1);
    assert_eq!(panel.chat.number, 0);
    click(&ctx, &mut panel, "只看候选");
    click(&ctx, &mut panel, "人工拟答");
    assert!(panel.chat.shortlist().is_empty());
    let first = held(&mut panel, 1);
    assert_eq!(first["cue"]["comment"]["target"], 1);
    click(&ctx, &mut panel, "批准并播报"); // Empty answer is disabled.
    click(&ctx, &mut panel, "填入话术");
    if mute {
        click(&ctx, &mut panel, "屏蔽选答 #1 的观众…");
        click(&ctx, &mut panel, "取消屏蔽操作");
        assert!(panel.chat.reviewable(&first["cue"]));
        click(&ctx, &mut panel, "屏蔽选答 #1 的观众…");
        click(&ctx, &mut panel, "确认本地屏蔽");
        assert!(!panel.chat.reviewable(&first["cue"]));
        assert!(panel.chat.answer.is_none());
    } else if cursor_lost {
        youtube
            .try_send(Update::Retry("cursor_lost", 1000, true))
            .unwrap();
        // The original selection cannot reappear even on an immediate
        // replacement page, before the next desk poll.
        youtube
            .try_send(Update::Page(page(vec![text(
                "same",
                "author-private",
                "private-replay",
            )])))
            .unwrap();
    } else {
        youtube
            .try_send(Update::Page(page(vec![
                json!({"id":"same","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
            ])))
            .unwrap();
    }
    let stopped = pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "cancelled" && s["cue"]["silenced"] == true
    });
    let stop_receipt = &stopped["comment_watch"]["stop"];
    assert_eq!(stop_receipt["number"], 1);
    assert_eq!(stop_receipt["turn"], first["cue"]["generation"]);
    assert_eq!(stop_receipt["reason"], "withdrawn");
    if cursor_lost {
        assert_eq!(panel.chat.sources[&1].inbox.gaps, 1);
        assert!(panel.chat.rows().is_empty());
        assert_eq!(panel.chat.sources[&1].withdrawals, 1);
    }
    assert_eq!(
        stop_receipt["sample_48k"],
        stopped["cue"]["silenced_sample_48k"]
    );
    assert!(
        panel
            .active
            .as_ref()
            .unwrap()
            .fixture_command(json!({
                "command":"review","host_revision":first["handoff"]["revision"],
                "generation":first["cue"]["generation"],"text":"stale private text"
            }))
            .is_err()
    );

    if mute {
        youtube
            .try_send(Update::Page(page(vec![text(
                "filtered",
                "author-private",
                "private-hidden",
            )])))
            .unwrap();
        pump(&mut panel, |d, _| {
            d.sources[&1]
                .inbox
                .mutes()
                .first()
                .is_some_and(|entry| entry.filtered == 1)
        });
        assert!(panel.chat.rows().is_empty());
    }
    youtube
        .try_send(Update::Page(page(vec![text(
            "next",
            "second",
            "试播杯是什么颜色？",
        )])))
        .unwrap();
    pump(&mut panel, |d, _| d.rows().len() == 1);
    click(&ctx, &mut panel, "人工拟答");
    held(&mut panel, 2);
    click(&ctx, &mut panel, "填入事实");
    click(&ctx, &mut panel, "丢弃回答");
    pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "rejected"
    });

    let event = page(vec![text(
        "same",
        "author-private",
        "private-question 试播杯是什么颜色？",
    )])
    .events
    .pop()
    .unwrap();
    twitch
        .try_send(Update::Twitch(Notice::Event(event)))
        .unwrap();
    pump(&mut panel, |d, _| d.rows().len() == 1);
    click(&ctx, &mut panel, "加入候选");
    assert_eq!(panel.chat.shortlist()[0].target, 2);
    assert_eq!(panel.chat.number, 2);
    click(&ctx, &mut panel, "人工拟答");
    assert!(panel.chat.shortlist().is_empty());
    let third = held(&mut panel, 3);
    assert_eq!(third["cue"]["comment"]["target"], 2);
    click(&ctx, &mut panel, "填入话术");
    thread::sleep(Duration::from_millis(500));
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["cue"]["state"],
        "awaiting_review"
    );
    click(&ctx, &mut panel, "批准并播报");
    let done = pump(&mut panel, |d, s| {
        d.answer.is_none() && s["cue"]["state"] == "finished"
    });
    assert_eq!(done["cue"]["utterance"], LINE);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(done["dialogue_memory"]["revision"], 0);
    if mute {
        click(&ctx, &mut panel, "本地屏蔽 · 1 个账号");
        click(&ctx, &mut panel, "解除屏蔽 #1");
        assert!(panel.chat.sources[&1].inbox.mutes().is_empty());
        youtube
            .try_send(Update::Page(page(vec![
                text("filtered", "author-private", "private-replay"),
                text("fresh", "author-private", "private-return"),
            ])))
            .unwrap();
        pump(&mut panel, |d, _| d.rows().len() == 1);
        assert_eq!(panel.chat.rows()[0].1.text, "private-return");
    }
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    for (i, link) in links.iter().enumerate() {
        assert_eq!(connection(&done, i + 1), Some(*link));
    }
    thread::sleep(Duration::from_millis(600));
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let outputs = [
        dual::output(&dir.join("youtube.flv"), at, false),
        dual::output(&dir.join("twitch.flv"), at, true),
        dual::output(&videos[0], at, false),
    ];
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&home, 1, &session).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.answers.len(), 3);
    assert!(log.answers.iter().all(|a| a.manual));
    assert_eq!(log.outputs.len(), 2);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let answers = log
        .answers
        .iter()
        .rev()
        .map(|a| a.state.as_str())
        .collect::<Vec<_>>();
    assert_eq!(answers, ["cancelled", "rejected", "finished"]);
    assert_eq!(log.replay_summary.completed_approved, 1);
    let approved = &log.answers[0];
    assert_eq!(approved.number, 3);
    assert_eq!(approved.connection, links[1]);
    assert_eq!(approved.destination, "target-2");
    let span = approved.programme.unwrap();
    assert_eq!(span.start_sample_48k, at as i64);
    assert!(span.samples > 0);
    let mut diag = Vec::new();
    orange_sessions::export(&home, 1, &session, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    check_private(&diag);
    for word in ["private-", "stale private", "author-private", LINE] {
        assert!(!diag.contains(word));
    }
    let rows = diag
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["type"] == "studio_answer")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|v| v["method"] == "operator"));
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "local_mute":mute,"cursor_lost":cursor_lost,"model_configured":false,"simulated_chat_inputs":2,"operator_review_required":true,"shortlisted_then_selected":2,
        "answers":answers,"programme":span,"stale_review_rejected":true,"approved_replay_candidates":1,
        "memory_turns":0,"redaction_checked":true,"outputs":outputs,"lost":0,"retries":0});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    if mute {
        println!("Mute answer evidence {report}");
    } else if cursor_lost {
        println!("Cursor answer evidence {report}");
    } else {
        println!("Manual replies {report}");
    }
}
