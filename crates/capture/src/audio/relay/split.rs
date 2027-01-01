//! Regression for a coalesced capture packet crossing both the mixer
//! start threshold and the ring limit on the same delivery.
use super::*;

fn packet(first: usize, count: usize) -> Packet {
    Packet {
        status: PCM,
        skipped: 0,
        pcm: (first..first + count).map(|s| s as i16).collect(),
    }
}

fn primed(before: usize, rearm: bool) -> Track {
    let track = Track(Arc::default());
    let now = Instant::now();
    if rearm {
        let mut b = track.0.lock().unwrap();
        assert!(apply(
            &mut b,
            Packet {
                status: PCM,
                skipped: 0,
                pcm: vec![-1; 6720]
            },
            71,
            now
        ));
        assert_eq!(b.read_block::<1600>(now).consumed, 1600);
        drop(b);
        track.clear();
    }
    assert!(apply(
        &mut track.0.lock().unwrap(),
        packet(1, before),
        71,
        now
    ));
    track
}

async fn crossing<const N: usize>(mac: bool, before: usize, rearm: bool) {
    let reserve = super::super::shared_reserve(N, mac);
    assert!(before < N + reserve);
    let track = primed(before, rearm);
    let owner = Arc::downgrade(&track.0);
    let epoch = revision(&owner).unwrap();
    let mut expected = Some(epoch);
    let total = MAX_FRAMES + 480;
    let wait = deliver(
        &owner,
        epoch,
        71,
        Instant::now(),
        packet(before + 1, total - before),
        &mut expected,
    );
    tokio::pin!(wait);
    tokio::select! {
        biased;
        _=&mut wait=>panic!("lost {} leading samples with {before} queued",track.health().dropped),
        _=tokio::task::yield_now()=>{}
    }
    tokio::time::advance(Duration::from_millis(25)).await;
    let first = track
        .0
        .lock()
        .unwrap()
        .read_with_reserve::<N>(Instant::now(), reserve);
    assert!(first.reset);
    assert_eq!(first.consumed, N);
    assert!(wait.await);
    let b = track.0.lock().unwrap();
    assert_eq!(
        (
            b.dropped,
            b.gaps,
            b.signal_breaks,
            b.space_waits,
            b.space_timeouts
        ),
        (0, 0, 0, 1, 0)
    );
    assert_eq!(b.data.len() + N, total);
    assert!(
        first
            .pcm
            .iter()
            .chain(&b.data)
            .enumerate()
            .all(|(k, v)| *v == k as i16 + 1)
    );
}

#[tokio::test(start_paused = true)]
async fn coalesced_burst_before_the_first_read_preserves_the_leading_samples() {
    for rearm in [false, true] {
        crossing::<1600>(true, 5280, rearm).await;
        crossing::<1920>(true, 4320, rearm).await;
        crossing::<1600>(false, 3360, rearm).await;
        crossing::<1920>(false, 3360, rearm).await;
    }
}

#[tokio::test(start_paused = true)]
async fn an_active_reader_can_use_the_part_of_a_large_packet_that_already_fits() {
    let track = primed(5760, false);
    for _ in 0..3 {
        assert_eq!(track.read_block::<1600>().consumed, 1600);
    }
    let owner = Arc::downgrade(&track.0);
    let mut expected = None;
    let waiting = deliver(
        &owner,
        revision(&owner).unwrap(),
        71,
        Instant::now(),
        packet(5761, 7200),
        &mut expected,
    );
    tokio::pin!(waiting);
    tokio::select! {
        biased;
        _=&mut waiting=>panic!("missing wait"),
        _=tokio::task::yield_now()=>{}
    }
    let first = track.read_block::<1600>();
    assert_eq!(
        first.consumed, 1600,
        "samples needed by the mixer are held outside the ring"
    );
    assert!(waiting.await);
    let b = track.0.lock().unwrap();
    assert_eq!((b.dropped, b.gaps, b.signal_breaks), (0, 0, 0));
    assert_eq!(first.pcm.len() + b.data.len(), 8160);
    assert!(
        first
            .pcm
            .iter()
            .chain(&b.data)
            .enumerate()
            .all(|(i, v)| *v == i as i16 + 4801)
    );
}

// Exercise both sides of the whole-packet threshold, one and two reads,
// both rate-specific reserves and an explicit flush of an active track.
async fn matrix<const N: usize>(mac: bool) -> usize {
    let reserve = super::super::shared_reserve(N, mac);
    let mut cases = 0;
    for before in [
        1, 480, 960, 1600, 1920, 2880, 3360, 4320, 4800, 5280, 5440, 5759, 5760, 6240, 7200, 7680,
    ] {
        for extra in [1, 160, 320, 480, 960, 1440, 1599, 1600, 1601, 1919, 1920] {
            if extra > before {
                continue;
            }
            for rearm in [false, true] {
                let track = primed(before, rearm);
                let owner = Arc::downgrade(&track.0);
                let mut expected = None;
                let total = MAX_FRAMES + extra;
                let pull = deliver(
                    &owner,
                    revision(&owner).unwrap(),
                    71,
                    Instant::now(),
                    packet(before + 1, total - before),
                    &mut expected,
                );
                tokio::pin!(pull);
                tokio::select! {biased;
                    _=&mut pull=>panic!("lost packet with {before} queued, excess {extra}"),
                    _=tokio::task::yield_now()=>{}
                }
                let split = before < 5760;
                {
                    let b = track.0.lock().unwrap();
                    assert_eq!(b.data.len(), if split { MAX_FRAMES } else { before });
                    assert_eq!(b.split_packets, u64::from(split));
                    assert_eq!(
                        b.prefix_samples,
                        if split {
                            (MAX_FRAMES - before) as u64
                        } else {
                            0
                        }
                    );
                }
                let read = || {
                    track
                        .0
                        .lock()
                        .unwrap()
                        .read_with_reserve::<N>(Instant::now(), reserve)
                };
                tokio::time::advance(Duration::from_millis(12)).await;
                let first = read();
                assert!(first.reset);
                assert_eq!(first.consumed, N);
                let mut pcm = first.pcm.to_vec();
                if extra > N {
                    tokio::select! {biased;
                        _=&mut pull=>panic!("insufficient first read"),
                        _=tokio::task::yield_now()=>{}
                    }
                    tokio::time::advance(Duration::from_millis(34)).await;
                    let second = read();
                    assert!(!second.reset);
                    pcm.extend(second.pcm);
                }
                assert!(pull.await);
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
                assert!(b.data.len() <= MAX_FRAMES);
                pcm.extend(b.data.iter().copied());
                assert_eq!(pcm.len(), total);
                assert!(pcm.iter().enumerate().all(|(i, n)| *n == i as i16 + 1));
                cases += 1;
            }
        }
    }
    cases
}

#[tokio::test(start_paused = true)]
async fn exact_samples_across_reserves_and_pressure_boundaries() {
    let mut counts = Vec::new();
    for mac in [false, true] {
        counts.push(matrix::<1600>(mac).await);
        counts.push(matrix::<1920>(mac).await);
    }
    assert!(counts.iter().all(|n| *n == counts[0] && *n > 250));
    println!("Audio boundary cases {counts:?}");
}

#[tokio::test(start_paused = true)]
async fn a_late_second_read_charges_only_the_uncovered_suffix() {
    let track = primed(5280, true);
    let owner = Arc::downgrade(&track.0);
    let mut expected = None;
    let pending = deliver(
        &owner,
        revision(&owner).unwrap(),
        71,
        Instant::now(),
        packet(5281, 4320),
        &mut expected,
    );
    tokio::pin!(pending);
    tokio::select! {biased;
        _=&mut pending=>panic!("no wait"),
        _=tokio::task::yield_now()=>{}
    }
    tokio::time::advance(Duration::from_millis(35)).await;
    let first = track.read_block::<1600>();
    assert_eq!(first.pcm[0], 1);
    tokio::select! {biased;
        _=&mut pending=>panic!("320 samples still need space"),
        _=tokio::task::yield_now()=>{}
    }
    tokio::time::advance(Duration::from_millis(26)).await;
    tokio::select! {biased;
        ok=&mut pending=>assert!(ok),
        _=tokio::task::yield_now()=>panic!("second read renewed deadline")
    }
    let h = track.health();
    assert_eq!(
        (
            h.split_packets,
            h.prefix_samples,
            h.space_waits,
            h.space_timeouts
        ),
        (1, 2400, 1, 1)
    );
    assert_eq!(
        (h.timeout_dropped, h.dropped, h.signal_breaks),
        (320, 320, 1)
    );
    assert_eq!(h.max_space_wait_us, 61000);
    assert!(!h.signal_live);
}

#[tokio::test(start_paused = true)]
async fn clear_invalidates_both_halves_even_after_one_read() {
    for read in [false, true] {
        let track = primed(5280, true);
        let owner = Arc::downgrade(&track.0);
        let epoch = revision(&owner).unwrap();
        let mut expected = Some(epoch);
        {
            let pending = deliver(
                &owner,
                epoch,
                71,
                Instant::now(),
                packet(5281, 4320),
                &mut expected,
            );
            tokio::pin!(pending);
            tokio::select! {biased;
                _=&mut pending=>panic!("no wait"),
                _=tokio::task::yield_now()=>{}
            }
            assert_eq!(track.health().prefix_samples, 2400);
            if read {
                assert_eq!(track.read_block::<1600>().consumed, 1600);
            }
            track.clear();
            assert!(pending.await);
        }
        assert!(expected.is_none());
        assert!(track.0.lock().unwrap().data.is_empty());
        assert!(track.health().signal_live);
        assert_eq!(track.health().signal_breaks, 0);
        let fresh = Packet {
            status: PCM,
            skipped: 0,
            pcm: vec![42; 5760],
        };
        assert!(
            deliver(
                &owner,
                revision(&owner).unwrap(),
                71,
                Instant::now(),
                fresh,
                &mut expected
            )
            .await
        );
        assert_eq!(track.read_block::<1600>().pcm, [42; 1600]);
        assert_eq!(track.health().dropped, 0);
    }
}

#[tokio::test]
async fn stale_pull_cannot_restore_an_expired_prefix_or_count_played_audio() {
    let track = primed(5760, false);
    for _ in 0..3 {
        assert_eq!(track.read_block::<1600>().consumed, 1600);
    }
    let owner = Arc::downgrade(&track.0);
    let epoch = revision(&owner).unwrap();
    let mut expected = Some(epoch);
    {
        let pending = deliver(
            &owner,
            epoch,
            71,
            Instant::now(),
            packet(5761, 7200),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {biased;
            _=&mut pending=>panic!("no wait"),
            _=tokio::task::yield_now()=>{}
        }
        assert_eq!(track.read_block::<1600>().consumed, 1600);
        // Do not poll the pending future until the original pull has aged out.
        tokio::time::sleep(MAX_AGE + Duration::from_millis(8)).await;
        assert!(pending.await);
    }
    assert!(expected.is_none());
    let h = track.health();
    assert_eq!((h.signal_breaks, h.dropped, h.buffered_ms), (1, 6560, 0));
    assert!(!h.active && !h.signal_live);
}

#[tokio::test(start_paused = true)]
async fn packet_faults_do_not_qualify_for_partial_delivery() {
    for (status, skipped, len) in [(RESET, 0, 2880), (PCM, 1, 2880), (PCM, 0, 4321)] {
        let track = primed(5280, true);
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let mut next = packet(5281, len);
        next.status = status;
        next.skipped = skipped;
        assert!(
            deliver(
                &owner,
                revision(&owner).unwrap(),
                71,
                Instant::now(),
                next,
                &mut expected
            )
            .await
        );
        let h = track.health();
        assert_eq!(
            (
                h.space_waits,
                h.split_packets,
                h.prefix_samples,
                h.signal_breaks
            ),
            (0, 0, 0, 1)
        );
        assert!(!h.signal_live);
    }
}

// Two independent request/response streams share one producer. Use the
// actual length-prefixed PCM protocol, including a rolling source window.
#[tokio::test]
async fn a_split_programme_packet_does_not_stall_a_preview_pull() {
    for mac_preview in [false, true] {
        two_subscribers(mac_preview).await;
    }
}

async fn two_subscribers(mac_preview: bool) {
    use tokio::io::duplex;
    let source = Arc::new(Mutex::new(Buffer::default()));
    source.lock().unwrap().opened();
    let publish = |start, count| {
        source
            .lock()
            .unwrap()
            .submit(&packet(start, count).pcm, Instant::now(), false)
    };
    publish(0, 1);
    let connect = || {
        let (mut server, peer) = duplex(4096);
        let input = Ok(Track(Arc::clone(&source)));
        let task = tokio::spawn(async move { serve(&mut server, &input).await });
        (task, peer)
    };
    let (prog_task, mut prog_wire) = connect();
    let (prev_task, mut prev_wire) = connect();
    let programme = Track(Arc::default());
    let preview = Track(Arc::default());
    for (wire, track) in [(&mut prog_wire, &programme), (&mut prev_wire, &preview)] {
        let initial = pull(wire, true).await.unwrap();
        assert_eq!(initial.status, RESET);
        assert!(apply(
            &mut track.0.lock().unwrap(),
            initial,
            71,
            Instant::now()
        ));
    }
    publish(1, 5280);
    for (wire, track) in [(&mut prog_wire, &programme), (&mut prev_wire, &preview)] {
        let first = pull(wire, false).await.unwrap();
        assert_eq!(first.pcm.len(), 5280);
        assert!(apply(
            &mut track.0.lock().unwrap(),
            first,
            71,
            Instant::now()
        ));
    }
    // A 25 fps preview can start with 5,280 samples on Windows. With
    // the Mac reserve it needs 5,760. Count only actual audio, never
    // the silence returned while the reader is still priming.
    let preview_reserve = super::super::shared_reserve(1920, mac_preview);
    let read_preview = || {
        preview
            .0
            .lock()
            .unwrap()
            .read_with_reserve::<1920>(Instant::now(), preview_reserve)
    };
    let first = read_preview();
    assert_eq!(first.consumed, if mac_preview { 0 } else { 1920 });
    let mut prev = first.pcm[..first.consumed].to_vec();
    let prev_owner = Arc::downgrade(&preview.0);
    let prev_epoch = revision(&prev_owner).unwrap();
    let mut prev_expected = Some(prev_epoch);
    let mut prog = Vec::new();
    let reserve = super::super::shared_reserve(1600, true);
    let read = || {
        programme
            .0
            .lock()
            .unwrap()
            .read_with_reserve::<1600>(Instant::now(), reserve)
    };
    assert_eq!(read().consumed, 0);
    let owner = Arc::downgrade(&programme.0);
    let epoch = revision(&owner).unwrap();
    let mut expected = Some(epoch);
    publish(5281, 2880);
    {
        let at = Instant::now();
        let burst = pull(&mut prog_wire, false).await.unwrap();
        let waiting = deliver(&owner, epoch, 71, at, burst, &mut expected);
        tokio::pin!(waiting);
        tokio::select! {biased;
            _=&mut waiting=>panic!("expected the 480-sample suffix to wait"),
            _=tokio::task::yield_now()=>{}
        }
        // Both readers can be waiting for space at the same time.
        for i in 0..2 {
            if i == 1 {
                publish(8161, 1920);
            }
            let p = pull(&mut prev_wire, false).await.unwrap();
            assert_eq!((p.status, p.skipped), (PCM, 0));
            let preview_pull = deliver(
                &prev_owner,
                prev_epoch,
                71,
                Instant::now(),
                p,
                &mut prev_expected,
            );
            tokio::pin!(preview_pull);
            if mac_preview && i == 0 {
                tokio::select! {biased;
                    _=&mut preview_pull=>panic!("expected the preview to split the burst"),
                    _=tokio::task::yield_now()=>{}
                }
                let block = read_preview();
                assert_eq!(block.consumed, 1920);
                prev.extend(block.pcm);
            }
            assert!(preview_pull.await);
            let block = read_preview();
            assert_eq!(block.consumed, 1920);
            prev.extend(block.pcm);
        }
        prog.extend(read().pcm);
        assert!(waiting.await);
    }
    prog.extend(read().pcm);
    assert_eq!(expected, Some(epoch));
    let tail = pull(&mut prog_wire, false).await.unwrap();
    assert_eq!(tail.pcm, packet(8161, 1920).pcm);
    assert!(deliver(&owner, epoch, 71, Instant::now(), tail, &mut expected).await);
    for (track, output, splits) in [
        (&programme, &mut prog, 1),
        (&preview, &mut prev, u64::from(mac_preview)),
    ] {
        let b = track.0.lock().unwrap();
        output.extend(b.data.iter().copied());
        assert_eq!(output, &packet(1, 10080).pcm);
        assert_eq!(
            (b.gaps, b.dropped, b.split_packets, b.space_timeouts),
            (0, 0, splits, 0)
        );
    }
    assert_eq!(prev_expected, Some(prev_epoch));
    drop((prog_wire, prev_wire));
    for task in [prog_task, prev_task] {
        assert_eq!(
            task.await.unwrap().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}
