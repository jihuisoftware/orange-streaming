use super::super::tests::{AAC, AVC, IDR};
use super::*;
use std::fs;

fn recording(fps: u32, rate: u32) -> Vec<u8> {
    let mut bytes = vec![];
    let asc = if rate == 48000 {
        AAC
    } else {
        &[0xaf, 0, 0x12, 0x10]
    };
    let mut mux = mp4::Mux::open(AVC, asc, &mut bytes).unwrap();
    let mut audio = 0;
    for frame in 0..4 * fps {
        let mut picture = IDR.to_vec();
        if !frame.is_multiple_of(fps) {
            picture[0] = 0x27;
            picture[9] = 0x41;
        }
        picture[10] = frame as u8;
        mux.packet(9, frame * 1000 / fps, &picture, &mut bytes)
            .unwrap();
        while audio * 1024 * fps < (frame + 1) * rate {
            mux.packet(
                8,
                audio * 1024000 / rate,
                &[0xaf, 1, audio as u8],
                &mut bytes,
            )
            .unwrap();
            audio += 1;
        }
    }
    let patch = mux.finish(&mut bytes);
    patch.apply(&mut io::Cursor::new(&mut bytes)).unwrap();
    bytes
}
fn values(source: &[u8], packets: &[Packet]) -> Vec<u8> {
    packets
        .iter()
        .map(|p| source[(p.offset + u64::from(p.size) - 1) as usize])
        .collect()
}

#[cfg(windows)]
#[test]
fn deep_highlight_and_recovery_names_stay_local_and_exclusive() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp
        .path()
        .join("profile and saved shows".repeat(7))
        .join("highlights".repeat(12));
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("原始视频.mp4");
    let bytes = recording(25, 48000);
    fs::write(&src, &bytes).unwrap();
    let output = dir.join("高光 01.mp4");
    let plan = || prepare(&src, 0..3000, || false).unwrap();
    let len = plan().save_silent(&output, |_, _| false).unwrap();
    assert_eq!(fs::metadata(&output).unwrap().len(), len);
    assert!(prepare(&output, 0..2500, || false).is_ok());
    assert_eq!(
        plan().save(&output, |_, _| false).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let prior = dir.join("原始视频-recovered-1.mp4");
    fs::write(&prior, b"original").unwrap();
    let copy = crate::recording::recovery::save_copy(&src, &dir).unwrap();
    assert_eq!(copy.path, dir.join("原始视频-recovered-2.mp4"));
    assert!(prepare(&copy.path, 0..2500, || false).is_ok());
    assert_eq!(fs::read(prior).unwrap(), b"original");
    assert_eq!(fs::read(src).unwrap(), bytes);
    assert_eq!(dir.read_dir().unwrap().count(), 4);
}

#[test]
fn both_clocks_keep_only_complete_in_range_packets_and_exact_track_ticks() {
    for (fps, rate) in [(25, 48000), (30, 44100), (30, 48000)] {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("source.mp4");
        let dest = tmp.path().join("高光.mp4");
        let bytes = recording(fps, rate);
        fs::write(&src, &bytes).unwrap();
        let prepared = prepare(&src, 105..2855, || false).unwrap();
        let info = prepared.summary();
        assert_eq!(info.previous_key_90k, Some(0));
        assert_eq!(info.start_90k, 90000);
        assert_eq!(info.frames, if fps == 25 { 46 } else { 55 });
        assert!(info.end_90k <= 2855 * 90 && info.end_90k > 2815 * 90);
        let s = &prepared.selection;
        let pictures = values(&bytes, &s.video);
        let audio = values(&bytes, &s.audio);
        assert_eq!(
            pictures,
            (fps as u8..fps as u8 + info.frames as u8).collect::<Vec<_>>()
        );
        assert!(s.audio.iter().all(|p| p.dts >= u64::from(rate)
            && (p.dts + 1024) * VIDEO <= info.end_90k * u64::from(rate)));
        assert!(info.audio_delay < 1024);
        let mut last = 0;
        let length = prepared
            .save(&dest, |n, total| {
                assert!(last <= n && n <= total);
                last = n;
                false
            })
            .unwrap();
        assert_eq!(last, info.payload_bytes);
        let generated = fs::read(&dest).unwrap();
        assert_eq!(length, generated.len() as u64);
        let copy = prepare(&dest, 0..4000, || false).unwrap();
        assert_eq!(copy.summary().start_90k, 0);
        assert_eq!(copy.summary().end_90k, info.end_90k - info.start_90k);
        assert_eq!(copy.summary().audio_delay, info.audio_delay);
        assert_eq!(values(&generated, &copy.selection.video), pictures);
        assert_eq!(values(&generated, &copy.selection.audio), audio);
        assert_eq!(fs::read(&src).unwrap(), bytes);
    }
}

#[test]
fn silent_copy_keeps_every_clock_and_picture_but_replaces_all_audio() {
    for (fps, rate, unit) in [(25, 48000, 4), (30, 44100, 6)] {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("original.mp4");
        let dest = tmp.path().join("silent.mp4");
        let source = recording(fps, rate);
        fs::write(&src, &source).unwrap();
        let ready = prepare(&src, 150..3555, || false).unwrap();
        let s = ready.summary();
        let pics = values(&source, &ready.selection.video);
        let mut done = 0;
        let length = ready
            .save_silent(&dest, |at, total| {
                assert!(done <= at && at <= total);
                done = at;
                false
            })
            .unwrap();
        assert_eq!(done, s.payload_bytes);
        let copy = prepare(&dest, 0..4000, || false).unwrap();
        let bytes = fs::read(&dest).unwrap();
        assert_eq!(length, bytes.len() as u64);
        assert_eq!(values(&bytes, &copy.selection.video), pics);
        let info = copy.summary();
        assert_eq!(info.audio_rate, rate);
        assert_eq!(info.audio_packets, s.audio_packets);
        assert_eq!(info.audio_delay, s.audio_delay);
        assert_eq!(info.audio_end, s.audio_end);
        assert!(copy.selection.audio.iter().all(|p| p.size == unit));
        assert_eq!(fs::read(&src).unwrap(), source);
    }
}

#[test]
fn cancelling_a_silent_copy_or_colliding_with_a_file_never_publishes_audio() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("original.mp4");
    let dest = tmp.path().join("silent.mp4");
    fs::write(&src, recording(25, 48000)).unwrap();
    let ready = || prepare(&src, 0..3000, || false).unwrap();
    let cancel = ready().save_silent(&dest, |n, total| n == total);
    assert_eq!(cancel.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
    fs::write(&dest, b"other").unwrap();
    assert_eq!(
        ready().save_silent(&dest, |_, _| false).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(dest).unwrap(), b"other");
}

#[test]
fn exact_cuts_do_not_move_to_another_gop_or_keep_an_audio_packet_across_the_out_point() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("source.mp4");
    fs::write(&path, recording(25, 48000)).unwrap();
    let p = prepare(&path, 1000..2000, || false).unwrap();
    let info = p.summary();
    assert_eq!(
        (info.start_90k, info.end_90k, info.frames),
        (90000, 180000, 25)
    );
    assert_eq!(info.audio_delay, 128);
    assert_eq!(info.audio_end, 93 * 1024 - 48000);
    assert_eq!(
        prepare(&path, 1001..3000, || false)
            .unwrap()
            .summary()
            .start_90k,
        180000
    );
    for range in [
        0..0,
        1..999,
        1001..2010,
        3001..4000,
        2000..2000,
        0..u64::MAX,
    ] {
        assert!(prepare(&path, range, || false).is_err());
    }
}

#[test]
fn reordered_picture_after_an_excluded_reference_cannot_leak_into_the_clip() {
    let mut s = Selection {
        requested: 100..300,
        ..Default::default()
    };
    let push = |s: &mut Selection, dts: i32, pts: i32, key: bool| {
        s.include(Packet {
            dts: (dts * 90) as u64,
            cts: (pts - dts) * 90,
            video: true,
            duration: 3600,
            flags: if key { 0x0200_0000 } else { 0x0101_0000 },
            offset: 0,
            size: 5,
        })
    };
    push(&mut s, 0, 80, true);
    push(&mut s, 40, 120, true);
    push(&mut s, 80, 240, false);
    push(&mut s, 120, 160, false);
    push(&mut s, 160, 200, false);
    push(&mut s, 200, 360, false);
    push(&mut s, 240, 280, false);
    assert_eq!(s.previous_key, Some(80 * 90));
    assert_eq!(s.first_pts, 120 * 90);
    assert_eq!(s.end_pts, 280 * 90);
    assert_eq!(s.video.len(), 4);
    assert!(s.video_closed);
}

#[test]
fn never_publish_partial_changed_or_cancelled_output() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("source.mp4");
    let dest = tmp.path().join("cut.mp4");
    fs::write(&src, recording(25, 48000)).unwrap();
    assert!(matches!(prepare(&src,0..2800,||true),Err(e) if e.kind()==io::ErrorKind::Interrupted));
    let ready = || prepare(&src, 0..2800, || false).unwrap();
    for until_end in [true, false] {
        let err = ready()
            .save(
                &dest,
                |n, total| if until_end { n == total } else { n > 40 },
            )
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    let mut changed = ready();
    changed.revision.bytes += 1;
    assert!(changed.save(&dest, |_, _| false).is_err());
    assert!(
        ready()
            .save(&tmp.path().join("clip.flv"), |_, _| false)
            .is_err()
    );
    assert!(ready().save(&src, |_, _| false).is_err());
    assert!(!dest.exists());
    let mut inserted = false;
    let err = ready()
        .save(&dest, |n, _| {
            if !inserted && n > 0 {
                fs::write(&dest, b"keep").unwrap();
                inserted = true;
            }
            false
        })
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&dest).unwrap(), b"keep");
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
}

#[test]
fn reject_bad_index_negative_start_or_false_sync_samples_and_malformed_selected_payloads() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("source.mp4");
    let dest = tmp.path().join("out.mp4");
    let bytes = recording(25, 48000);
    fs::write(&path, &bytes).unwrap();
    let p = prepare(&path, 500..3500, || false).unwrap();
    let key = p.selection.video[0].offset as usize;
    let body = p.selection.video[13].offset as usize;
    drop(p);
    let mut bad = bytes.clone();
    bad[key + 4] = 0x41;
    fs::write(&path, bad).unwrap();
    assert!(prepare(&path, 500..3500, || false).is_err());
    let mut bad = bytes.clone();
    bad[body] = 0xff;
    fs::write(&path, bad).unwrap();
    assert!(
        prepare(&path, 500..3500, || false)
            .unwrap()
            .save(&dest, |_, _| false)
            .is_err()
    );
    assert!(!dest.exists());
    let mut bad = bytes.clone();
    let at = bad.windows(4).position(|w| w == b"trun").unwrap();
    bad[at + 28..at + 32].copy_from_slice(&(-1i32).to_be_bytes());
    fs::write(&path, bad).unwrap();
    assert!(prepare(&path, 0..3500, || false).is_err());
    let mut bad = bytes.clone();
    let last = bad.len() - 20;
    bad[last] ^= 1;
    fs::write(&path, bad).unwrap();
    assert!(prepare(&path, 0..3500, || false).is_err());
    fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
    assert!(prepare(&path, 0..3500, || false).is_err());
}
