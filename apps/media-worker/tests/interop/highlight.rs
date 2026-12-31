//! Compare copied samples with an independent demux of the entire source.
//! The worker records a moving pattern with an audible reference pulse.
use super::*;
use recovery::clip;

fn verify_packets(src: &Path, dest: &Path, summary: clip::Summary, video: bool) -> usize {
    let track = if video { "v" } else { "a" };
    let scale = if video {
        90000
    } else {
        u64::from(summary.audio_rate)
    };
    let start = (summary.start_90k * scale).div_ceil(90000);
    let base_tick = (summary.decode_start_90k * scale).div_ceil(90000);
    let end = summary.end_90k * scale / 90000;
    let tick = |p: &Value| (seconds(p) * scale as f64).round() as u64;
    let full = packets(src, track);
    let result = packets(dest, track);
    let expected: Vec<_> = full
        .iter()
        .filter(|p| {
            let at = tick(p);
            at >= start && if video { at < end } else { at + 1024 <= end }
        })
        .collect();
    assert_ne!(expected.len(), 0);
    assert_eq!(result.len(), expected.len());
    for (origin, actual) in expected.iter().zip(&result) {
        assert!(origin["data_hash"].is_string());
        assert_eq!(origin["data_hash"], actual["data_hash"]);
        assert_eq!(tick(origin) - base_tick, tick(actual));
    }
    if video {
        assert_eq!(tick(&result[0]), 0);
        assert!(result[0]["flags"].as_str().unwrap().contains('K'));
    } else {
        assert_eq!(tick(&result[0]), summary.audio_delay);
        assert!(summary.audio_delay.abs_diff(start - base_tick) < 1024);
    }
    result.len()
}

fn verify_silent(src: &Path, original: &Path, marks: std::ops::Range<u64>, expect_sound: bool) {
    let dest = original.with_file_name("silent-copy.mp4");
    let plan = clip::prepare(src, marks, || false).unwrap();
    let s = plan.summary();
    plan.save_silent(&dest, |_, _| false).unwrap();
    // Independent demux checks order, every video payload and both clocks.
    for track in ["v", "a"] {
        let old = packets(original, track);
        let new = packets(&dest, track);
        assert!(!old.is_empty());
        assert_eq!(old.len(), new.len());
        for (a, b) in old.iter().zip(&new) {
            assert_eq!(a["dts_time"], b["dts_time"]);
            assert_eq!(a["pts_time"], b["pts_time"]);
            if track == "v" {
                assert!(a["data_hash"].is_string());
                assert_eq!(a["data_hash"], b["data_hash"]);
            }
        }
    }
    let decode = |file: &Path| {
        let result = tool("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(file)
            .args(["-map", "0:a:0", "-f", "s16le", "pipe:1"])
            .output()
            .unwrap();
        assert!(result.status.success() && result.stderr.is_empty());
        result.stdout
    };
    let before = decode(original);
    let after = decode(&dest);
    assert!(!after.is_empty());
    assert_eq!(before.len(), after.len());
    let original_audible = before.iter().any(|b| *b != 0);
    if expect_sound {
        assert!(original_audible);
    }
    assert!(after.iter().all(|b| *b == 0));
    check_scene_playback(
        &dest,
        (s.end_90k - s.decode_start_90k) as f64 / 90000.,
        false,
        s.start_90k - s.decode_start_90k,
    );
    eprintln!(
        "Silent highlight {}",
        json!({"rate":s.audio_rate,"frames":s.frames,"packets":s.audio_packets,
       "samples_across_channels":after.len()/2,"peak":0,"original_audible":original_audible,"video_preserved":true,"silent_scene_playback":true,"first_pts_90k":s.start_90k-s.decode_start_90k})
    );
}

pub(super) fn verify_reordered(source: &Path, n: usize) {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("stereo.mp4");
    let ready = clip::prepare(source, 531..1945, || false).unwrap();
    let s = ready.summary();
    assert!(s.start_90k > 531 * 90 && s.end_90k <= 1945 * 90);
    assert!(s.start_90k > s.decode_start_90k);
    let bytes = ready.save(&dest, |_, _| false).unwrap();
    let video = |file: &Path| {
        let report = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v",
                "-show_packets",
                "-show_entries",
                "packet=dts,pts,duration,data_hash",
                "-show_data_hash",
                "SHA256",
                "-of",
                "json",
            ])
            .arg(file)
            .output()
            .unwrap();
        assert!(report.status.success());
        serde_json::from_slice::<Value>(&report.stdout).unwrap()["packets"]
            .as_array()
            .unwrap()
            .clone()
    };
    let raw = video(source);
    let out = video(&dest);
    let at = raw
        .iter()
        .position(|p| p["dts"] == s.decode_start_90k)
        .unwrap();
    assert_eq!(out.len() as u64, s.frames);
    assert!(
        out.windows(2)
            .any(|v| v[0]["pts"].as_i64().unwrap() > v[1]["pts"].as_i64().unwrap())
    );
    for (i, packet) in out.iter().enumerate() {
        let input = &raw[at + i];
        assert!(packet["data_hash"].is_string());
        assert_eq!(packet["data_hash"], input["data_hash"]);
        for key in ["pts", "dts"] {
            assert_eq!(
                packet[key].as_u64().unwrap() + s.decode_start_90k,
                input[key]
            );
        }
        let pts = input["pts"].as_u64().unwrap();
        assert!(pts >= s.start_90k && pts + input["duration"].as_u64().unwrap() <= s.end_90k);
    }
    assert_eq!(
        verify_packets(source, &dest, s, false) as u64,
        s.audio_packets
    );
    // The first relay pulse precedes the cut. The second sits inside it.
    verify_silent(source, &dest, 531..1945, n == 1);
    let decoded = check_file(&dest, "320,180", 25);
    assert_eq!(decoded["streams"][1]["sample_rate"], "44100");
    assert_eq!(decoded["streams"][1]["channels"], 2);
    let mut native = orange_capture::player::Review::open(&dest, 0).unwrap();
    let mut pictures = 0;
    while let Some(frame) = native.read().unwrap() {
        pictures += usize::from(frame.image.is_some());
    }
    assert!(pictures > 5);
    eprintln!(
        "Reordered clip {}",
        json!({"connection":n,"range":s,"bytes":bytes,
        "native_blocks_with_video":pictures,"stereo_44100":true,"matched_decode_and_presentation_times":true,"all_packet_hashes_match":true})
    );
}

#[test]
#[ignore = "Local packaged media worker, native MP4 playback and independent FFmpeg decode"]
fn lossless_highlights_from_wide_tall_and_remuxed_recordings() {
    let dir = tempfile::tempdir().unwrap();
    for (label, fps, canvas, dimensions) in [
        ("wide", 25, "landscape", "1280,720"),
        ("tall", 30, "portrait", "720,1280"),
        ("remux", 25, "landscape", "1280,720"),
    ] {
        let root = dir.path().join(label);
        std::fs::create_dir(&root).unwrap();
        let config = if label == "remux" {
            settings(&root, canvas, 60)
        } else {
            spec(&root, canvas, 60)
        };
        let (mut process, addr) = start_executable(
            &exe(),
            &root,
            json!([]),
            json!({
                "session":session(),"test_pattern":{"tone":true},"video":{"rate":format!("fps{fps}")},
                "recording":config
            }),
        );
        wait(&addr, |s| {
            assert_ne!(s["recording"]["state"], "failed");
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 7350
        });
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut process);
        let history = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        assert!(history.recordings[0].complete);
        let original = Path::new(&history.recordings[0].path);
        let source = if label == "remux" {
            recovery::flv_to_mp4(original, &root).unwrap().path
        } else {
            original.to_owned()
        };
        let original_bytes = std::fs::read(&source).unwrap();
        let marks = 317..6617;
        let ready = clip::prepare(&source, marks.clone(), || false).unwrap();
        let s = ready.summary();
        assert!(s.start_90k > marks.start * 90 && s.end_90k <= marks.end * 90);
        let dest = root.join("片段.mp4");
        let n = ready.save(&dest, |_, _| false).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), original_bytes);
        assert!(n < (original_bytes.len() as u64));
        verify_silent(&source, &dest, marks, true);
        let frames = verify_packets(&source, &dest, s, true);
        let packets = verify_packets(&source, &dest, s, false);
        assert_eq!((frames as u64, packets as u64), (s.frames, s.audio_packets));
        let info = check_file(&dest, dimensions, fps);
        assert!(info["end_delta_ms"].as_f64().unwrap() < 22.);
        let inspected = recovery::inspect(&dest).unwrap();
        assert!(inspected.indexed && inspected.discarded() == 0);
        assert_eq!(inspected.timing.video.first_pts_us, Some(0));
        reopen_as_source(&dest, info["end"].as_f64().unwrap());
        if let Some(d) = std::env::var_os("ORANGE_TEST_HIGHLIGHT_DIR") {
            let out = Path::new(&d).join(format!("{label}.mp4"));
            let mut sink = std::fs::File::create_new(out).unwrap();
            std::io::Write::write_all(&mut sink, &original_bytes).unwrap();
        }
        eprintln!(
            "Highlight evidence {}",
            json!({"case":label,"fps":fps,"source_bytes":original_bytes.len(),
            "saved_bytes":n,"range":s,"decoded":info,"all_packet_hashes_and_clocks_match":true,
            "reused_as_media":true,"original_unchanged":true})
        );
    }
}
