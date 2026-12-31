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
