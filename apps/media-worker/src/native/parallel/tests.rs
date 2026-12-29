use super::*;
use bytes::Bytes;
use std::rc::Rc;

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
    fn compress(&mut self, pixels: &[u8], key: bool) -> Result<Vec<Message>> {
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
fn two_in_flight_encoders_keep_their_own_pixels_keys_and_times() {
    let start = || {
        let (entered, started) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(1);
        let (lane, _) = Lane::start(1600, move || {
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
    assert!(a.finish(1600, &mut left).is_err());
    // Both encoders must enter before either is allowed to finish.
    assert!(first.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(!second.recv_timeout(Duration::from_secs(1)).unwrap());
    next.send(()).unwrap();
    let packets = b.finish(0, &mut right).unwrap();
    assert!(matches!(&packets[0],Message::Video(0,p) if p.as_ref()==[21,22]));
    assert!(b.begin(0, &mut right).is_err());
    go.send(()).unwrap();
    let packets = a.finish(0, &mut left).unwrap();
    assert!(matches!(&packets[0],Message::Video(0,p) if p.as_ref()==[10,11]));
    assert_eq!(original, [left.as_ptr(), right.as_ptr()]);
    left[0] = 255;
    a.begin(1600, &mut left).unwrap();
    assert!(!first.recv_timeout(Duration::from_secs(1)).unwrap());
    go.send(()).unwrap();
    assert!(a.finish(1600, &mut left).is_err());
    assert_eq!(left, [255, 11]);
    b.begin(1600, &mut right).unwrap();
    next.send(()).unwrap();
    assert!(matches!(
        b.finish(1600, &mut right).unwrap()[0],
        Message::Video(1, _)
    ));
}

#[test]
fn codec_startup_error_is_returned_to_the_programme() {
    assert!(
        matches!(Lane::start::<Local>(1920,||Err("device unavailable".into())),Err(e) if e.to_string()=="device unavailable")
    );
}
