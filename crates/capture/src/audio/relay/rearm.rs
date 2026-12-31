//! A healthy release drains the muted input before the new speech starts.
use super::*;

fn packet(start: i16, count: usize) -> Packet {
    Packet {
        status: PCM,
        skipped: 0,
        pcm: (0..count).map(|i| start + i as i16).collect(),
    }
}

fn primed<const N: usize>(mac: bool) -> Track {
    let track = Track(Arc::default());
    let now = Instant::now();
    {
        let mut b = track.0.lock().unwrap();
        let reserve = super::super::shared_reserve(N, mac);
        assert!(apply(&mut b, packet(-8000, 6720), 71, now));
        let muted = b.read_with_reserve::<N>(now, reserve);
        assert!(muted.pcm.iter().all(|v| *v < 0));
        if N == 1600 {
            assert_eq!(b.data.len() * 1000 / 48000, 106);
        }
    }
    track.clear();
    // The pull from the previous epoch has been discarded. Only these
    // new positive samples belong to the next speaking turn.
    assert!(apply(
        &mut track.0.lock().unwrap(),
        packet(1, 7200),
        71,
        now
    ));
    assert!(track.health().signal_live);
    track
}

async fn jitter<const N: usize>(mac: bool) {
    let track = primed::<N>(mac);
    let owner = Arc::downgrade(&track.0);
    let epoch = revision(&owner).unwrap();
    let mut expected = Some(epoch);
    let pending = deliver(
        &owner,
        epoch,
        71,
        Instant::now(),
        packet(7201, 960),
        &mut expected,
    );
    tokio::pin!(pending);
    tokio::select! {
        biased;
        _=&mut pending=>panic!("lost the first 480 fresh samples before the scheduled read"),
        _=tokio::task::yield_now()=>{}
    }
    tokio::time::advance(Duration::from_millis(12)).await;
    let first = track
        .0
        .lock()
        .unwrap()
        .read_with_reserve::<N>(Instant::now(), super::super::shared_reserve(N, mac));
    assert!(pending.await);
    assert!(first.reset && first.consumed == N);
    let b = track.0.lock().unwrap();
    assert_eq!(
        (
            b.space_waits,
            b.space_timeouts,
            b.dropped,
            b.signal_breaks,
            b.gaps
        ),
        (1, 0, 0, 0, 0)
    );
    assert!(b.signal_live && b.active && !b.discontinuity);
    assert_eq!(first.pcm.len() + b.data.len(), 8160);
    assert!(
        first
            .pcm
            .iter()
            .chain(&b.data)
            .enumerate()
            .all(|(i, n)| *n == i as i16 + 1)
    );
}

#[tokio::test(start_paused = true)]
async fn a_fresh_post_unlock_burst_can_wait_for_the_first_mix() {
    for mac in [true, false] {
        jitter::<1600>(mac).await;
        jitter::<1920>(mac).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_second_clear_discards_the_whole_pending_post_unlock_packet() {
    let track = primed::<1600>(true);
    let owner = Arc::downgrade(&track.0);
    let epoch = revision(&owner).unwrap();
    let mut expected = Some(epoch);
    {
        let pending = deliver(
            &owner,
            epoch,
            71,
            Instant::now(),
            packet(7201, 960),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("missing bounded post-flush wait"),
            _=tokio::task::yield_now()=>{}
        }
        track.clear();
        assert!(pending.await);
    }
    assert_eq!(expected, None);
    assert!(track.0.lock().unwrap().data.is_empty());
    assert!(track.health().signal_live);
    assert_eq!(track.read_block::<1600>().pcm, [0; 1600]);
}

#[tokio::test(start_paused = true)]
async fn actual_loss_during_refill_still_breaks_the_old_confirmation() {
    for (reset, skipped, count, waits) in [
        (false, 0, 960, 1),
        (true, 0, 960, 0),
        (false, 1, 960, 0),
        (false, 0, 2880, 0),
    ] {
        let track = primed::<1600>(true);
        let owner = Arc::downgrade(&track.0);
        let epoch = revision(&owner).unwrap();
        let mut expected = Some(epoch);
        let mut burst = packet(7201, count);
        if reset {
            burst.status = RESET;
        }
        burst.skipped = skipped;
        assert!(deliver(&owner, epoch, 71, Instant::now(), burst, &mut expected).await);
        let h = track.health();
        assert_eq!(
            (
                h.signal_live,
                h.signal_breaks,
                h.space_waits,
                h.space_timeouts
            ),
            (false, 1, waits, waits)
        );
        assert!(h.buffered_ms <= 160);
        if waits == 1 {
            assert_eq!(h.timeout_dropped, 480);
            assert!((60_000..=61_000).contains(&h.max_space_wait_us));
        }
    }
}
