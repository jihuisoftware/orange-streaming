use orange_sessions::*;
use serde_json::json;
fn spec(room: i64, seq: u64) -> Launch {
    Launch {
        id: format!("{seq:032x}"),
        room_id: room,
        revision: 3,
        title: format!("房间 {room}"),
        actor_key: "copper-fox".into(),
    }
}
fn target(key: &str) -> Target {
    Target::new(
        "main".into(),
        "test.invalid".into(),
        "rtmp://test.invalid/app",
        key,
    )
}

#[test]
fn role_release_history_keeps_only_the_timing_and_local_generation() {
    let dir = tempfile::tempdir().unwrap();
    let session = spec(4, 814);
    let mut run = Journal::begin(dir.path(), &session, "scene", "", &[]).unwrap();
    let events = run.reporter();
    for (id, active, length) in [(5, true, 144), (7, false, 0)] {
        events.observe(&json!({"programme_silence":{
            "generation":id,"sample_48k":48000+length,"release_samples":length,
            "had_audio":active,"stop_us":37601,"utterance":"private-speech",
            "question":"private-question","model":"private-model"
        }}));
    }
    events.observe(&json!({"programme_silence":{"generation":8,"stop_us":"private-text"}}));
    run.close("operator_stop").unwrap();
    let mut output = vec![];
    export(dir.path(), 4, &session.id, &mut output).unwrap();
    let diagnostic = String::from_utf8(output).unwrap();
    assert_eq!(diagnostic.matches("\"voice_stop\"").count(), 2);
    assert!(diagnostic.contains(
        "打断 #5 · 上一帧有角色声音 · 本机处理 37.601 ms · 淡出 144 点 · 节目采样 48144"
    ));
    assert!(diagnostic.contains("打断 #7 · 上一帧无角色声音"));
    assert!(!diagnostic.contains("private-"));
}

#[test]
fn shutdown_notes_distinguish_socket_loss_without_logging_the_peer_or_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let session = spec(4, 813);
    let mut run = Journal::begin(
        dir.path(),
        &session,
        "external",
        "",
        &[target("private-key")],
    )
    .unwrap();
    let events = run.reporter();
    for end in ["publisher", "eof", "operator", "error", "private-upstream"] {
        events.observe(&json!({"ingest_end":end,"message":"private-data"}));
    }
    for end in ["sent", "timeout", "unconfirmed", "private-reply"] {
        events.observe(&json!({"destination":"main","publish_end":end,"text":"private-data"}));
    }
    events.observe(&json!({"publish_cutoff":true}));
    run.close("operator_stop").unwrap();
    let mut output = vec![];
    export(dir.path(), 4, &session.id, &mut output).unwrap();
    let diagnostic = String::from_utf8(output).unwrap();
    assert_eq!(diagnostic.matches("\"ingest_end\"").count(), 4);
    assert_eq!(diagnostic.matches("\"publish_end\"").count(), 4);
    assert!(!diagnostic.contains("private-") && !diagnostic.contains("test.invalid"));
    for label in [
        "上游已发送结束指令",
        "未收到结束指令",
        "本机已写出结束指令",
        "结束指令写入超时",
        "推流收尾超过时限",
    ] {
        assert!(diagnostic.contains(label));
    }
}

#[test]
fn worker_minutes_replace_partial_snapshots_and_do_not_cross_rooms() {
    use orange_program::resources::{Accumulator, Reading};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let first = spec(1, 800);
    let mut run = Journal::begin(dir, &first, "scene", "", &[target("test-key")]).unwrap();
    let report = run.reporter();
    let mut samples = Accumulator::default();
    let mut record_sample = |ms: u64, bytes: u64| {
        let m = samples
            .with_graphics(
                ms,
                1 + ms,
                Some(Reading {
                    cpu_us: ms * 500,
                    rss_bytes: bytes,
                }),
                None,
                Some(orange_program::resources::Graphics {
                    adapters: 1,
                    local_bytes: bytes,
                    local_budget_bytes: 175,
                    nonlocal_bytes: None,
                    nonlocal_budget_bytes: None,
                    over_budget: bytes > 175,
                }),
            )
            .unwrap();
        report.resources(m);
        m
    };
    let old = record_sample(0, 100);
    let baseline = record_sample(5000, 200);
    report.resources(old);
    let next = record_sample(65_000, 150);
    report.resources(baseline);
    run.close("operator_stop").unwrap();
    let stored = record(dir, 1, &first.id).unwrap();
    assert_eq!(stored.resources, [baseline, next]);
    assert_eq!(stored.resources[0].cpu_percent(), Some(50.));
    let gpu = stored.resources[0].graphics.unwrap();
    assert_eq!(
        (gpu.samples, gpu.over_budget_samples, gpu.peak_local_bytes),
        (2, 1, 200)
    );
    assert!(record(dir, 2, &first.id).is_err());
    let mut bytes = vec![];
    export(dir, 1, &first.id, &mut bytes).unwrap();
    let diagnostic = String::from_utf8(bytes).unwrap();
    assert!(!diagnostic.contains("test-key") && !diagnostic.contains("test.invalid"));
    let rows: Vec<_> = diagnostic
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|r| r["type"] == "process_minute")
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["stats"], json!(next));
    assert_eq!(
        rows[0]["stats"]["graphics"]["latest"]["local_budget_bytes"],
        175
    );
    let db = rusqlite::Connection::open(dir.join("studio.sqlite3")).unwrap();
    db.execute(
        "UPDATE process_minutes SET stats=?1 WHERE session=?2 AND minute=1",
        rusqlite::params![r#"{"extra":"private-detail"}"#, first.id],
    )
    .unwrap();
    drop(db);
    let partial = record(dir, 1, &first.id).unwrap();
    assert_eq!(partial.resources, [baseline]);
    assert_eq!(partial.unreadable_resources, 1);
    let mut bytes = vec![];
    export(dir, 1, &first.id, &mut bytes).unwrap();
    let clean = String::from_utf8(bytes).unwrap();
    assert!(clean.contains("\"unreadable\":true") && !clean.contains("private-detail"));
    let other = spec(2, 801);
    Journal::begin(dir, &other, "scene", "", &[])
        .unwrap()
        .close("operator_stop")
        .unwrap();
    assert!(record(dir, 2, &other.id).unwrap().resources.is_empty());
}

#[test]
fn checks_track_actual_connections_not_destination_totals_or_the_last_200_events() {
    use orange_program::viewing::{Check, Receiver::*};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let session = spec(1, 145);
    let mut a = target("one");
    a.id = "private-main".into();
    let mut b = target("two");
    b.id = "private-backup".into();
    let mut run = Journal::begin(dir, &session, "scene", "", &[a, b]).unwrap();
    let events = run.reporter();
    let check = |n: u64, connection, receiver, sound| Check {
        request_id: format!("{n:032x}"),
        destination: "private-main".into(),
        connection,
        receiver,
        picture: true,
        sound,
        evidence_sha256: Some("ab".repeat(32)),
    };
    // The database writer can be behind the operator's acknowledgement.
    let ok = check(1, 7, PlatformPlayer, true);
    let saved = observe_viewer(dir, 1, &session.id, &ok, || true).unwrap();
    let changed = check(2, 7, PlatformPlayer, false);
    observe_viewer(dir, 1, &session.id, &changed, || true).unwrap();
    assert_eq!(
        observe_viewer(dir, 1, &session.id, &ok, || false)
            .unwrap()
            .sequence,
        saved.sequence
    );
    observe_viewer(
        dir,
        1,
        &session.id,
        &check(3, 7, ControlledReceiver, true),
        || true,
    )
    .unwrap();
    assert!(
        observe_viewer(
            dir,
            1,
            &session.id,
            &check(4, 8, PlatformPlayer, true),
            || false
        )
        .is_err()
    );
    for signal in [
        json!({"destination":"private-main","state":"sending","connection":7,"media_bytes":15}),
        json!({"destination":"private-main","state":"sending","connection":7,"media_bytes":25}),
        json!({"destination":"private-main","completed_connection":7,"completed_bytes":30}),
        json!({"destination":"private-main","state":"retrying"}),
        json!({"destination":"private-main","state":"connecting"}),
        json!({"destination":"private-main","state":"sending","connection":8,"media_bytes":42}),
        json!({"destination":"private-main","completed_connection":8,"completed_bytes":42}),
        json!({"destination":"private-main","state":"waiting_keyframe","connection":9,"media_bytes":0}),
        json!({"destination":"private-main","completed_connection":9,"completed_bytes":0}),
        json!({"destination":"private-backup","state":"sending","connection":7,"media_bytes":63}),
    ] {
        events.observe(&signal);
    }
    // Same connection number on another destination cannot inherit checks.
    observe_viewer(
        dir,
        1,
        &session.id,
        &check(5, 8, ControlledReceiver, true),
        || true,
    )
    .unwrap();
    for connection in 10..=210 {
        events.observe(&json!({"destination":"private-main","completed_connection":connection,"completed_bytes":10}));
    }
    // A repeated final count from an older connection contributes no bytes.
    events.observe(
        &json!({"destination":"private-main","completed_connection":7,"completed_bytes":30}),
    );
    let started = std::time::Instant::now();
    observe_viewer(
        dir,
        1,
        &session.id,
        &check(6, 210, PlatformPlayer, true),
        || true,
    )
    .inspect_err(|e| {
        // CI can report this bounded classification without publishing
        // database paths, row contents or the operator's observation.
        let code = e
            .downcast_ref::<rusqlite::Error>()
            .and_then(|err| err.sqlite_error())
            .map_or(0, |err| err.extended_code);
        eprintln!(
            "Viewer check after burst {code} {}",
            started.elapsed().as_millis()
        );
    })
    .unwrap();
    run.close("operator_stop").unwrap();
    let log = record(dir, 1, &session.id).unwrap();
    assert_eq!(log.lost, 0);
    let primary = log.outputs.iter().find(|o| o.id == "private-main").unwrap();
    assert_eq!(primary.bytes, 30 + 42 + 201 * 10);
    assert_eq!(
        primary.minutes.iter().map(|m| m.media_bytes).sum::<u64>(),
        primary.bytes
    );
    let links = |id: &str| &log.outputs.iter().find(|o| o.id == id).unwrap().connections;
    let main = links("private-main");
    assert_eq!(
        (
            main.total,
            main.both,
            main.partial_or_missing,
            main.unchecked
        ),
        (203, 1, 1, 201)
    );
    assert_eq!(main.recent.len(), 200);
    let main_review = log
        .trial
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .find(|l| l.id == "private-main")
        .unwrap();
    assert_eq!(
        (
            main_review.connections,
            main_review.platform_av,
            main_review.platform_incomplete,
            main_review.unchecked,
            main_review.controlled
        ),
        (203, 1, 1, 201, 2)
    );
    assert_eq!(main.recent[0].connection, 210);
    assert!(main.recent[0].first_report_ms.is_none());
    assert!(main.recent[0].last_progress_ms.is_none());
    assert!(main.recent[0].closed_ms.is_some());
    let other = links("private-backup");
    assert_eq!((other.total, other.unchecked), (1, 1));
    assert!(other.recent[0].controlled.is_none() && other.recent[0].closed_ms.is_none());
    let mut data = Vec::new();
    export(dir, 1, &session.id, &mut data).unwrap();
    let body = String::from_utf8(data).unwrap();
    for private in [
        "private-main",
        "private-backup",
        "test.invalid",
        &ok.request_id,
        ok.evidence_sha256.as_ref().unwrap(),
    ] {
        assert!(!body.contains(private));
    }
    let rows = body
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .filter(|r| r["type"] == "output_connection")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 204);
    let first = rows
        .iter()
        .find(|r| r["stats"]["media_bytes"] == 30)
        .unwrap();
    assert_eq!(first["stats"]["connection"], 7);
    assert_eq!(first["stats"]["platform"]["sound"], false);
    assert_eq!(first["stats"]["controlled"]["sound"], true);
    assert!(first["stats"]["closed_ms"].is_number());
    let next = rows.iter().find(|r| r["stats"]["connection"] == 8).unwrap();
    assert_eq!(next["destination"], first["destination"]);
    assert!(next["stats"]["platform"].is_null());
    assert_eq!(next["stats"]["controlled"]["picture"], true);
}

#[test]
fn comment_log_is_scoped_terminal_and_contains_no_viewer_content() {
    let dir = tempfile::tempdir().unwrap();
    let session = spec(1, 32);
    let mut out = target("private-key");
    out.id = "target-1".into();
    out.platform = orange_program::output::Platform::Youtube;
    let mut journal = Journal::begin(dir.path(), &session, "scene", "", &[out]).unwrap();
    let reporter = journal.reporter();
    for item in [
        json!({"generation":4,"state":"thinking","comment":{"target":1,"connection":9,"number":1},"question":"private-comment"}),
        json!({"generation":4,"state":"awaiting_review","draft":"private-draft"}),
        json!({"generation":4,"state":"cancelled"}),
        json!({"generation":4,"state":"finished","utterance":"private-stale"}),
        json!({"generation":6,"state":"thinking","comment":{"target":1,"connection":11,"number":2}}),
        json!({"generation":6,"state":"approved","draft":"private-edits"}),
        json!({"generation":6,"state":"finished"}),
        json!({"generation":7,"state":"thinking","comment":{"target":2,"connection":13,"number":3}}),
        json!({"generation":8,"state":"speaking"}),
    ] {
        reporter.observe(&json!({"cue":item}));
    }
    journal.close("operator_stop").unwrap();
    let r = record(dir.path(), 1, &session.id).unwrap();
    assert_eq!(r.answers.len(), 2);
    assert_eq!((r.answers[0].generation, r.answers[0].connection), (6, 11));
    assert!(r.answers[0].approved_ms.is_some());
    assert_eq!(r.answers[1].state, "cancelled");
    assert!(r.answers[1].approved_ms.is_none());
    assert!(record(dir.path(), 2, &session.id).is_err());
    let mut bytes = vec![];
    export(dir.path(), 1, &session.id, &mut bytes).unwrap();
    let raw = String::from_utf8(bytes).unwrap();
    for value in ["private-", "test.invalid", "target-1"] {
        assert!(!raw.contains(value));
    }
    let audience = raw
        .lines()
        .map(|r| serde_json::from_str::<serde_json::Value>(r).unwrap())
        .filter(|r| r["type"] == "studio_answer")
        .collect::<Vec<_>>();
    assert_eq!(audience.len(), 2);
    assert!(audience.iter().all(|r| r["destination"] == "output-1"));
}

#[test]
fn frozen_session_reserves_room_and_target_and_counts_attempts_once() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let a = spec(1, 11);
    let b = spec(2, 12);
    let mut portrait = target("secret-a");
    portrait.platform = orange_program::output::Platform::Youtube;
    portrait.canvas = Some(orange_program::canvas::Canvas::Portrait);
    let mut live = Journal::begin(dir, &a, "native", "开场词 A", &[portrait]).unwrap();
    assert!(Journal::begin(dir, &spec(1, 99), "native", "", &[target("secret-other")]).is_err());
    assert!(Journal::begin(dir, &b, "external", "", &[target("secret-a")]).is_err());
    assert!(sessions(dir, 2).unwrap().is_empty());
    let mut second = Journal::begin(dir, &b, "external", "", &[target("secret-b")]).unwrap();
    assert!(sessions(dir, 1).unwrap()[0].end.is_none());
    assert!(end_reason(dir, &a.id).unwrap().is_none());
    let reporter = live.reporter();
    reporter.recording(RecordingFile {
        clock: None,
        kept: false,
        path: "private-dir/hidden.mp4".into(),
        canvas: "portrait".into(),
        complete: true,
        bytes: 428,
        duration_ms: 90,
        expired: false,
    });
    for msg in [
        json!({"destination":"main","state":"connecting","media_bytes":0}),
        json!({"destination":"main","state":"sending","media_bytes":300,"quality":{"skipped_frames":7,"queue_peak":4,"lagged_packets":1,"media_kbps":1700,"video_fps":29.91,"unsafe":"private-transcript"}}),
        json!({"destination":"main","state":"sending","media_bytes":400,"quality":{"skipped_frames":7,"queue_peak":12,"lagged_packets":3}}),
        json!({"destination":"main","completed_bytes":450}),
        json!({"destination":"main","state":"retrying","error_kind":"ConnectionReset"}),
        json!({"destination":"main","state":"connecting","media_bytes":0}),
        json!({"destination":"main","state":"sending","media_bytes":180}),
        json!({"cue":{"generation":2,"state":"finished","utterance":"private-transcript"}}),
    ] {
        reporter.observe(&msg);
    }
    let check = orange_program::viewing::Check {
        request_id: "a2".repeat(16),
        destination: "main".into(),
        connection: 2,
        receiver: orange_program::viewing::Receiver::ControlledReceiver,
        picture: true,
        sound: false,
        evidence_sha256: Some("b3".repeat(32)),
    };
    observe_viewer(dir, 1, &a.id, &check, || true).unwrap();
    live.close("operator_stop").unwrap();
    second.close("operator_stop").unwrap();
    let r = record(dir, 1, &a.id).unwrap();
    assert_eq!(r.opening, "开场词 A");
    assert_eq!(r.outputs[0].bytes, 630);
    let route = &r.outputs[0];
    assert_eq!(
        route.minutes.iter().map(|m| m.media_bytes).sum::<u64>(),
        630
    );
    assert_eq!(
        route.minutes.iter().map(|m| m.skipped_frames).sum::<u64>(),
        7
    );
    assert_eq!(route.interruptions.len(), 1);
    let incident = &route.interruptions[0];
    assert!(incident.was_sending && incident.end_ms.is_some());
    assert_eq!(incident.outcome, timeline::Outcome::Resumed);
    assert_eq!(r.outputs[0].canvas, "portrait");
    assert_eq!(r.outputs[0].platform, "youtube");
    assert_eq!(record(dir, 2, &b.id).unwrap().outputs[0].platform, "custom");
    assert_eq!(record(dir, 2, &b.id).unwrap().outputs[0].canvas, "source");
    assert_eq!(r.outputs[0].retries, 1);
    assert_eq!(r.revision, 3);
    assert_eq!(r.lost, 0);
    assert!(record(dir, 2, &a.id).is_err());
    let mut export = Vec::new();
    orange_sessions::export(dir, 1, &a.id, &mut export).unwrap();
    let lines = String::from_utf8(export).unwrap();
    assert_eq!(
        end_reason(dir, &a.id).unwrap().as_deref(),
        Some("operator_stop")
    );
    assert!(lines.contains("\"queue_peak\":12") && lines.contains("\"last_video_fps\":29.91"));
    assert!(lines.contains("\"container\":\"mp4\""));
    let rows: Vec<serde_json::Value> = lines
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows[0]["version"], 2);
    assert!(
        rows.iter()
            .any(|v| v["type"] == "output_minute" && v["destination"] == "output-1")
    );
    assert!(
        rows.iter()
            .any(|v| v["type"] == "output_interruption" && v["stats"]["outcome"] == "resumed")
    );
    let viewer = rows.iter().find(|r| r["type"] == "viewer_check").unwrap();
    assert_eq!(viewer["destination"], "output-1");
    assert_eq!(viewer["picture"], true);
    assert_eq!(viewer["sound"], false);
    assert_eq!(r.viewing[0].check, check);
    for private in [
        &check.request_id,
        check.evidence_sha256.as_ref().unwrap(),
        &check.destination,
    ] {
        assert!(!lines.contains(private));
    }
    assert!(lines.contains("\"canvas\":\"portrait\""));
    assert!(lines.contains("\"platform\":\"youtube\""));
    for private in [
        "开场词 A",
        "secret-a",
        "private-transcript",
        "rtmp://",
        "test.invalid",
        "private-dir",
        "hidden.mp4",
    ] {
        assert!(!lines.contains(private));
    }
    assert!(
        lines
            .lines()
            .all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok())
    );
    assert!(lines.contains("ConnectionReset") && lines.contains("operator_stop"));
    assert!(r.events.iter().all(|e| !e.3.contains("private-transcript")));
    let mut next = Journal::begin(dir, &spec(2, 13), "native", "", &[target("secret-a")]).unwrap();
    next.close("operator_stop").unwrap();
}
