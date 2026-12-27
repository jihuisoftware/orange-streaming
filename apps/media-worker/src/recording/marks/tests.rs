use super::*;
#[test]
fn failed_or_missing_receipts_never_get_a_saved_label() {
    let (tx, receipt) = mpsc::sync_channel(1);
    let mut state = State {
        version: 1,
        last: Some(Last {
            run: 1,
            part: 1,
            at_ms: 250,
            category: Category::Highlight,
            saved: None,
            receipt,
        }),
    };
    let pending = state.snapshot(true);
    assert_eq!(pending["last"]["state"], "saving");
    assert_eq!(pending["ready"], false);
    drop(tx);
    let offline = state.snapshot(false);
    assert_eq!(offline["last"]["state"], "failed");
    assert_eq!(offline["ready"], false);
    assert_eq!(state.snapshot(true)["ready"], true);
    state.version = LIMIT;
    assert_eq!(state.snapshot(true)["ready"], false);
}
#[test]
fn a_stalled_video_clock_loses_eligibility_even_if_audio_continues() {
    use super::super::Progress;
    use std::time::{Duration, Instant};
    let mut p = Progress {
        duration_ms: 9000,
        latest_video_ms: Some(4500),
        latest_video_at: Some(Instant::now() - Duration::from_secs(4)),
        ..Default::default()
    };
    assert_eq!(p.mark_position(), None);
    p.latest_video_at = Some(Instant::now());
    assert_eq!(p.mark_position(), Some(4500));
}

#[test]
fn signed_composition_offsets_never_wrap_into_future_positions() {
    assert_eq!(flv_picture_ms(100, &[0x27, 1, 255, 255, 216, 2]), Some(60));
    assert_eq!(flv_picture_ms(10, &[0x27, 1, 255, 255, 216, 2]), None);
    assert_eq!(flv_picture_ms(3, &[0x17, 0, 0, 0, 0, 1]), None);
    assert_eq!(flv_picture_ms(3, &[0x17, 1]), None);
}
