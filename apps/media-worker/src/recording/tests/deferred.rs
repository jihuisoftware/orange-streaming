use super::*;

fn writable(feed: &Feed) -> Permit {
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(p) = feed.file_permit() {
            return p;
        }
        assert!(Instant::now() < end, "writer never became ready");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn deferred_video_and_recording_mix_cannot_cross_a_control_boundary() {
    for boundary in ["pause", "replace", "gap", "subscriber", "deadline"] {
        let dir = tempfile::tempdir().unwrap();
        let recorder = Arc::new(Recorder::default());
        let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
        headers(&feed);
        let begin = || {
            recorder.start(spec(dir.path())).unwrap();
            feed.send(packet(true, 0)).unwrap();
            writable(&feed)
        };
        let permit = begin();
        let mut subscriber = None;
        match boundary {
            "pause" => {
                recorder.pause(true).unwrap();
                assert!(feed.file_permit().is_none());
                recorder.pause(false).unwrap()
            }
            "replace" => {
                assert!(recorder.finish());
                begin();
            }
            "gap" => feed.encoder_gap(true),
            "subscriber" => {
                subscriber = Some(feed.subscribe().1);
                assert!(feed.file_permit().is_none());
            }
            "deadline" => expire_before_wakeup(&recorder),
            _ => unreachable!(),
        }
        let audio = [Message::Audio(
            40,
            Bytes::from_static(b"\xaf\x01stale-audio"),
        )];
        assert!(
            !feed.finish_file_picture(&permit, &packet(false, 40), (1920, &[1; 1920]), &audio),
            "{boundary}"
        );
        feed.abandon_file_picture(&permit);
        if boundary == "replace" {
            assert!(feed.file_permit().is_some());
        }
        if let Some(mut rx) = subscriber {
            assert!(rx.try_recv().is_err());
        }
        assert!(recorder.finish());
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let data = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!data.windows(11).any(|b| b == b"stale-audio"));
            assert!(
                !tags(&data)
                    .iter()
                    .any(|&(kind, ts, _)| kind == 9 && ts == 40)
            );
        }
    }
}

#[test]
fn private_file_keeps_original_timestamps_and_no_network_copy() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
    headers(&feed);
    recorder.start(spec(dir.path())).unwrap();
    feed.send(packet(true, 0)).unwrap();
    let permit = writable(&feed);
    let audio = [Message::Audio(42, Bytes::from_static(b"\xaf\x01file-only"))];
    assert!(feed.finish_file_picture(&permit, &packet(false, 40), (1920, &[1; 1920]), &audio));
    feed.send(packet(false, 80)).unwrap();
    assert!(recorder.finish());
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(files.len(), 1);
    let data = std::fs::read(files[0].as_ref().unwrap().path()).unwrap();
    let media: Vec<_> = tags(&data).into_iter().filter(|t| t.2 == 1).collect();
    assert_eq!(media, [(9, 0, 1), (9, 40, 1), (8, 42, 1), (9, 80, 1)]);
}
