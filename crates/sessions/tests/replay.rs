//! These are journal fixtures. The labelled hosts never receive a connection.
use orange_program::{output::Platform, viewing::Receiver};
use orange_sessions::{
    Journal, Launch, Target, export, record, record_page,
    replay::{self, Finding, Key, Reply, Request},
};
use serde_json::{Value, json};

fn start(dir: &std::path::Path, room: i64, host: &str) -> (Journal, Request) {
    let spec = Launch {
        id: format!("{room:032x}"),
        room_id: room,
        revision: 1,
        title: "fixture".into(),
        actor_key: "scene".into(),
    };
    let mut out = Target::new(
        "target-1".into(),
        host.into(),
        &format!("rtmp://{host}/app"),
        "private-key",
    );
    out.platform = Platform::Twitch;
    let run = Journal::begin(dir, &spec, "scene", "", &[out]).unwrap();
    let request = Request {
        key: Key {
            room,
            session: spec.id,
            number: 1,
            generation: 5,
            destination: "target-1".into(),
            connection: 9,
        },
        request_id: "ac".repeat(16),
        previous: None,
        finding: Finding {
            receiver: Receiver::PlatformPlayer,
            picture: true,
            reply: Reply::Complete,
            position_ms: Some(12600),
            evidence_sha256: Some("de".repeat(32)),
        },
    };
    (run, request)
}

fn emit(run: &Journal, generation: i64, number: i64, approved: bool, end: &str) {
    let r = run.reporter();
    let send = |cue| r.observe(&json!({"cue":cue}));
    send(
        json!({"generation":generation,"state":"thinking","comment":{"target":1,"connection":9,"number":number},"question":"private-chat"}),
    );
    if approved {
        send(json!({"generation":generation,"state":"approved","draft":"private-draft"}));
    }
    send(
        json!({"generation":generation,"state":end,"utterance":"private-voice","start_sample_48k":96000,"samples":72000}),
    );
}

#[test]
fn closed_answer_keeps_revisions_per_receiver_without_rewriting_live_history() {
    let home = tempfile::tempdir().unwrap();
    let d = home.path();
    let (mut run, q) = start(d, 1, "fixture.invalid");
    emit(&run, 5, 1, true, "finished");
    emit(&run, 8, 2, true, "cancelled");
    emit(&run, 11, 3, false, "finished");
    run.reporter().observe(
        &json!({"cue":{"generation":8,"state":"finished","start_sample_48k":10,"samples":30}}),
    );
    assert!(replay::save(d, &q).is_err());
    run.close("operator_stop").unwrap();
    let k = &q.key;
    for bad in [
        Key {
            room: 2,
            ..k.clone()
        },
        Key {
            session: "0".repeat(32),
            ..k.clone()
        },
        Key {
            destination: "target-2".into(),
            ..k.clone()
        },
        Key {
            connection: 11,
            ..k.clone()
        },
        Key {
            number: 3,
            ..k.clone()
        },
        Key {
            generation: 7,
            ..k.clone()
        },
        Key {
            number: 2,
            generation: 8,
            ..k.clone()
        },
        Key {
            number: 3,
            generation: 11,
            ..k.clone()
        },
    ] {
        assert!(
            replay::save(
                d,
                &Request {
                    key: bad,
                    ..q.clone()
                }
            )
            .is_err()
        );
    }
    let mut invalid = q.clone();
    invalid.finding.evidence_sha256 = Some("private-evidence-file".into());
    assert!(replay::save(d, &invalid).is_err());
    invalid.finding = q.finding.clone();
    invalid.finding.position_ms = Some(u64::MAX);
    assert!(replay::save(d, &invalid).is_err());
    let first = replay::save(d, &q).unwrap();
    assert_eq!(first, replay::save(d, &q).unwrap());
    let mut local = q.clone();
    local.finding.receiver = Receiver::ControlledReceiver;
    assert!(replay::save(d, &local).is_err());
    local.request_id = "bd".repeat(16);
    let second = replay::save(d, &local).unwrap();
    assert_ne!(first.sequence, second.sequence);
    assert_eq!(
        record(d, 1, &k.session)
            .unwrap()
            .replay_summary
            .platform_picture_and_full_reply,
        1
    );
    let mut correction = q.clone();
    correction.request_id = "cf".repeat(16);
    correction.finding.reply = Reply::Partial;
    correction.finding.evidence_sha256 = None;
    assert!(replay::save(d, &correction).is_err());
    correction.previous = Some(second.sequence);
    assert!(replay::save(d, &correction).is_err());
    correction.previous = Some(first.sequence);
    let third = replay::save(d, &correction).unwrap();
    assert_eq!(first, replay::save(d, &q).unwrap());
    correction.request_id = "ea".repeat(16);
    assert!(replay::save(d, &correction).is_err());
    let record = record(d, 1, &k.session).unwrap();
    assert_eq!(
        record.replay_summary,
        replay::Summary {
            selections: 3,
            completed_approved: 1,
            controlled_reviewed: 1,
            platform_reviewed: 1,
            platform_picture_and_full_reply: 0
        }
    );
    assert!(record.viewing.is_empty());
    assert_eq!(record.outputs[0].connections.both, 0);
    assert!(record.answers[1].programme.is_none());
    let a = &record.answers[2];
    assert_eq!(a.platform_replay.as_ref(), Some(&third));
    assert_eq!(a.controlled_replay.as_ref(), Some(&second));
    assert_eq!(
        a.programme,
        Some(replay::Programme {
            start_sample_48k: 96000,
            samples: 72000
        })
    );
    let mut out = vec![];
    export(d, 1, &k.session, &mut out).unwrap();
    let body = String::from_utf8(out).unwrap();
    for s in [
        "private-",
        "target-1",
        "fixture.invalid",
        &q.request_id,
        &local.request_id,
        q.finding.evidence_sha256.as_ref().unwrap(),
    ] {
        assert!(!body.contains(s));
    }
    let rows = body
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter(|v| v["type"] == "answer_replay")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["has_evidence"], true);
    assert_eq!(rows[1]["receiver"], "controlled_receiver");
    assert_eq!(rows[2]["previous"], first.sequence);
    assert_eq!(rows[2]["reply"], "partial");
    assert!(
        rows.iter()
            .all(|v| v["destination"] == "output-1" && v["number"] == 1 && v["connection"] == 9)
    );
}

#[test]
fn manual_selection_is_recorded_once_and_keeps_the_standard_approval_and_replay_rules() {
    let home = tempfile::tempdir().unwrap();
    let d = home.path();
    let (mut run, q) = start(d, 1, "fixture.invalid");
    let r = run.reporter();
    let manual = json!({"cue":{"generation":5,"state":"awaiting_review","manual":true,
        "comment":{"target":1,"connection":9,"number":1},"draft":"private-line"}});
    r.observe(&manual);
    r.observe(&json!({"cue":{"generation":5,"state":"approved"}}));
    r.observe(&json!({"cue":{"generation":5,"state":"finished","start_sample_48k":48000,"samples":72000,"utterance":"private-voice"}}));
    r.observe(&manual);
    emit(&run, 8, 2, true, "finished");
    r.observe(
        &json!({"cue":{"generation":8,"state":"awaiting_review","manual":true,
        "comment":{"target":1,"connection":9,"number":2}}}),
    );
    drop(r);
    run.close("operator_stop").unwrap();
    let id = &q.key.session;
    let log = record(d, 1, id).unwrap();
    assert_eq!(log.answers.len(), 2);
    assert!(!log.answers[0].manual);
    let a = &log.answers[1];
    assert!(a.manual && a.approved_ms.is_some());
    assert_eq!(a.state, "finished");
    assert_eq!(a.programme.unwrap().samples, 72000);
    replay::save(d, &q).unwrap();
    assert_eq!(
        record(d, 1, id).unwrap().replay_summary.platform_reviewed,
        1
    );
    let mut bytes = Vec::new();
    export(d, 1, id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("private-"));
    let methods = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["type"] == "studio_answer")
        .map(|v| v["method"].clone())
        .collect::<Vec<_>>();
    assert_eq!(methods, ["model", "operator"]);
}

#[test]
fn old_history_and_loopback_are_never_counted_as_platform_playback() {
    let home = tempfile::tempdir().unwrap();
    let d = home.path();
    let (mut run, q) = start(d, 1, "127.0.0.1");
    emit(&run, 5, 1, true, "finished");
    run.close("operator_stop").unwrap();
    let id = &q.key.session;
    replay::save(d, &q).unwrap();
    let first = record(d, 1, id).unwrap();
    assert_eq!(first.replay_summary.platform_reviewed, 0);
    assert!(first.answers[0].platform_replay.is_some());
    let db = rusqlite::Connection::open(d.join("studio.sqlite3")).unwrap();
    db.execute_batch(
        "DROP TABLE answer_replays; DROP TABLE answer_programme; DROP TABLE manual_answers; DELETE FROM progress_sources;",
    )
    .unwrap();
    drop(db);
    let old = record(d, 1, id).unwrap();
    assert!(old.answers[0].programme.is_none() && old.answers[0].platform_replay.is_none());
    assert!(!old.answers[0].manual);
    assert_eq!(old.replay_summary.completed_approved, 1);
    replay::save(d, &q).unwrap();
    assert_eq!(
        record(d, 1, id).unwrap().replay_summary.platform_reviewed,
        0
    );
}

#[test]
fn older_selections_are_accessible_and_each_page_uses_the_full_summary() {
    let home = tempfile::tempdir().unwrap();
    let d = home.path();
    let (mut run, q) = start(d, 1, "fixture.invalid");
    emit(&run, 5, 1, true, "finished");
    run.close("operator_stop").unwrap();
    let id = &q.key.session;
    let db = rusqlite::Connection::open(d.join("studio.sqlite3")).unwrap();
    db.execute(
        "WITH RECURSIVE entries(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM entries WHERE n<201)
        INSERT INTO studio_answers SELECT ?1,n+10,n,'target-1',9,'rejected',1,NULL,2 FROM entries",
        [id],
    )
    .unwrap();
    drop(db);
    replay::save(d, &q).unwrap();
    let recent = record(d, 1, id).unwrap();
    assert_eq!(recent.answers.len(), 200);
    assert_eq!(recent.answers.last().unwrap().number, 2);
    let old = record_page(d, 1, id, 1).unwrap();
    assert_eq!(old.answers.len(), 1);
    assert_eq!(old.answers[0].number, 1);
    assert_eq!(recent.replay_summary, old.replay_summary);
    assert_eq!(old.replay_summary.platform_picture_and_full_reply, 1);
    assert!(record_page(d, 2, id, 1).is_err());
    assert!(record_page(d, 1, id, u64::MAX).is_err());
}
