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
