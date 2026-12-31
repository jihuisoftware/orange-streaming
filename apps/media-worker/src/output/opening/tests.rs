use super::*;
use crate::recording::Recorder;
use bytes::Bytes;
use std::{sync::Arc, time::Instant};

fn fixture() -> Feed {
    Feed::new(Arc::new(Recorder::default()), None)
}
fn headers(feed: &Feed) {
    feed.send(Message::Video(
        0,
        Bytes::from_static(&[0x17, 0, 0, 0, 0, 1]),
    ))
    .unwrap();
    feed.send(Message::Audio(0, Bytes::from_static(&[0xaf, 0, 1])))
        .unwrap();
}
fn video(t: u32, key: bool) -> Message {
    Message::Video(
        t,
        Bytes::from(vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 2, t as u8]),
    )
}
fn picture(t: u32, key: bool) -> Routed {
    Routed {
        enqueued: Instant::now(),
        message: video(t, key),
        video_number: Some(u64::from(t)),
    }
}

#[tokio::test]
async fn relay_opening_has_no_preroll_and_no_gap_to_the_live_receiver() {
    let feed = fixture();
    headers(&feed);
    feed.send(video(0, true)).unwrap();
    let early = Input::prepare(&feed);
    // These packets are dispatched before the sender task is scheduled.
    feed.send(video(1, false)).unwrap();
    feed.send(video(2, true)).unwrap();
    feed.send(Message::Audio(3, Bytes::from_static(&[0xaf, 1, 7])))
        .unwrap();
    feed.send(video(4, false)).unwrap();
    let mut input = Input::connected(&feed, early);
    assert_eq!(input.packets.metrics().unwrap().frames, 2);
    assert!(input.headers.video.is_some() && input.headers.audio.is_some());
    feed.send(video(5, false)).unwrap();
    for expected in 2..=5 {
        let p = input.packets.recv().await.unwrap();
        match p.message {
            Message::Video(t, b) => {
                assert_eq!(t, expected);
                assert_eq!(b[4], 2);
            }
            Message::Audio(t, _) => assert_eq!((t, expected), (3, 3)),
            _ => panic!(),
        }
    }
    assert!(input.packets.is_empty());
    assert!(
        Input::prepare(&Feed::new(
            Arc::new(Recorder::default()),
            Some(orange_program::canvas::Canvas::Portrait)
        ))
        .is_none()
    );
}

#[test]
fn relay_opening_rejects_stale_overflowed_and_lagged_prefixes() {
    let feed = fixture();
    headers(&feed);
    let mut input = Input::prepare(&feed).unwrap();
    input.push(picture(0, true));
    input.packets.prefix.front_mut().unwrap().enqueued = Instant::now() - Duration::from_secs(3);
    input.push(picture(1, false));
    assert!(input.packets.is_empty());
    input.push(picture(2, true));
    for i in 0..MAX_PACKETS {
        input.push(picture(i as u32, false));
    }
    assert!(input.packets.is_empty());
    let large = Bytes::from(vec![0; 2 * 1024 * 1024]);
    input.push(picture(3, true));
    for _ in 0..4 {
        input.push(Routed {
            enqueued: Instant::now(),
            message: Message::Audio(4, large.clone()),
            video_number: None,
        });
    }
    assert!(input.packets.is_empty());
    input.push(picture(5, true));
    for _ in 0..=crate::rtmp::FEED_CAPACITY {
        feed.send(video(6, false)).unwrap();
    }
    let fresh = Input::connected(&feed, Some(input));
    assert!(fresh.packets.is_empty());
    assert!(fresh.headers.video.is_some());
}

#[test]
fn relay_opening_never_relabels_media_across_format_changes_or_end_of_sequence() {
    let feed = fixture();
    let mut input = Input::prepare(&feed).unwrap();
    input.push(picture(0, true));
    assert!(input.packets.is_empty());
    headers(&feed);
    feed.send(video(10, true)).unwrap();
    headers(&feed);
    let input = Input::connected(&feed, Some(input));
    assert_eq!(input.packets.len(), 1);
    feed.send(Message::Video(
        10,
        Bytes::from_static(&[0x17, 0, 0, 0, 0, 3]),
    ))
    .unwrap();
    feed.send(video(11, false)).unwrap();
    let input = Input::connected(&feed, Some(input));
    assert!(input.packets.is_empty());
    feed.send(video(12, true)).unwrap();
    feed.send(Message::Audio(12, Bytes::from_static(&[0xaf, 0, 5])))
        .unwrap();
    feed.send(video(13, false)).unwrap();
    let input = Input::connected(&feed, Some(input));
    assert!(input.packets.is_empty());
    feed.send(video(14, true)).unwrap();
    feed.send(Message::Video(15, Bytes::from_static(&[0x17, 2, 0, 0, 0])))
        .unwrap();
    let input = Input::connected(&feed, Some(input));
    assert!(input.packets.is_empty());
}

#[tokio::test]
async fn relay_opening_never_transfers_an_old_attempt_to_its_successor() {
    let feed = fixture();
    headers(&feed);
    let first = Input::prepare(&feed);
    let other = Input::prepare(&feed);
    feed.send(video(0, true)).unwrap();
    drop(first);
    let replacement = Input::prepare(&feed);
    feed.send(video(1, false)).unwrap();
    let mut active = Input::connected(&feed, other);
    let mut next = Input::connected(&feed, replacement);
    assert_eq!(active.packets.len(), 2);
    assert!(next.packets.is_empty());
    feed.send(video(2, true)).unwrap();
    assert_eq!(active.packets.recv().await.unwrap().video_number, Some(0));
    assert_eq!(next.packets.recv().await.unwrap().video_number, Some(2));
}

#[test]
fn relay_opening_keeps_a_newer_complete_chain_when_the_first_one_expires() {
    let feed = fixture();
    headers(&feed);
    let mut input = Input::prepare(&feed).unwrap();
    for i in 0..6 {
        input.push(picture(i, i == 0 || i == 3));
    }
    input.packets.prefix.front_mut().unwrap().enqueued = Instant::now() - Duration::from_secs(2);
    let input = Input::connected(&feed, Some(input));
    let m = input.packets.metrics().unwrap();
    assert!(m.valid());
    assert_eq!((m.frames, m.packets, m.bytes), (3, 3, 18));
    assert_eq!(input.packets.prefix.front().unwrap().video_number, Some(3));
}
