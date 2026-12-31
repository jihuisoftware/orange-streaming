use super::*;
mod layouts;
use crate::native::parallel::still::Encoder;
use crate::scenes::Prepared;
use bytes::Bytes;
use orange_program::video::{Profile, Resolution};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

type Calls = Arc<Mutex<Vec<(u64, bool)>>>;
struct Probe {
    calls: Calls,
    hold: Option<mpsc::Receiver<()>>,
}
impl Codec for Probe {
    fn header(&self) -> Result<Message> {
        Ok(Message::Video(0, Bytes::new()))
    }
    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        self.calls.lock().unwrap().push((at, key));
        if let Some(wait) = self.hold.take() {
            wait.recv_timeout(Duration::from_secs(5))?;
        }
        Ok(vec![Message::Video(
            (at / 48) as u32,
            Bytes::from(vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0, pixels[0]]),
        )])
    }
}
fn session(hold: Option<mpsc::Receiver<()>>) -> (OnAir, Lane, Vec<u8>, Calls) {
    let profile = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let mut scene = Scene::new(1, "Opening".into());
    scene.background = [40, 50, 60];
    let air = OnAir::new(Prepared::with_profile(scene, None, &profile).unwrap());
    let calls = Calls::default();
    let log = calls.clone();
    let mut wait = hold;
    let lane = Lane::start(1920, move || {
        Ok(Encoder::new(
            Probe {
                calls: log.clone(),
                hold: wait.take(),
            },
            &profile,
        ))
    })
    .unwrap();
    (air, lane, vec![0; 960 * 540 * 4], calls)
}
fn first(lane: &mut Lane, pixels: &mut Vec<u8>, colour: u8) {
    pixels.fill(colour);
    lane.begin(0, pixels).unwrap();
    let reply = lane
        .finish(0, pixels, Instant::now() + Duration::from_secs(2))
        .unwrap();
    assert!(matches!(&reply[..],[Message::Video(0,b)] if b[0]==0x17 && b[5]==colour));
}

#[test]
fn static_work_preparation_never_advances_media_and_checks_the_real_first_picture() {
    let (mut air, mut lane, mut pixels, calls) = session(None);
    prime(
        &mut air,
        &mut [Target::new(
            Canvas::Landscape,
            false,
            &mut lane,
            &mut pixels,
        )],
        Duration::from_secs(3),
        || false,
    );
    let status = lane.timing.opening.as_ref().unwrap();
    assert!(status.ready);
    assert_eq!(status.frames, 25);
    assert_eq!(status.renders, 1);
    assert_eq!(lane.timing.replies, 0);
    assert_eq!(lane.next, 0);
    // The standby frame replaces the planned opening at sample zero.
    first(&mut lane, &mut pixels, 83);
    assert_eq!(lane.timing.reused, 0);
    assert_eq!(lane.timing.peak.unwrap().sample_48k, 0);
    assert_eq!(calls.lock().unwrap().last(), Some(&(48000, true)));
}

#[test]
fn static_work_cancelled_prefix_cannot_serve_frame_zero_or_leak_into_live_metrics() {
    let (mut air, mut lane, mut pixels, calls) = session(None);
    prime(
        &mut air,
        &mut [Target::new(
            Canvas::Landscape,
            false,
            &mut lane,
            &mut pixels,
        )],
        Duration::from_secs(3),
        || calls.lock().unwrap().len() >= 3,
    );
    let status = lane.timing.opening.as_ref().unwrap();
    assert!(!status.ready);
    assert_eq!(status.frames, 3);
    assert_eq!(lane.timing.replies, 0);
    first(&mut lane, &mut pixels, 98);
    assert_eq!(calls.lock().unwrap()[3], (48000, true));
    assert_eq!(lane.timing.replies, 1);
}

#[test]
fn static_work_late_preparation_is_discarded_without_queuing_another_picture() {
    let (tx, rx) = mpsc::channel();
    let (mut air, mut lane, mut pixels, calls) = session(Some(rx));
    prime(
        &mut air,
        &mut [Target::new(
            Canvas::Landscape,
            false,
            &mut lane,
            &mut pixels,
        )],
        Duration::from_millis(150),
        || false,
    );
    assert_eq!(lane.state, State::LateOpening);
    assert_eq!(lane.begin(0, &mut pixels), Err(super::super::Miss::Late));
    tx.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while lane.state != State::Idle {
        lane.reclaim();
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    assert_eq!(lane.timing.replies, 0);
    assert_eq!(lane.timing.late, 0);
    first(&mut lane, &mut pixels, 139);
    assert_eq!(*calls.lock().unwrap(), [(0, true), (48000, true)]);
}

#[test]
fn static_work_live_devices_and_actors_cannot_be_sampled_ahead_of_the_clock() {
    let mut scene = Scene::new(1, "Device".into());
    scene.add(Input::Pattern).unwrap();
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Sweep);
    scene
        .add(Input::Avatar {
            digest: "a".repeat(64),
        })
        .unwrap();
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Live);
    scene.layers[1].input = Input::Capture {
        source: orange_program::scene::capture::Kind::Camera,
        standby_on_loss: false,
        stretch: false,
        target: None,
    };
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Live);
}
