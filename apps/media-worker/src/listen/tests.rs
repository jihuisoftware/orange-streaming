use super::*;
use crate::monitor::Thumbnail;

#[test]
fn programme_and_monitor_share_one_jpeg_and_keep_independent_pcm_and_private_pixels() {
    let hub = Hub::new();
    let canvas = Canvas::Landscape;
    let tap = Tap::Recording { run: 3, epoch: 7 };
    let public = [222, 18, 23, 255].repeat(1280 * 720);
    let private = [30, 210, 48, 255].repeat(1280 * 720);
    let picture = Thumbnail::new(&public, (1280, 720));
    let clean = Thumbnail::new(&private, (1280, 720));
    hub.publish(canvas, Tap::Stream, 0, &[42; SAMPLES], &picture);
    assert_eq!(picture.attempts(), 0);
    let mut stream = hub.channel(canvas, Tap::Stream).subscribe();
    let mut monitor = hub.channel(canvas, Tap::Monitor).subscribe();
    let mut file = hub.channel(canvas, tap).subscribe();
    let expected = picture.jpeg().unwrap();
    hub.publish(canvas, Tap::Monitor, 0, &[11; SAMPLES], &picture);
    hub.publish(canvas, Tap::Stream, 0, &[22; SAMPLES], &picture);
    hub.publish(canvas, tap, 0, &[33; SAMPLES], &clean);
    let block = |rx: &mut broadcast::Receiver<Packet>| {
        let packet = rx.try_recv().unwrap();
        monitor_feed::Block::read(&mut packet.data.as_ref()).unwrap()
    };
    let a = block(&mut monitor);
    let b = block(&mut stream);
    let c = block(&mut file);
    assert_eq!(a.pcm, [11; SAMPLES]);
    assert_eq!(b.pcm, [22; SAMPLES]);
    assert_eq!(c.pcm, [33; SAMPLES]);
    assert_eq!(a.jpeg, expected);
    assert_eq!(b.jpeg, expected);
    assert_ne!(c.jpeg, expected);
    assert_eq!(picture.attempts(), 1);
    assert_eq!(clean.attempts(), 1);
    let next = Thumbnail::new(&private, (1280, 720));
    hub.publish(canvas, Tap::Monitor, SAMPLES as u64, &[44; SAMPLES], &next);
    let audio = block(&mut monitor);
    assert_eq!(audio.pcm, [44; SAMPLES]);
    assert!(audio.jpeg.is_empty());
    assert_eq!(next.attempts(), 0);
}
