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
