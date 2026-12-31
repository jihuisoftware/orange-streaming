use super::*;
use orange_program::{canvas::Canvas, output::Platform, viewing::Tracks};

#[test]
fn room_monitor_never_calls_a_partial_stream_healthy() {
    let mut d = Output {
        slot: 1,
        canvas: Some(Canvas::Portrait),
        platform: Platform::Custom,
        state: State::Sending,
        connection: 8,
        age_ms: Some(14),
        retries: 0,
        skipped: 0,
        kbps: None,
        fps: None,
        tracks: None,
    };
    assert!(delivery(&d, 0).contains("待确认"));
    d.tracks = Some(Tracks {
        elapsed_ms: 60,
        audio_age_ms: None,
        video_age_ms: Some(14),
    });
    assert_eq!(delivery(&d, 0), "等待首个音频包");
    assert_eq!(delivery(&d, 2941), "音频超过 3 秒未发包");
    d.tracks = Some(Tracks {
        elapsed_ms: 3500,
        audio_age_ms: Some(14),
        video_age_ms: Some(3000),
    });
    assert_eq!(delivery(&d, 0), "音画发送中");
    assert_eq!(delivery(&d, 1), "视频超过 3 秒未发包");
    assert_eq!(delivery(&d, 3001), "音画超过 3 秒未发包");
    d.state = State::Disabled;
    assert_eq!(delivery(&d, 3001), "已停用");
}
