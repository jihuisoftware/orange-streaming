use super::*;
use bytes::Bytes;
use std::rc::Rc;

// Hold a synthetic packet until the test explicitly releases it. This
// exercises the same channels and timeout path without depending on load.
impl Lane {
    pub(in crate::native) fn file_test_codec() -> (Self, Receiver<bool>, SyncSender<()>) {
        let (entered, started) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(1);
        let mut gates = Some((entered, resume));
        let lane = Lane::start(1920, move || {
            let (entered, resume) = gates.take().ok_or("one codec")?;
            Ok(Local {
                entered,
                resume,
                calls: Rc::new(std::cell::Cell::new(40)),
            })
        })
        .unwrap();
        (lane, started, release)
    }
}

// A non-Send codec verifies that only owned pixels and packets cross threads.
struct Local {
    calls: Rc<std::cell::Cell<u32>>,
    entered: SyncSender<bool>,
    resume: Receiver<()>,
}
impl Codec for Local {
    fn header(&self) -> Result<Message> {
        Ok(Message::Video(0, Bytes::from_static(b"header")))
    }
    fn compress(&mut self, pixels: &[u8], _at: u64, key: bool) -> Result<Vec<Message>> {
        self.entered.send(key)?;
        self.resume.recv_timeout(Duration::from_secs(3))?;
        let n = self.calls.get();
        self.calls.set(n + 1);
        if pixels[0] == 255 {
            return Err("encoder failed".into());
        }
        Ok(vec![Message::Video(n, Bytes::copy_from_slice(pixels))])
    }
}

#[test]
fn peak_dispatch_and_encode_times_never_mix_different_frames() {
    let mut timing = Timing::default();
    for (sample, dispatch, encode, late) in [
        (0, 10000, 40000, false),
        (1600, 53000, 3000, true),
        (3200, 200, 54000, false),
    ] {
        timing.observe(
            Cost {
                sample_48k: sample,
                dispatch_us: dispatch,
                encode_us: encode,
                reused: false,
                hardware: None,
                phases_us: Some([10, 20, encode as u32 - 30]),
            },
            late,
        );
    }
    let peak = timing.peak.unwrap();
    assert_eq!(peak.phases_us, Some([10, 20, 2970]));
    assert_eq!(timing.last_late.unwrap().phases_us, peak.phases_us);
    assert_eq!(
        (peak.sample_48k, peak.dispatch_us, peak.encode_us),
        (1600, 53000, 3000)
    );
    assert_eq!((timing.replies, timing.late), (3, 1));
}

#[test]
fn two_in_flight_encoders_keep_their_own_pixels_keys_and_times() {
    let start = || {
        let (entered, started) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(1);
        let mut input = Some((entered, resume));
        let lane = Lane::start(1600, move || {
            let (entered, resume) = input.take().ok_or("only one mock encoder")?;
            Ok(Local {
                calls: Rc::default(),
                entered,
                resume,
            })
        })
        .unwrap();
        (lane, started, release)
    };
    let (mut a, first, go) = start();
    let (mut b, second, next) = start();
    let mut left = vec![10, 11];
    let mut right = vec![21, 22];
    let original = [left.as_ptr(), right.as_ptr()];
    a.request_keyframe();
    a.begin(0, &mut left).unwrap();
    b.begin(0, &mut right).unwrap();
    assert!(left.is_empty() && right.is_empty());
    assert!(a.begin(0, &mut right).is_err());
    assert!(
        a.finish(1600, &mut left, Instant::now() + Duration::from_secs(1))
            .is_err()
    );
    // Both encoders must enter before either is allowed to finish.
    assert!(first.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(!second.recv_timeout(Duration::from_secs(1)).unwrap());
    next.send(()).unwrap();
    let packets = b
        .finish(0, &mut right, Instant::now() + Duration::from_secs(1))
        .unwrap();
    assert!(matches!(&packets[0],Message::Video(0,p) if p.as_ref()==[21,22]));
    assert!(b.begin(0, &mut right).is_err());
    go.send(()).unwrap();
    let packets = a
        .finish(0, &mut left, Instant::now() + Duration::from_secs(1))
        .unwrap();
    assert!(matches!(&packets[0],Message::Video(0,p) if p.as_ref()==[10,11]));
    assert_eq!(original, [left.as_ptr(), right.as_ptr()]);
    left[0] = 255;
    a.begin(1600, &mut left).unwrap();
    assert!(!first.recv_timeout(Duration::from_secs(1)).unwrap());
    go.send(()).unwrap();
    assert!(
        a.finish(1600, &mut left, Instant::now() + Duration::from_secs(1))
            .is_err()
    );
    assert_eq!(left, [255, 11]);
    b.begin(1600, &mut right).unwrap();
    next.send(()).unwrap();
    assert!(matches!(
        b.finish(1600, &mut right, Instant::now() + Duration::from_secs(1))
            .unwrap()[0],
        Message::Video(1, _)
    ));
}

#[test]
fn codec_startup_error_is_returned_to_the_programme() {
    assert!(
        matches!(Lane::start::<Local>(1920,||Err("device unavailable".into())),Err(e) if e.to_string()=="device unavailable")
    );
}

#[test]
fn file_completion_is_for_the_original_request_only_and_preserves_the_next_pixels() {
    for step in [1600, 1920] {
        let (entered, started) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(1);
        let mut input = Some((entered, resume));
        let mut lane = Lane::start(step, move || {
            let (entered, resume) = input.take().ok_or("one codec")?;
            Ok(Local {
                entered,
                resume,
                calls: Rc::default(),
            })
        })
        .unwrap();
        let mut pixels = vec![22, 0, 0, 255];
        lane.begin(0, &mut pixels).unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(
            lane.finish(0, &mut pixels, Instant::now()),
            Err(Miss::Late)
        ));
        pixels.copy_from_slice(&[42, 0, 0, 255]);
        assert!(matches!(
            lane.finish_previous(step, Instant::now()),
            Err(Miss::Order)
        ));
        release.send(()).unwrap();
        let packets = lane
            .finish_previous(0, Instant::now() + Duration::from_secs(1))
            .unwrap();
        assert!(matches!(&packets[0],Message::Video(0,data) if data[0]==22));
        assert!(matches!(
            lane.finish_previous(0, Instant::now()),
            Err(Miss::Order)
        ));
        lane.begin(step, &mut pixels).unwrap();
        assert!(!started.recv_timeout(Duration::from_secs(1)).unwrap());
        release.send(()).unwrap();
        let packets = lane
            .finish(step, &mut pixels, Instant::now() + Duration::from_secs(1))
            .unwrap();
        assert!(matches!(&packets[0],Message::Video(1,data) if data[0]==42));
        assert_eq!(lane.timing.replies, 2);
    }
}

#[test]
fn late_codec_is_not_queued_and_never_returns_the_previous_pixels() {
    let (entered, started) = mpsc::sync_channel(1);
    let (release, resume) = mpsc::sync_channel(1);
    let mut input = Some((entered, resume));
    let mut lane = Lane::start(1920, move || {
        let (entered, resume) = input.take().ok_or("one codec")?;
        Ok(Local {
            entered,
            resume,
            calls: Rc::default(),
        })
    })
    .unwrap();
    let mut pixels = vec![222, 0, 0, 255];
    lane.begin(0, &mut pixels).unwrap();
    assert!(!started.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(matches!(
        lane.finish(0, &mut pixels, Instant::now()),
        Err(Miss::Late)
    ));
    assert_eq!(pixels, [0; 4]);
    pixels.copy_from_slice(&[25, 44, 63, 255]);
    let address = pixels.as_ptr();
    for i in 1..=150 {
        assert_eq!(lane.begin(1920 * i, &mut pixels), Err(Miss::Late));
        assert_eq!(pixels.as_ptr(), address);
        assert_eq!(lane.timing.replies, 0);
    }
    release.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(1);
    while lane.begin(1920 * 151, &mut pixels) == Err(Miss::Late) {
        assert!(Instant::now() < end);
        thread::yield_now();
    }
    assert!(started.recv_timeout(Duration::from_secs(1)).unwrap());
    release.send(()).unwrap();
    let packets = lane.finish(1920 * 151, &mut pixels, end).unwrap();
    assert_eq!(lane.timing.replies, 2);
    assert_eq!(lane.timing.late, 1);
    assert_eq!(lane.timing.last_late.unwrap().sample_48k, 0);
    assert_eq!(pixels, [25, 44, 63, 255]);
    assert_eq!(pixels.as_ptr(), address);
    assert!(matches!(&packets[0],Message::Video(1,data) if data.as_ref()==pixels));
}
