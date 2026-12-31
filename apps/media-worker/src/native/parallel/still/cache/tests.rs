use super::*;
use bytes::Bytes;

const STEP: u64 = 1920;

fn cycle(value: u8, motion: bool) -> Box<Cycle> {
    let mut cycle = Cycle {
        limit: 500,
        ..Default::default()
    };
    for i in 0..25 {
        let mut pixels = [value; 128 * 100];
        if motion {
            pixels[1] = i;
        }
        assert!(cycle.history.record(&pixels));
        cycle.group.push(Bytes::from(vec![
            if i == 0 { 0x17 } else { 0x27 },
            1,
            0,
            0,
            0,
            value,
            i,
        ]));
    }
    Box::new(cycle)
}

fn read(cache: &mut Cache, i: u64, pixels: &[u8], join: bool) -> Option<(u8, u8, bool)> {
    let (Message::Video(at, data), restart) = cache.lookup(pixels, i * STEP, STEP, join)? else {
        panic!()
    };
    assert_eq!(u64::from(at), i * 40);
    assert_eq!(data[0] == 0x17, data[6] == 0);
    Some((data[5], data[6], restart))
}

#[test]
fn static_work_interrupted_motion_can_only_reenter_at_its_exact_idr() {
    let mut cache = Cache::default();
    cache.encoded(&[], Some(cycle(80, true)));
    let mut pixels = [80; 128 * 100];
    for i in 0..7 {
        pixels[1] = i;
        assert_eq!(
            read(&mut cache, u64::from(i), &pixels, false),
            Some((80, i, false))
        );
    }
    pixels[1] = 7;
    // A matching P frame cannot serve as a new subscriber's IDR.
    assert!(read(&mut cache, 7, &pixels, true).is_none());
    pixels[1] = 0;
    for i in 8..25 {
        assert!(read(&mut cache, i, &pixels, false).is_none());
    }
    assert_eq!(read(&mut cache, 25, &pixels, false), Some((80, 0, true)));
    pixels[1] = 1;
    assert_eq!(read(&mut cache, 26, &pixels, false), Some((80, 1, false)));
    pixels[1] = 2;
    *pixels.last_mut().unwrap() ^= 1;
    assert!(read(&mut cache, 27, &pixels, false).is_none());
    pixels[1] = 0;
    assert!(read(&mut cache, 50, &pixels, false).is_none());
}

#[test]
fn static_work_still_restarts_follow_the_original_prediction_chain_and_clock() {
    let mut cache = Cache::default();
    let first = [17; 128 * 100];
    let second = [81; 128 * 100];
    cache.encoded(&[], Some(cycle(17, false)));
    assert_eq!(read(&mut cache, 0, &first, false), Some((17, 0, false)));
    assert_eq!(read(&mut cache, 1, &first, false), Some((17, 1, false)));
    assert!(read(&mut cache, 2, &second, false).is_none());
    cache.encoded(&[], Some(cycle(81, false)));
    for i in 25..32 {
        assert_eq!(
            read(&mut cache, i, &second, false),
            Some((81, (i - 25) as u8, false))
        );
    }
    for i in 32..54 {
        let index = if i < 50 { i - 32 } else { i - 50 };
        assert_eq!(
            read(&mut cache, i, &first, false),
            Some((17, index as u8, i == 32))
        );
    }
    assert_eq!(read(&mut cache, 54, &second, false), Some((81, 0, true)));
    assert_eq!(read(&mut cache, 55, &second, false), Some((81, 1, false)));
    assert!(read(&mut cache, 56, &second, true).is_none());
    assert!(read(&mut cache, 57, &second, false).is_none());
    assert_eq!(read(&mut cache, 75, &second, false), Some((81, 0, true)));
}

#[test]
fn static_work_split_never_enters_a_prediction_chain_at_a_delta() {
    let pixels = [17; 128 * 100];
    for (frame, spent, expected) in [
        (3, 0, None),
        (7, 374, Some(7)),
        (7, 375, None),
        (10, 0, Some(7)),
        (24, 0, None),
    ] {
        let mut split = cycle(17, false);
        split.split = 7;
        split.group[7] = Bytes::from_static(&[0x17, 1, 0, 0, 0, 17, 7]);
        let mut cache = Cache::default();
        cache.encoded(&[], Some(split));
        assert!(cache.lookup(&[2; 128 * 100], 0, STEP, false).is_none());
        cache.used = spent;
        let reply = cache.lookup(&pixels, frame * STEP, STEP, false);
        assert_eq!(reply.is_some(), expected.is_some());
        if let Some(first) = expected {
            let (Message::Video(ms, b), true) = reply.unwrap() else {
                panic!("restart")
            };
            assert_eq!(ms, frame as u32 * 40);
            assert_eq!((b[0], b[6]), (0x17, first));
            for i in frame + 1..25 {
                let (Message::Video(_, b), false) =
                    cache.lookup(&pixels, i * STEP, STEP, false).unwrap()
                else {
                    panic!("continuation")
                };
                assert_eq!((b[0], b[6]), (0x27, first + (i - frame) as u8));
            }
            assert!(cache.used <= 500);
        }
    }
}

#[test]
fn static_work_split_prefix_can_cover_a_shorter_tail_but_never_two_restarts() {
    let pixels = [43; 128 * 100];
    let mut cache = Cache::default();
    let mut split = cycle(43, false);
    split.split = 19;
    split.group[19] = Bytes::from_static(&[0x17, 1, 0, 0, 0, 43, 19]);
    cache.encoded(&[], Some(split));
    assert!(cache.lookup(&[1; 128 * 100], 0, STEP, false).is_none());
    // Starting at 5 would need 20 frames. Frame 6 needs exactly 19.
    assert!(cache.lookup(&pixels, 5 * STEP, STEP, false).is_none());
    for i in 6..25 {
        assert_eq!(
            read(&mut cache, i, &pixels, false),
            Some((43, (i - 6) as u8, i == 6))
        );
    }
    for i in 25..=44 {
        let (Message::Video(_, bytes), _) = cache.lookup(&pixels, i * STEP, STEP, false).unwrap()
        else {
            panic!("expected AVC")
        };
        assert_eq!(bytes[0] == 0x17, i == 25 || i == 44);
    }
    let _ = cache.lookup(&pixels, 45 * STEP, STEP, false).unwrap();
    assert!(cache.lookup(&pixels, 46 * STEP, STEP, true).is_none());
    assert!(cache.lookup(&pixels, 47 * STEP, STEP, false).is_none());
    assert_eq!(read(&mut cache, 50, &pixels, false), Some((43, 0, true)));
}

#[test]
fn static_work_bounds_early_restarts_and_rejects_partial_matches() {
    let pixels = [17; 128 * 100];
    let mut changed = pixels;
    *changed.last_mut().unwrap() ^= 1;
    for (i, prior_bytes, idr, hit) in [
        (5, 360, false, true),
        (5, 361, false, false),
        (5, 100, true, false),
        (24, 0, false, false),
    ] {
        let mut cache = Cache::default();
        cache.encoded(&[], Some(cycle(17, false)));
        assert!(read(&mut cache, 0, &changed, false).is_none());
        if prior_bytes > 0 {
            let mut body = vec![0; prior_bytes];
            body[0] = if idr { 0x17 } else { 0x27 };
            cache.encoded(&[Message::Video(0, body.into())], None);
        }
        assert_eq!(read(&mut cache, i, &pixels, false).is_some(), hit);
        assert!(read(&mut cache, 25, &pixels[..pixels.len() - 1], false).is_none());
    }
}
