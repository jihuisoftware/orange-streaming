use super::*;

fn resume<const N: usize>(mac: bool) {
    let now = Instant::now();
    let reserve = shared_reserve(N, mac);
    let mut b = Buffer {
        instance: Some(1),
        ..Default::default()
    };
    b.opened();
    let source: Vec<i16> = (0..(MAX_FRAMES + 3 * N + 480) as i16).collect();
    b.submit(&source[..MAX_FRAMES], now, false);
    let first = b.read_with_reserve::<N>(now, reserve);
    assert_eq!(first.pcm, source[..N]);
    assert_eq!(b.dropped, 0);

    let end = MAX_FRAMES + N + 480;
    b.submit(&source[MAX_FRAMES..end], now, false);
    assert_eq!((b.signal_breaks, b.dropped), (1, 480));
    let recovered = b.read_with_reserve::<N>(now, reserve);
    let start = end - N - reserve;
    assert!(recovered.reset);
    assert_eq!(recovered.queued, N + reserve);
    assert_eq!(recovered.pcm, source[start..start + N]);
    assert_eq!(b.data.len(), reserve);
    let discarded = (MAX_FRAMES - N - reserve) as u64;
    assert_eq!(b.dropped, discarded + 480);
    assert_eq!(b.timeout_dropped, 0);
    assert_eq!(b.recovery_dropped, discarded);

    // A slightly early packet and the next short delivery should both fit.
    let mut cursor = end;
    for (i, count) in [N + 480, N - 480].into_iter().enumerate() {
        b.submit(&source[cursor..cursor + count], now, false);
        cursor += count;
        let next = b.read_with_reserve::<N>(now, reserve);
        assert!(!next.reset);
        let offset = start + (i + 1) * N;
        assert_eq!(next.pcm, source[offset..offset + N]);
    }
    assert_eq!(b.data.len(), reserve);
    assert_eq!(
        (b.signal_breaks, b.dropped, b.gaps),
        (1, discarded + 480, 0)
    );
}

// Exercise one possible ordering with the 97,055 us delivery interval
// measured on an Apple silicon runner. The native report has no PCM trace.
#[test]
fn mac_recovery_spans_two_25fps_ticks_between_deliveries() {
    const N: usize = 1920;
    let origin = Instant::now();
    let reserve = shared_reserve(N, true);
    let mut b = Buffer {
        instance: Some(1),
        ..Default::default()
    };
    b.opened();
    let source: Vec<i16> = (1..=24000).collect();
    b.submit(&source[..MAX_FRAMES], origin, false);
    assert_eq!(b.read_with_reserve::<N>(origin, reserve).pcm, source[..N]);
    let mut end = MAX_FRAMES + N + 480;
    b.submit(&source[MAX_FRAMES..end], origin, false);
    let start = end - N - reserve;
    for tick in 0..8 {
        let at = origin + Duration::from_millis(40 * tick);
        if (1..=3).contains(&tick) {
            b.submit(&source[end..end + N], at, false);
            end += N;
        } else if tick == 6 {
            let burst = origin + Duration::from_micros(217_055);
            b.submit(&source[end..end + 4800], burst, false);
        }
        let read = b.read_with_reserve::<N>(at, reserve);
        assert_eq!(read.consumed, N, "tick {tick}");
        assert_eq!(read.reset, tick == 0);
        let offset = start + tick as usize * N;
        assert_eq!(read.pcm, source[offset..offset + N]);
    }
    assert_eq!(b.longest_delivery, Duration::from_micros(97_055));
    assert_eq!((b.signal_breaks, b.gaps, b.recovery_dropped), (1, 0, 1920));
    // Do not conceal a real underflow when delivery stops altogether.
    let short = b.read_with_reserve::<N>(origin + Duration::from_millis(320), reserve);
    assert_eq!(short.consumed, 960);
    assert!(short.reset);
    assert_eq!((b.signal_breaks, b.gaps), (2, 1));
}

#[test]
fn shared_reader_recovers_headroom_after_overflow() {
    for mac in [false, true] {
        resume::<1920>(mac);
        resume::<1600>(mac);
    }
}

#[test]
fn full_buffers_without_a_live_subscriber_overflow_keep_their_read_position() {
    let now = Instant::now();
    for (shared, overflow, expired) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut b = Buffer {
            instance: shared.then_some(11),
            ..Default::default()
        };
        b.opened();
        b.submit(&[1; MAX_FRAMES], now, false);
        assert_eq!(b.block(now), [1; SAMPLES]);
        let n = SAMPLES + usize::from(overflow);
        b.submit(&vec![2; n], now, false);
        let at = if expired {
            now + MAX_AGE + Duration::from_millis(1)
        } else {
            now
        };
        let block = b.read_block::<SAMPLES>(at);
        assert_eq!(block.pcm, [if expired { 0 } else { 1 }; SAMPLES]);
        assert_eq!(b.recovery_dropped, 0);
        assert_eq!(b.dropped, u64::from(overflow));
    }
}
