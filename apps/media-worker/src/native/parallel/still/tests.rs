use super::*;
use orange_program::video::Rate;

#[derive(Default)]
struct Probe {
    calls: Vec<(u64, bool)>,
    bad_key: bool,
    extra_key: bool,
    oversized: bool,
}

impl Codec for Probe {
    fn header(&self) -> Result<Message> {
        Ok(Message::Video(0, Bytes::new()))
    }
    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        self.calls.push((at, key));
        let idr = (key || at.is_multiple_of(SECOND) || std::mem::take(&mut self.extra_key))
            && !self.bad_key;
        let mut data = vec![
            if idr { 0x17 } else { 0x27 },
            1,
            0,
            0,
            0,
            pixels[0],
            self.calls.len() as u8,
        ];
        if self.oversized {
            data.resize(70_000, 0);
        }
        Ok(vec![Message::Video((at / 48) as u32, data.into())])
    }
}

fn packet(encoder: &mut Encoder<Probe>, pixels: &[u8], i: u64, key: bool) -> Bytes {
    let at = i * encoder.step;
    let frames = encoder.compress(pixels, at, key).unwrap();
    let [Message::Video(t, bytes)] = &frames[..] else {
        panic!("missing frame")
    };
    assert_eq!(*t, (at / 48) as u32);
    bytes.clone()
}

#[test]
fn static_work_uses_a_complete_group_and_returns_to_live_on_any_pixel_change() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let n = u64::from(rate.fps());
        let mut codec = Encoder::new(
            Probe::default(),
            &Profile {
                rate,
                ..Default::default()
            },
        );
        let mut pixels = [0; 256];
        for i in 0..3 * n + 4 {
            let data = packet(&mut codec, &pixels, i, false);
            assert_eq!(data[6], (i % n + 1) as u8);
            assert_eq!(data[0] == 0x17, i % n == 0);
            assert_eq!(codec.reused(), i >= n);
        }
        assert_eq!(codec.codec.calls.len(), n as usize);
        // A one-byte overlay change must break prediction at this exact tick.
        pixels[255] = 1;
        assert_eq!(packet(&mut codec, &pixels, 3 * n + 4, false)[0], 0x17);
        assert_eq!(
            codec.codec.calls.last().unwrap(),
            &((3 * n + 4) * codec.step, true)
        );
        assert!(!codec.reused() && codec.cycle.group.is_empty());
        assert_eq!(packet(&mut codec, &pixels, 3 * n + 5, false)[0], 0x27);
    }
}

#[test]
fn static_work_invalidates_refresh_gap_partial_and_oversized_groups() {
    let profile = Profile {
        rate: Rate::Fps25,
        bitrate_kbps: 500,
        ..Default::default()
    };
    for (next, refresh) in [(34, true), (37, false)] {
        let mut codec = Encoder::new(Probe::default(), &profile);
        for i in 0..34 {
            packet(&mut codec, &[0; 4], i, false);
        }
        assert!(codec.reused());
        let idr = packet(&mut codec, &[0; 4], next, refresh);
        assert_eq!(idr[0], 0x17);
        assert!(codec.codec.calls.last().unwrap().1 && !codec.reused());
        assert!(codec.compress(&[0; 4], 0, false).is_err());
    }
    let mut codec = Encoder::new(Probe::default(), &profile);
    for i in 0..75 {
        codec.codec.oversized = i == 31;
        let pixel = if i == 16 { 1 } else { 0 };
        packet(&mut codec, &[pixel; 4], i, false);
        assert!(!codec.reused());
    }
    packet(&mut codec, &[0; 4], 75, false);
    assert!(codec.reused());
    codec.codec.bad_key = true;
    assert!(codec.compress(&[255; 4], 76 * codec.step, false).is_err());
}

#[test]
fn static_work_verified_midpoint_preserves_every_phase_across_joins() {
    use super::super::Lane;
    use std::time::{Duration, Instant};
    for rate in [Rate::Fps25, Rate::Fps30] {
        let n = u64::from(rate.fps());
        let step = rate.samples() as u64;
        let mut lane = Lane::start(step, move || {
            Ok(Encoder::new(
                Probe::default(),
                &Profile {
                    rate,
                    ..Default::default()
                },
            ))
        })
        .unwrap();
        let mut pixels = vec![0; 128 * 100];
        for i in 0..n {
            pixels[0] = i as u8;
            lane.submit(i * step, &mut pixels, i == n / 2).unwrap();
            lane.finish(
                i * step,
                &mut pixels,
                Instant::now() + Duration::from_secs(2),
            )
            .unwrap();
        }
        assert_eq!(lane.cache.join_frame(), Some((n / 2) as usize));
        // Every possible join must leave the existing prediction chain
        // intact. No native work can complete inside this zero wait.
        let mut keys = Vec::new();
        for i in n..3 * n {
            pixels[0] = (i % n) as u8;
            lane.request_join();
            lane.begin(i * step, &mut pixels).unwrap();
            assert!(lane.local.is_some());
            let packets = lane.finish(i * step, &mut pixels, Instant::now()).unwrap();
            let [Message::Video(t, p)] = &packets[..] else {
                panic!("missing picture")
            };
            assert_eq!(*t, (i * step / 48) as u32);
            assert_eq!(p[5], (i % n) as u8);
            if p[0] == 0x17 {
                keys.push(i);
            }
        }
        assert_eq!(keys, [n, n + n / 2, 2 * n, 2 * n + n / 2]);
        for join in n..2 * n {
            let first = *keys.iter().find(|&&i| i >= join).unwrap();
            assert!((first - join) * step < SECOND / 2);
        }
        assert_eq!(lane.timing.deferred_joins, 2 * n - 4);
        assert_eq!(lane.timing.reused, 2 * n);
        assert_eq!(lane.timing.late, 0);
        // Even on a pending join a one-byte change has to leave the cycle.
        pixels[0] = 0;
        lane.begin(3 * n * step, &mut pixels).unwrap();
        lane.finish(3 * n * step, &mut pixels, Instant::now())
            .unwrap();
        pixels[0] = 1;
        *pixels.last_mut().unwrap() = 1;
        lane.request_join();
        let at = (3 * n + 1) * step;
        lane.begin(at, &mut pixels).unwrap();
        assert!(lane.local.is_none());
        let fresh = lane
            .finish(at, &mut pixels, Instant::now() + Duration::from_secs(2))
            .unwrap();
        assert!(matches!(&fresh[0],Message::Video(_,p) if p[0]==0x17 && p[6]==n as u8+1));
    }
}

#[test]
fn static_work_midpoint_needs_motion_a_real_idr_and_the_same_byte_budget() {
    let profile = Profile {
        rate: Rate::Fps25,
        bitrate_kbps: 500,
        ..Default::default()
    };
    for (motion, missing, oversized) in [
        (false, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let mut encoder = Encoder::new(Probe::default(), &profile);
        let mut pixels = [0; 128 * 100];
        for i in 0..25 {
            if motion {
                pixels[0] = i as u8;
            }
            if i == 12 {
                encoder.prepare_midpoint();
            }
            encoder.codec.bad_key = missing && i == 12;
            encoder.codec.oversized = oversized && i == 12;
            packet(&mut encoder, &pixels, i, false);
        }
        assert_eq!(encoder.codec.calls[12].1, motion);
        let saved = encoder.take_cycle();
        if missing || oversized {
            assert!(saved.is_none());
        } else {
            assert!(!saved.unwrap().midpoint);
        }
    }
}

#[test]
fn static_work_stays_per_lane_and_counts_only_timely_replies() {
    use super::super::{Cost, Lane, Timing};
    use std::time::{Duration, Instant};
    let start = || {
        Lane::start(1920, || {
            let profile = Profile {
                rate: Rate::Fps25,
                ..Default::default()
            };
            Ok(Encoder::new(Probe::default(), &profile))
        })
        .unwrap()
    };
    let mut shared = start();
    let mut clean = start();
    let mut left = vec![221; 64];
    let mut right = vec![29; 64];
    for i in 0..50 {
        let t = i * 1920;
        if i == 33 {
            left[0] = 0;
        }
        shared.begin(t, &mut left).unwrap();
        clean.begin(t, &mut right).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        let a = shared.finish(t, &mut left, until).unwrap();
        let b = clean.finish(t, &mut right, until).unwrap();
        assert!(matches!(&a[0],Message::Video(_,v) if v[5]==left[0]));
        assert!(matches!(&b[0],Message::Video(_,v) if v[5]==right[0]));
    }
    assert_eq!(shared.timing.reused, 8);
    assert_eq!(clean.timing.reused, 25);
    let mut timing = Timing::default();
    timing.observe(
        Cost {
            sample_48k: 1920,
            dispatch_us: 500,
            encode_us: 100,
            hardware: Some(true),
            phases_us: None,
            reused: true,
        },
        true,
    );
    assert_eq!(
        (timing.replies, timing.late, timing.reused, timing.hardware),
        (1, 1, 0, Some(true))
    );
}

#[test]
fn static_work_local_cycle_obeys_order_refresh_and_discontinuities() {
    use super::super::{Lane, Miss};
    use std::time::{Duration, Instant};
    let step = 1920;
    for (next, force) in [(31, true), (34, false), (31, false)] {
        let mut lane = Lane::start(step, || {
            Ok(Encoder::new(
                Probe::default(),
                &Profile {
                    rate: Rate::Fps25,
                    ..Default::default()
                },
            ))
        })
        .unwrap();
        let mut pixels = vec![0; 4096];
        for i in 0..31 {
            let at = step * i;
            pixels[0] = (i % 25) as u8;
            lane.begin(at, &mut pixels).unwrap();
            if i >= 25 {
                assert_eq!(pixels.len(), 4096);
                assert!(lane.local.is_some());
                assert_eq!(lane.begin(at, &mut pixels), Err(Miss::Order));
                assert!(matches!(
                    lane.finish(at + step, &mut pixels, Instant::now()),
                    Err(Miss::Order)
                ));
            }
            let packets = lane
                .finish(at, &mut pixels, Instant::now() + Duration::from_secs(2))
                .unwrap();
            assert!(matches!(&packets[0],Message::Video(_,b) if b[5]==pixels[0]));
        }
        pixels[0] = (next % 25) as u8;
        if force {
            lane.request_keyframe();
        } else if next == 31 {
            pixels[4095] = 1;
        }
        let at = step * next;
        lane.begin(at, &mut pixels).unwrap();
        assert!(lane.local.is_none() && pixels.is_empty());
        let packets = lane
            .finish(at, &mut pixels, Instant::now() + Duration::from_secs(2))
            .unwrap();
        assert!(matches!(&packets[0],Message::Video(_,b) if b[0]==0x17 && b[6]==26));
        assert_eq!(lane.timing.reused, 6);
    }
}

#[test]
fn static_work_split_requires_two_real_idrs_and_one_whole_identical_second() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let n = u64::from(rate.fps());
        for fault in [
            "none", "extra", "motion", "budget", "join", "gap", "first", "last",
        ] {
            let mut encoder = Encoder::new(
                Probe::default(),
                &Profile {
                    rate,
                    bitrate_kbps: 500,
                    ..Default::default()
                },
            );
            let pixels = [42; 128];
            for i in 0..n {
                packet(&mut encoder, &pixels, i, false);
            }
            assert!(encoder.take_cycle().is_some());
            let cut = n + match fault {
                "first" => 1,
                "last" => n - 1,
                _ => 5,
            };
            for i in cut..cut + n {
                let mut frame = pixels;
                if fault == "motion" && i == cut + 2 {
                    frame[127] ^= 1;
                }
                encoder.codec.oversized = fault == "budget" && i == cut + 3;
                if fault == "gap" && i == cut + 2 {
                    continue;
                }
                if fault == "extra" && i == cut + 2 {
                    encoder.codec.extra_key = true;
                }
                packet(&mut encoder, &frame, i, fault == "join" && i == cut + 1);
                if i + 1 < cut + n {
                    assert!(encoder.take_cycle().is_none());
                }
            }
            let cycle = encoder.take_cycle();
            assert_eq!(cycle.is_some(), fault == "none", "{rate:?} {fault}");
            if let Some(c) = cycle {
                assert_eq!(c.split, 5);
                assert!(c.history.still());
                for (i, p) in c.group.iter().enumerate() {
                    assert_eq!(p[0] == 0x17, i == 0 || i == 5);
                    // The codec clock and order are unchanged within each chain.
                    assert_eq!(
                        p[6] as usize,
                        n as usize + 1 + (i + n as usize - 5) % n as usize
                    );
                }
            }
        }
    }
}

#[test]
fn static_work_accepts_only_single_immediate_avc_pictures() {
    let data = Bytes::from_static(&[0x17, 1, 0, 0, 0, 7]);
    let good = Message::Video(40, data);
    for invalid in [
        vec![],
        vec![good.clone(), good.clone()],
        vec![Message::Audio(40, Bytes::new())],
        vec![Message::Video(
            40,
            Bytes::from_static(&[0x17, 0, 0, 0, 0, 7]),
        )],
        vec![Message::Video(
            40,
            Bytes::from_static(&[0x17, 1, 0, 0, 1, 7]),
        )],
    ] {
        assert!(Encoder::<Probe>::picture(&invalid, 40, true).is_none());
    }
    assert!(Encoder::<Probe>::picture(std::slice::from_ref(&good), 0, true).is_none());
    assert!(Encoder::<Probe>::picture(&[good], 40, false).is_none());
}

#[test]
fn static_work_one_stalled_lane_forgets_history_while_its_peer_keeps_replaying() {
    use super::super::{Lane, Miss, State};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    struct Gated {
        probe: Probe,
        release: mpsc::Receiver<()>,
    }
    impl Codec for Gated {
        fn header(&self) -> Result<Message> {
            self.probe.header()
        }
        fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
            if pixels[0] == 77 {
                self.release.recv_timeout(Duration::from_secs(5))?;
            }
            self.probe.compress(pixels, at, key)
        }
    }

    let (release, resume) = mpsc::sync_channel(1);
    let mut resume = Some(resume);
    let step = 1920;
    let profile = Profile {
        rate: Rate::Fps25,
        ..Default::default()
    };
    let mut left = Lane::start(step, move || {
        let release = resume.take().ok_or("unexpected restart")?;
        Ok(Encoder::new(
            Gated {
                probe: Probe::default(),
                release,
            },
            &profile,
        ))
    })
    .unwrap();
    let mut right = Lane::start(step, || {
        Ok(Encoder::new(
            Probe::default(),
            &Profile {
                rate: Rate::Fps25,
                ..Default::default()
            },
        ))
    })
    .unwrap();
    let (mut a, mut b) = (vec![31; 128], vec![93; 128]);
    let until = || Instant::now() + Duration::from_secs(3);
    for t in 0..29 {
        left.begin(t * step, &mut a).unwrap();
        right.begin(t * step, &mut b).unwrap();
        left.finish(t * step, &mut a, until()).unwrap();
        right.finish(t * step, &mut b, until()).unwrap();
    }
    a[0] = 77;
    left.begin(29 * step, &mut a).unwrap();
    assert!(matches!(
        left.finish(29 * step, &mut a, Instant::now()),
        Err(Miss::Late)
    ));
    a.fill(31);
    for t in 29..36 {
        if t > 29 {
            assert_eq!(left.begin(t * step, &mut a), Err(Miss::Late));
        }
        if t == 31 {
            right.request_join();
        }
        right.begin(t * step, &mut b).unwrap();
        assert!(right.local.is_some());
        let frames = right.finish(t * step, &mut b, Instant::now()).unwrap();
        assert!(matches!(&frames[0],Message::Video(_,v) if v[5]==93 && (v[0]==0x17)==(t==31)));
    }
    release.send(()).unwrap();
    let limit = until();
    while left.state == State::Late {
        assert!(Instant::now() < limit);
        left.reclaim();
        std::thread::yield_now();
    }
    assert_eq!(left.timing.late, 1);
    // Even at the next IDR boundary the old group cannot be revived.
    left.begin(50 * step, &mut a).unwrap();
    assert!(left.local.is_none());
    let fresh = left.finish(50 * step, &mut a, until()).unwrap();
    assert!(matches!(&fresh[0],Message::Video(_,p) if p[0]==0x17 && p[5]==31 && p[6]==27));
    assert_eq!(right.timing.reentries, 1);
    assert_eq!(right.timing.late, 0);
}
