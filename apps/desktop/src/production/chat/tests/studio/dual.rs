//! Both fixture providers deliberately reuse the same message/author IDs.
//! A late YouTube deletion must not silence a different Twitch answer.
use super::*;

fn choose(panel: &mut Panel, target: usize, state: &Value, number: u64) -> Value {
    let id = next_row(&panel.chat, target);
    panel
        .chat
        .pick(id, state, panel.active.as_ref().unwrap(), &panel.speaker)
        .unwrap();
    let held = pump(panel, |_, s| {
        s["cue"]["comment"]["number"] == number && s["cue"]["state"] == "awaiting_review"
    });
    assert_eq!(held["cue"]["comment"]["target"], target);
    assert_eq!(
        held["cue"]["comment"]["connection"],
        connection(&held, target).unwrap()
    );
    assert!(!held["cue"]["material_refs"].as_array().unwrap().is_empty());
    assert!(held["cue"]["draft"].as_str().is_some_and(|s| !s.is_empty()));
    held
}

pub(super) fn output(file: &std::path::Path, at: usize, portrait: bool) -> Value {
    let bin = path("FFMPEG_BIN").join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
    let probe = Command::new(bin)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let info: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let v = &info["streams"][0];
    let w = v["width"].as_u64().unwrap();
    let h = v["height"].as_u64().unwrap();
    assert!(w != h && (w < h) == portrait);
    let mut result = verify(file, at);
    result["width"] = json!(w);
    result["height"] = json!(h);
    result
}

#[test]
#[ignore = "requires a local model, Mandarin synthesis, packaged workers and two FFmpeg receivers"]
fn concurrent_rooms_keep_moderation_and_recorded_origins_separate() {
    let (dir, editor, mut panel, asset, model, warm_ms) = setup("audience-dual");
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
    let live = wait(run, |s| {
        connection(s, 1).is_some() && connection(s, 2).is_some()
    });
    let id = live["session_id"].as_str().unwrap().to_owned();
    let links = [1, 2].map(|target| connection(&live, target).unwrap());
    take_scene(run, &live, &asset);
    let youtube = Service::new(false);
    let twitch = crate::production::chat::twitch::tests::Service::new(false);
    let a = panel.chat.sources.get_mut(&1).unwrap();
    a.video = super::super::contract::VIDEO.into();
    a.connect(youtube.subscribe());
    let b = panel.chat.sources.get_mut(&2).unwrap();
    b.login = "owner".into();
    b.connect(twitch.subscribe());
    panel.chat.model = model;
    pump(&mut panel, |desk, s| {
        desk.sources.values().all(|v| v.inbox.pending.len() == 2)
            && desk.sources[&2].inbox.accepted == 3
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    for (&target, src) in &mut panel.chat.sources {
        let status = &mut src.feed.as_mut().unwrap().check;
        assert!(status.ask(links[target - 1]));
    }
    let start = pump(&mut panel, |desk, _| {
        desk.sources.values().all(|src| {
            src.feed.as_ref().unwrap().check.current()
                == Some(status::Report::Broadcast(
                    orange_youtube::broadcast::State::Live,
                ))
        })
    });
    assert_eq!(panel.chat.rows().len(), 4);
    let first = choose(&mut panel, 1, &start, 1);
    assert!(
        panel
            .chat
            .pick(
                next_row(&panel.chat, 2),
                &first,
                panel.active.as_ref().unwrap(),
                &panel.speaker
            )
            .is_err()
    );
    panel.speaker.dispatch(
        panel.active.as_ref().unwrap(),
        &first,
        json!({"command":"review","generation":first["cue"]["generation"],"text":null}),
    );
    let rejected = pump(&mut panel, |_, s| s["cue"]["state"] == "rejected");
    let second = choose(&mut panel, 2, &rejected, 2);
    youtube.flags.deleted.store(true, Ordering::SeqCst);
    pump(&mut panel, |d, _| d.sources[&1].withdrawals == 1);
    // Poll past the local enqueue so a cancellation in the worker can surface.
    let sent = Instant::now();
    let survived = pump(&mut panel, |_, s| {
        assert_eq!(s["cue"]["generation"], second["cue"]["generation"]);
        sent.elapsed() >= Duration::from_secs(1)
    });
    assert_eq!(survived["cue"]["generation"], second["cue"]["generation"]);
    assert_eq!(survived["cue"]["state"], "awaiting_review");
    assert!(panel.chat.reviewable(&survived["cue"]));
    assert_eq!(panel.chat.rows().len(), 2);
    twitch.flags.deleted.store(true, Ordering::SeqCst);
    let cancelled = pump(&mut panel, |d, s| {
        d.sources[&2].withdrawals == 1
            && s["cue"]["state"] == "cancelled"
            && s["cue"]["silenced"] == true
    });
    // Stop acknowledgement has a fresh generation. The per-answer state
    // for the old generation is checked against the journal below.
    assert!(
        cancelled["cue"]["generation"].as_u64().unwrap()
            > second["cue"]["generation"].as_u64().unwrap()
    );
    let third = choose(&mut panel, 1, &cancelled, 3);
    twitch.flags.revoked.store(true, Ordering::SeqCst);
    let held = pump(&mut panel, |desk, _| desk.sources[&2].feed.is_none());
    assert_eq!(held["cue"]["generation"], third["cue"]["generation"]);
    assert_eq!(held["cue"]["state"], "awaiting_review");
    assert!(panel.chat.reviewable(&held["cue"]));
    assert!(panel.chat.sources[&1].feed.is_some() && panel.chat.rows().is_empty());
    let approved = "谢谢你的提问，试播杯的颜色是橙色。";
    panel.speaker.dispatch(
        panel.active.as_ref().unwrap(),
        &held,
        json!({"command":"review","generation":held["cue"]["generation"],"text":approved}),
    );
    let done = pump(&mut panel, |_, s| s["cue"]["state"] == "finished");
    assert_eq!(done["cue"]["utterance"], approved);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    for (i, link) in links.iter().enumerate() {
        assert_eq!(connection(&done, i + 1), Some(*link));
        assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
        assert!(done["destinations"][i]["viewing"].is_null());
    }
    youtube.flags.revoked.store(true, Ordering::SeqCst);
    pump(&mut panel, |desk, _| {
        desk.sources.values().all(|src| src.feed.is_none())
    });
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let outputs = [
        output(&dir.join("youtube.flv"), at, false),
        output(&dir.join("twitch.flv"), at, true),
        output(&videos[0], at, false),
    ];
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let record = orange_sessions::record(&home, 1, &id).unwrap();
    assert_eq!(record.outputs.len(), 2);
    assert_eq!(record.answers.len(), 3);
    assert!(record.viewing.is_empty());
    // The actual receiver has already been independently decoded. This
    // fixture exercises the operator data path without a platform claim.
    use orange_sessions::replay::{Finding, Key, Reply, Request};
    let answer = &record.answers[0];
    let span = answer.programme.unwrap();
    assert_eq!(span.start_sample_48k, at as i64);
    assert_eq!(span.samples, done["cue"]["samples"].as_i64().unwrap());
    assert!(span.samples > 0 && answer.loopback == Some(true));
    assert_eq!(record.replay_summary.completed_approved, 1);
    let digest = crate::viewing::digest_file(
        &dir.join("youtube.flv"),
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
    let request = Request {
        key: Key {
            room: 1,
            session: id.clone(),
            generation: answer.generation,
            number: 3,
            destination: "target-1".into(),
            connection: links[0],
        },
        request_id: crate::production::nonce().unwrap(),
        previous: None,
        finding: Finding {
            receiver: Receiver::ControlledReceiver,
            picture: true,
            reply: Reply::Complete,
            position_ms: Some(at as u64 / 48),
            evidence_sha256: Some(digest.clone()),
        },
    };
    let mut wrong = request.clone();
    wrong.key.destination = "target-2".into();
    wrong.key.connection = links[1];
    assert!(orange_sessions::replay::save(&home, &wrong).is_err());
    let receipt = orange_sessions::replay::save(&home, &request).unwrap();
    assert_eq!(
        orange_sessions::replay::save(&home, &request).unwrap(),
        receipt
    );
    let record = orange_sessions::record(&home, 1, &id).unwrap();
    assert_eq!(record.answers[0].controlled_replay.as_ref(), Some(&receipt));
    assert_eq!(record.replay_summary.controlled_reviewed, 1);
    assert_eq!(record.replay_summary.platform_reviewed, 0);
    assert!(
        record.viewing.is_empty() && record.outputs.iter().all(|o| o.connections.unchecked == 1)
    );
    let mut diag = vec![];
    orange_sessions::export(&home, 1, &id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    check_private(&diag);
    assert!(!diag.contains(&digest) && !diag.contains(&request.request_id));
    let reviews = diag
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["type"] == "answer_replay")
        .collect::<Vec<_>>();
    assert_eq!(reviews.len(), 1);
    let review = &reviews[0];
    assert_eq!(review["number"], 3);
    assert_eq!(review["connection"], links[0]);
    assert_eq!(review["generation"], answer.generation);
    assert_eq!(review["destination"], "output-1");
    assert_eq!(review["receiver"], "controlled_receiver");
    assert_eq!(review["has_evidence"], true);
    let answers = diag
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["type"] == "studio_answer")
        .collect::<Vec<_>>();
    assert_eq!(answers.len(), 3);
    let mut events = vec![];
    for (number, target, state) in [(1, 1, "rejected"), (2, 2, "cancelled"), (3, 1, "finished")] {
        let answer = record.answers.iter().find(|a| a.number == number).unwrap();
        assert_eq!(answer.destination, format!("target-{target}"));
        assert_eq!(answer.connection, links[target - 1]);
        assert_eq!(answer.state, state);
        assert_eq!(answer.approved_ms.is_some(), number == 3);
        assert!(answers.iter().any(|v| v["number"] == number
            && v["destination"] == format!("output-{target}")
            && v["connection"] == links[target - 1]
            && v["state"] == state));
        events.push(json!({"number":number,"target":target,"state":state,"approved":answer.approved_ms.is_some()}));
    }
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"contract":"loopback","platforms":["youtube","twitch"],"model_warm_ms":warm_ms,"simultaneous_rooms":2,"initial_pending":4,"same_message_ids":true,"late_removal_isolated":true,"one_authorization_revoked_while_other_in_review":true,"connections":links,"skipped_frames":[0,0],"speech_at":at,"programme":span,"controlled_replay":review,"review_totals":record.replay_summary,"wrong_source_refused":true,"events":events,"wide":outputs[0],"tall":outputs[1],"recording":outputs[2],"private_fields_excluded":true,"platform_viewer_unchecked":true});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    println!("Dual chat {summary}");
}
