use super::*;
#[test]
fn timings_are_once_per_generation_and_never_pool_reviews_or_different_models() {
    let make = |id, model: &str, review| Clock {
        id,
        model: model.into(),
        context: None,
        prepared_ms: None,
        admitted: Instant::now(),
        before_ms: 100,
        transcription_ms: Some(80),
        draft_ms: None,
        approved_ms: None,
        clause_ms: None,
        ready_ms: None,
        removed_samples: 0,
        review,
    };
    let mut t = Timings {
        running: Some(make(1, "a", true)),
        ..Default::default()
    };
    t.audible(2, 1920);
    assert!(t.speech.last.is_null());
    t.clause(1);
    t.ready(2, 3000);
    t.ready(1, 96);
    t.ready(1, 0);
    t.audible(1, 1920);
    assert_eq!(t.speech.last["trimmed_samples"], 96);
    let sum: u64 = [
        "transcription_ms",
        "delivery_ms",
        "first_clause_ms",
        "synthesis_ms",
        "playback_ms",
    ]
    .iter()
    .map(|key| t.speech.last[key].as_u64().unwrap())
    .sum();
    assert_eq!(t.speech.last["onset_ms"], sum);
    assert_eq!(t.speech.last["direct_turns"], 0);
    assert!(t.speech.last["p95_ms"].is_null());
    t.audible(1, 1920);
    t.record(make(2, "a", false), 8000);
    for i in 1..=30 {
        t.record(make(i + 2, "a", false), i * 100);
    }
    t.record(make(33, "a", true), 20000);
    assert_eq!(t.speech.last["direct_turns"], 30);
    assert_eq!(t.speech.last["p50_ms"], 1500);
    assert_eq!(t.speech.last["p95_ms"], 2900);
    t.record(make(34, "b", false), 3200);
    assert_eq!(t.speech.last["direct_turns"], 1);
    assert_eq!(t.speech.last["p95_ms"], 3200);
    assert!(!t.speech.last.to_string().contains("model"));
}

#[test]
fn each_input_has_its_own_model_window_and_only_delivered_generations_count() {
    let mut t = Timings::default();
    let make = |id, review| Clock::text(id, "private-model", review, 100, Some(130)).unwrap();
    for n in 1..=31 {
        t.record(make(n, false), n * 100);
    }
    assert_eq!(t.text.last["direct_turns"], 30);
    assert_eq!(t.text.last["p50_ms"], 1600);
    assert_eq!(t.text.last["p95_ms"], 3000);
    assert!(t.speech.last.is_null());
    let mut speech = make(32, false);
    speech.model = "other".into();
    speech.transcription_ms = Some(22);
    t.record(speech, 2540);
    let voice = t.speech.last.clone();
    t.running = Some(make(33, true));
    t.clause(34);
    t.ready(34, 99);
    t.audible(32, 1);
    assert_eq!(t.text.last["generation"], 31);
    t.draft(33);
    t.approved(33);
    t.clause(33);
    t.ready(33, 48);
    t.audible(33, 4800);
    t.audible(33, 9600);
    let row = &t.text.last;
    assert!(row["transcription_ms"].is_null());
    assert_eq!(row["onset_sample_48k"], 4800);
    assert_eq!(row["delivery_ms"], 30);
    assert_eq!(row["p95_ms"], 3000);
    assert_eq!(row["direct_turns"], 30);
    assert_eq!(row["trimmed_samples"], 48);
    assert_eq!(t.speech.last, voice);
    assert!(!row.to_string().contains("private"));
    let total: u64 = [
        "delivery_ms",
        "draft_ms",
        "review_ms",
        "resume_ms",
        "synthesis_ms",
        "playback_ms",
    ]
    .into_iter()
    .map(|k| row[k].as_u64().unwrap())
    .sum();
    assert_eq!(row["onset_ms"], total);
    t.record(
        Clock::text(34, "changed", false, 100, Some(130)).unwrap(),
        200,
    );
    assert_eq!(t.text.last["direct_turns"], 1);
    assert_eq!(t.speech.last, voice);
}

#[test]
fn operator_review_and_synthesis_are_independently_accounted() {
    let mut t = Timings::default();
    let mut clock = Clock::text(1, "private", true, 900, Some(925)).unwrap();
    clock.draft_ms = Some(620);
    clock.approved_ms = Some(5620);
    clock.clause_ms = Some(5630);
    clock.ready_ms = Some(5910);
    let r = t.record(clock, 6000);
    assert_eq!(r["first_clause_ms"], 5630);
    assert_eq!(r["review_ms"], 5000);
    assert_eq!(r["resume_ms"], 10);
    assert_eq!(r["synthesis_ms"], 280);
    assert_eq!(r["playback_ms"], 65);
    assert_eq!(r["direct_turns"], 0);
    assert!(r["p95_ms"].is_null());
}

#[test]
fn stale_or_unavailable_desktop_time_does_not_create_an_observation() {
    for now in [None, Some(99), Some(2101)] {
        assert!(Clock::text(1, "a", false, 100, now).is_none());
    }
    assert!(Clock::text(1, "a", false, 0, Some(100)).is_none());
    assert!(Clock::text(1, "a", false, 100, Some(2100)).is_some());
}
