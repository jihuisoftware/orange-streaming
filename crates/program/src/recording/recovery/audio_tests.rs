//! Exercise both canonical layouts independently of the platform codecs.
use super::{
    tests::{AAC, AVC, IDR},
    *,
};

fn positions(bytes: &[u8], tag: &[u8; 4]) -> Vec<usize> {
    bytes
        .windows(4)
        .enumerate()
        .filter_map(|(i, b)| (b == tag).then_some(i))
        .collect()
}

fn stream(audio: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    let mut mux = mp4::Mux::open(AVC, audio, &mut bytes).unwrap();
    mux.packet(9, 0, IDR, &mut bytes).unwrap();
    mux.packet(8, 0, &[0xaf, 1, 33], &mut bytes).unwrap();
    mux.packet(8, 21, &[0xaf, 1, 34], &mut bytes).unwrap();
    // Force a separate audio-only fragment, followed by a video-only one.
    mux.packet(8, 350, &[0xaf, 1, 35], &mut bytes).unwrap();
    mux.packet(9, 400, IDR, &mut bytes).unwrap();
    mux.finish(&mut bytes)
        .apply(&mut io::Cursor::new(&mut bytes))
        .unwrap();
    bytes
}

#[test]
fn explicit_aac_edit_and_roll_groups_cover_each_packet_once() {
    for audio in [AAC, &[0xaf, 0, 0x12, 0x10]] {
        let bytes = stream(audio);
        let edit = positions(&bytes, b"elst");
        assert_eq!(edit.len(), 1);
        let i = edit[0];
        assert_eq!(number(&bytes[i - 4..]), 28);
        assert_eq!(
            &bytes[i + 4..i + 24],
            &[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]
        );
        let description = positions(&bytes, b"sgpd");
        assert_eq!(description.len(), 1);
        let i = description[0];
        assert_eq!(number(&bytes[i - 4..]), 26);
        assert_eq!(
            &bytes[i + 4..i + 22],
            b"\x01\0\0\0roll\0\0\0\x02\0\0\0\x01\xff\xff"
        );
        let groups = positions(&bytes, b"sbgp");
        assert_eq!(groups.len(), 3);
        assert_eq!(number(&bytes[groups[0] + 12..]), 0);
        for (&index, count) in groups[1..].iter().zip([2, 1]) {
            assert_eq!(number(&bytes[index - 4..]), 28);
            assert_eq!(&bytes[index + 4..index + 12], b"\0\0\0\0roll");
            assert_eq!(number(&bytes[index + 12..]), 1);
            assert_eq!(number(&bytes[index + 16..]), count);
            assert_eq!(number(&bytes[index + 20..]), 1);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("video.mp4");
        std::fs::write(&path, &bytes).unwrap();
        let report = inspect(&path).unwrap();
        assert!(report.indexed && !report.legacy_aac_timing);
        assert_eq!((report.frames, report.audio_packets), (2, 3));
        let copy = save_copy(&path, dir.path()).unwrap();
        assert_eq!(std::fs::read(copy.path).unwrap(), bytes);
    }
}

#[test]
fn explicit_aac_recovery_rejects_malformed_or_mixed_groups() {
    let bytes = stream(AAC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.mp4");
    let groups = positions(&bytes, b"sbgp");
    for i in [
        positions(&bytes, b"elst")[0] + 19,
        positions(&bytes, b"sgpd")[0] + 21,
        groups[0] + 15,
        groups[1] + 12,
        groups[1] + 19,
        groups[1] + 23,
    ] {
        let mut bad = bytes.clone();
        bad[i] ^= 1;
        std::fs::write(&path, bad).unwrap();
        assert!(inspect(&path).is_err());
    }
    let mut bad = bytes.clone();
    bad[groups[2] + 23] = 0;
    std::fs::write(&path, bad).unwrap();
    let prefix = inspect(&path).unwrap();
    assert!(!prefix.indexed);
    assert_eq!((prefix.frames, prefix.audio_packets), (1, 2));
    let copy = save_copy(&path, dir.path()).unwrap();
    let recovered = inspect(&copy.path).unwrap();
    assert!(recovered.indexed);
    assert_eq!(recovered.timing, prefix.timing);
}

// Legacy fragments deliberately use the historical on-disk fields directly.
// Include both signed picture offsets and audio-only/video-only runs.
fn old_file() -> Vec<u8> {
    let (header, mut bytes) = mp4::header_for(&AVC[5..], &AAC[2..], true).unwrap();
    let mut index = vec![];
    for (i, (video, audio)) in [(true, true), (false, true), (true, false)]
        .into_iter()
        .enumerate()
    {
        let size = 24 + u32::from(video) * 80 + u32::from(audio) * 76;
        let mut data = vec![];
        if video {
            index.push((i as u64 * 3600, bytes.len() as u64));
        }
        bytes.extend(size.to_be_bytes());
        bytes.extend(b"moof\0\0\0\x10mfhd\0\0\0\0");
        bytes.extend((i as u32 + 1).to_be_bytes());
        for id in [1u32, 2] {
            if (id == 1 && !video) || (id == 2 && !audio) {
                continue;
            }
            let v = id == 1;
            bytes.extend((if v { 80u32 } else { 76u32 }).to_be_bytes());
            bytes.extend(b"traf\0\0\0\x10tfhd\0\x02\0\0");
            bytes.extend(id.to_be_bytes());
            bytes.extend(b"\0\0\0\x14tfdt\x01\0\0\0");
            bytes.extend((i as u64 * if v { 3600 } else { 1024 }).to_be_bytes());
            bytes.extend((if v { 36u32 } else { 32u32 }).to_be_bytes());
            bytes.extend(b"trun");
            bytes.extend((if v { 0x01000f01u32 } else { 0x701u32 }).to_be_bytes());
            bytes.extend(1u32.to_be_bytes());
            bytes.extend((size + 8 + data.len() as u32).to_be_bytes());
            bytes.extend((if v { 3600u32 } else { 1024u32 }).to_be_bytes());
            let payload = if v { &IDR[5..] } else { &[9u8, 8, 7] };
            bytes.extend((payload.len() as u32).to_be_bytes());
            bytes.extend(0x02000000u32.to_be_bytes());
            if v {
                bytes.extend((if i == 0 { 90i32 } else { -90i32 }).to_be_bytes());
            }
            data.extend_from_slice(payload);
        }
        bytes.extend((8 + data.len() as u32).to_be_bytes());
        bytes.extend(b"mdat");
        bytes.extend(data);
    }
    mp4::boxes::index(&index, &mut bytes);
    bytes[header.duration..header.duration + 4].copy_from_slice(&119u32.to_be_bytes());
    bytes
}

#[test]
fn legacy_aac_rebuild_preserves_packet_payloads_and_clocks_and_rebuilds_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.mp4");
    let bytes = old_file();
    let third = positions(&bytes, b"moof")[2] - 4;
    for end in [bytes.len(), bytes.len() - 1, third + 8] {
        std::fs::write(&path, &bytes[..end]).unwrap();
        let before = inspect(&path).unwrap();
        assert!(before.legacy_aac_timing);
        assert_eq!(before.indexed, end == bytes.len());
        assert_eq!(before.frames, if end == third + 8 { 1 } else { 2 });
        let copy = save_copy(&path, dir.path()).unwrap();
        let after = inspect(&copy.path).unwrap();
        let result = std::fs::read(copy.path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes[..end]);
        assert!(after.indexed && !after.legacy_aac_timing && after.discarded() == 0);
        assert_eq!(before.timing, after.timing);
        assert_eq!(before.audio_packets, 2);
        assert_eq!(positions(&result, b"sbgp").len(), 3);
        let media = |b: &[u8]| {
            positions(b, b"mdat")
                .into_iter()
                .map(|p| b[p + 4..p - 4 + number(&b[p - 4..]) as usize].to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(media(&bytes[..end]), media(&result));
    }
}
