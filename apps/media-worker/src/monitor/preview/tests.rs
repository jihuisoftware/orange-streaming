use super::*;
use serde_json::json;

#[test]
fn preview_interest_expires_per_canvas_and_accepts_old_unspecified_requests() {
    let start = Instant::now();
    let mut d = Demand::default();
    d.request(Some(Canvas::Landscape), start);
    assert!(d.wanted(Canvas::Landscape, start));
    assert!(!d.wanted(Canvas::Portrait, start));
    d.request(Some(Canvas::Portrait), start + Duration::from_secs(1));
    let later = start + Duration::from_secs(2);
    assert!(!d.wanted(Canvas::Landscape, later));
    assert!(d.wanted(Canvas::Portrait, later));
    d.request(None, later);
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        assert!(d.wanted(canvas, later));
        assert!(!d.wanted(canvas, later + Duration::from_secs(2)));
    }
}

#[test]
fn room_overview_never_reads_a_clean_only_picture_from_the_desk() {
    let mut cache = Pictures::default();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let private = canvas == Canvas::Portrait;
        cache.store(
            canvas,
            json!({"canvas":canvas,"captured_ms":1234,"sample_48k":48000,
            "jpeg":if private{"private"}else{"public"}}),
            private,
        );
    }
    assert_eq!(
        cache.local(Some(Canvas::Portrait)).unwrap()["jpeg"],
        "private"
    );
    assert!(cache.public(Canvas::Portrait).is_none());
    for blocked in [None, Some(Canvas::Portrait)] {
        let frames = cache.overview(blocked);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].jpeg, "public");
    }
    assert!(cache.overview(Some(Canvas::Landscape)).is_empty());
}

#[test]
fn a_failed_jpeg_attempt_is_never_repeated_or_carried_to_the_next_canvas() {
    let frame = Thumbnail::new(&[], (1280, 720));
    assert!(frame.jpeg().is_none());
    assert!(frame.jpeg().is_none());
    assert_eq!(frame.attempts(), 1);
    let raw = vec![255; 320 * 180 * 4];
    let fresh = Thumbnail::new(&raw, (320, 180));
    assert!(fresh.jpeg().is_some());
    assert_eq!(fresh.attempts(), 1);
}
