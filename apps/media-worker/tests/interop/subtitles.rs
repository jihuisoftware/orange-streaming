//! Compare the actual encoded pixels at both orientations and in a recording.
//! The synthetic video has no white pixels, so it cannot masquerade as text.
#[path = "excerpt.rs"]
mod excerpt;
use super::*;
use orange_program::{
    scene::subtitles::Subtitles,
    video::{Profile, Rate},
};

// Keep small closing captions legible in the independent decoder.
const EDGE: usize = 320;
fn observe(
    path: &Path,
    origin: u64,
    portrait: bool,
    rate: Rate,
    expected: &[(u64, u64)],
    trimmed: bool,
) -> Value {
    let packets = packets(path, "v");
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            &format!("scale={EDGE}:{EDGE}:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    const STRIDE: usize = EDGE * EDGE * 3;
    let frames = raw.as_chunks::<STRIDE>().0;
    assert_eq!(frames.len(), packets.len());
    let step = 1000. / f64::from(rate.fps());
    assert!(
        packets
            .windows(2)
            .all(|w| ((seconds(&w[1]) - seconds(&w[0])) * 1000. - step).abs() <= 1.1)
    );
    let mut spans = Vec::new();
    let mut min_ink = usize::MAX;
    let mut start = None;
    for (frame, packet) in frames.iter().zip(&packets) {
        let time = origin + (seconds(packet) * 1000.).round() as u64;
        let mut ink = 0;
        for (i, p) in frame.as_chunks::<3>().0.iter().enumerate() {
            if p.iter().all(|c| *c > 165) {
                let y = i / EDGE;
                assert!(
                    if portrait {
                        y > EDGE * 7 / 12
                    } else {
                        y < EDGE * 5 / 12
                    },
                    "unexpected subtitle location at {time} ms"
                );
                ink += 1;
            }
        }
        if ink >= 10 {
            min_ink = min_ink.min(ink);
            start.get_or_insert(time);
        } else if let Some(from) = start.take() {
            spans.push((from, time));
        }
    }
    assert!(start.is_none());
    assert_eq!(spans.len(), expected.len(), "{spans:?} vs {expected:?}");
    let mut worst = 0;
    for ((a, b), (x, y)) in spans.iter().zip(expected) {
        worst = worst.max(a.abs_diff(*x)).max(b.abs_diff(*y));
    }
    assert!(
        worst <= step.ceil() as u64 + 1,
        "timing error {worst}: {spans:?} vs {expected:?}"
    );
    let mut result = json!({"frames":frames.len(),"min_caption_pixels":min_ink,"portrait":portrait,"spans_ms":spans,"worst_edge_error_ms":worst});
    if trimmed {
        result["excerpt"] = excerpt::measure(path, &raw);
    }
    result
}

fn verify(rate: Rate, trimmed: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let store = ImageStore::new(&profile);
    let source = tempfile::tempdir().unwrap();
    let library = ImageStore::new(source.path());
    let (mut clip, sample) = if trimmed {
        excerpt::source(&library, source.path())
    } else {
        (
            generate(&library, source.path(), "mp4"),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/templates/OrangeLive.srt"),
        )
    };
    clip.stretch = true;
    clip.repeat = true;
    clip.hide_at_end = false;
    let mut track = Subtitles::new(library.import_subtitles(&sample).unwrap());
    track.shift_ms = 80;
    track.landscape.centre = 21;
    track.portrait.centre = 79;
    track.landscape.size = 60;
    track.portrait.size = 54;
    clip.subtitles = Some(Box::new(track));
    let mut draft = Scene::new(2, "Subtitles".into());
    draft.add(Input::Media { clip }).unwrap();
    let bundle = source.path().join("captions.orange-scene");
    library.export_scene(&draft, &bundle).unwrap();
    let scene = store.import_scene(&bundle).unwrap();
    assert_eq!(scene, draft);
    drop(source);

    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks = [0, 1].map(|i| {
        receiver(
            &format!("{}/test", servers[i]),
            dir.path(),
            &format!("out{i}"),
        )
    });
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = start_executable(
        &exe,
        dir.path(),
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"session":{"id":SESSION,"room_id":1,"revision":1,"title":"字幕","actor_key":"scene"},
        "video":Profile{rate,..Default::default()},
        "recording":{"canvas":"landscape","directory":dir.path(),"segment_seconds":60},
        "scene":Scene::new(1,"Blank".into())}),
    );
    let until = Instant::now() + Duration::from_secs(25);
    let outputs = loop {
        let state = admin(&addr, json!({"command":"snapshot"}));
        let targets = state["destinations"].as_array().unwrap();
        if targets.len() == 2 && targets.iter().all(|o| o["state"] == "sending") {
            break targets.clone();
        }
        assert!(Instant::now() < until, "{state}");
        std::thread::sleep(Duration::from_millis(90));
    };
    let take = |expected, scene: &Scene| {
        admin(
            &addr,
            json!({"command":"take_scene","expected":expected,"scene":scene,"session_id":SESSION}),
        )
    };
    let ack = take(0, &scene);
    assert_eq!(ack["accepted"], 1, "{ack}");
    let at = |s: &Value| s["media"][0]["position"].as_u64().unwrap_or(0);
    let command = |revision: u64, op: Value| {
        let ack = admin(
            &addr,
            json!({"command":"media_control","session_id":SESSION,"version":1,"revision":revision,"layer":1,"transport":op}),
        );
        assert_eq!(ack["media_revision"], revision + 1, "{ack}");
        wait(&addr, |s| {
            s["media_revision"] == revision + 1 && s["media_pending"] == false
        })
    };
    let active = wait(&addr, |s| s["version"] == 1 && at(s) >= 600 * 48);
    let start = active["sample_48k"].as_u64().unwrap();
    let pause = command(0, json!({"op":"pause"}));
    assert!((400 * 48..1120 * 48).contains(&at(&pause)));
    let hold = wait(&addr, |s| position(s) >= position(&pause) + 800 * 48);
    assert_eq!(at(&pause), at(&hold));
    command(1, json!({"op":"play"}));
    let resumed = wait(&addr, |s| at(s) >= 1320 * 48);
    let shifted = position(&resumed) - at(&resumed);
    let looped = wait(&addr, |s| s["media"][0]["loops"] == 1 && at(s) > 160 * 48);
    let second = position(&looped) - at(&looped);
    command(2, json!({"op":"repeat","enabled":false}));
    let finished = wait(&addr, |s| s["media"][0]["finished"] == true);
    // The first poll after the clip ends can be several frames late.
    // Compare the last text edge against the actual end of the second pass.
    let duration = looped["media"][0]["duration"].as_u64().unwrap();
    if trimmed {
        let status = &looped["media"][0];
        assert_eq!(duration, 2957 * 48);
        assert_eq!(status["trim"], json!(excerpt::RANGE));
        assert!(status["file_duration"].as_u64().unwrap() >= 5 * 48000);
        let mut invalid = scene.clone();
        if let Input::Media { clip } = &mut invalid.layers[0].input {
            clip.trim.end_ms = Some(6000);
        }
        assert!(
            take(1, &invalid)["error"].is_string(),
            "out point beyond the file must fail before the take"
        );
    }
    let end = second + duration;
    assert!(position(&finished) >= end);
    let mut missing = scene.clone();
    if let Input::Media { clip } = &mut missing.layers[0].input {
        clip.subtitles.as_mut().unwrap().file.digest = "0".repeat(64);
    }
    assert!(
        take(1, &missing)["error"].is_string(),
        "a missing subtitle file must block the take"
    );
    let still = wait(&addr, |s| position(s) > end + 400 * 48);
    assert_eq!(still["version"], 1);
    command(3, json!({"op":"restart"}));
    let restarted = wait(&addr, |s| at(s) >= 1300 * 48 && at(s) < 1600 * 48);
    let restart = position(&restarted) - at(&restarted);
    let final_state = admin(&addr, json!({"command":"snapshot"}));
    for o in &outputs {
        let active = final_state["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["destination"] == o["destination"])
            .unwrap();
        assert_eq!(active["connection"], o["connection"]);
        assert_eq!(active["state"], "sending");
    }
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":SESSION}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&profile, 1, SESSION).unwrap();
    assert!(journal.recordings[0].complete);
    let ms = |n: u64| (n + 24) / 48;
    let expected = [
        (ms(start) + 400, ms(shifted) + 1120),
        (ms(shifted) + 1600, ms(shifted) + 2280),
        (ms(shifted) + 2760, ms(second)),
        (ms(second) + 400, ms(second) + 1120),
        (ms(second) + 1600, ms(second) + 2280),
        (ms(second) + 2760, ms(end)),
        (ms(restart) + 400, ms(restart) + 1120),
    ];
    let mut received = Vec::new();
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let origin = outputs
            .iter()
            .find(|o| o["destination"] == ["wide", "tall"][i])
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap();
        received.push(observe(
            &dir.path().join(format!("out{i}.flv")),
            origin,
            i == 1,
            rate,
            &expected,
            trimmed,
        ))
    }
    let recording = observe(
        Path::new(&journal.recordings[0].path),
        0,
        false,
        rate,
        &expected,
        trimmed,
    );
    assert_eq!(received[0]["spans_ms"], received[1]["spans_ms"]);
    json!({"fps":rate.fps(),"trimmed":trimmed,"expected_ms":expected,"receivers":received,"recording":recording,
        "clip_ms":ms(duration),"pause_ms":ms(shifted-start),"missing_asset_blocked":true,"same_connections":true,"restarted":true,
        "looped":true,"round_trip":true,"shift_ms":80})
}

#[test]
#[ignore = "requires native MP4 playback, encoding and local FFmpeg receivers"]
fn trimmed_subtitles_audio_and_picture_stay_inside_the_playback_window() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = verify(rate, true);
        eprintln!("Trim evidence {report}");
    }
}

#[test]
#[ignore = "requires native MP4 playback, encoding and local FFmpeg receivers"]
fn captions_follow_the_decoded_video_on_both_outputs_and_recording() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = verify(rate, false);
        eprintln!("Subtitle evidence {report}");
    }
}
