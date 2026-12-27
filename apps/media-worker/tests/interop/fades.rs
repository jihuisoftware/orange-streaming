//! Measure decoded signal levels against the independent programme clock.
use super::*;
use orange_program::{
    scene::media::{Fade, Fades, Trim},
    video::{Profile, Rate},
};

const PERIOD: u64 = 2177;
fn measure(path: &Path, origin: u64, start: u64, rate: Rate, peak: u8) -> Value {
    let video = packets(path, "v");
    let first = seconds(&packets(path, "a")[0]);
    let pixels = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=8:8:flags=area",
            "-pix_fmt",
            "gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    let frames = pixels.as_chunks::<64>().0;
    assert_eq!(frames.len(), video.len());
    let mut max_error = 0;
    let mut count = 0;
    let mut dark = 0;
    let mut full = 0;
    let mut partial = 0;
    for (packet, image) in video.iter().zip(frames) {
        let ms = origin as f64 + seconds(packet) * 1000. - start as f64 / 48.;
        if !(0.0..(2 * PERIOD) as f64).contains(&ms) {
            continue;
        }
        let t = ms % PERIOD as f64;
        let expected = (t / 800.).min((PERIOD as f64 - t) / 500.).min(1.);
        let level = image[36];
        let error = level.abs_diff((expected * f64::from(peak)).round() as u8);
        assert!(
            error <= 10,
            "{rate:?} {ms}ms {level} expected {expected} at {peak}"
        );
        max_error = max_error.max(error);
        count += 1;
        if level < peak / 6 {
            dark += 1;
        } else if level > peak - 8 {
            full += 1;
        } else {
            partial += 1;
        }
    }
    assert!(count >= rate.fps() * 4 && dark >= 6 && full >= 25 && partial >= 36);
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<i16> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p))
        .collect();
    let offset = start as i64 - (origin * 48) as i64 - (first * 48000.).round() as i64;
    let mut levels = vec![];
    for cycle in 0..2 {
        let amp = |at: u64| {
            let pos = offset + ((cycle * PERIOD + at - 100) * 48) as i64;
            amplitude(&pcm, pos as usize, 1000.)
        };
        let reference = amp(1050);
        assert!(reference > 2300., "tone level {reference}");
        let mut values = vec![];
        for (at, expected) in [
            (120, 0.30),
            (280, 0.70),
            (700, 1.),
            (1600, 0.824),
            (1840, 0.481),
            (2050, 0.181),
        ] {
            let actual = amp(at) / reference;
            assert!(
                (actual - expected).abs() < 0.095,
                "{rate:?} {at}ms {actual} expected {expected}"
            );
            values.push((actual * 1000.).round() as i32);
        }
        levels.push(values);
    }
    json!({"frames":count,"near_black":dark,"near_full":full,"partial":partial,
        "max_luma_error":max_error,"layout_peak":peak,"tone_per_mille":levels})
}

fn check(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let store = ImageStore::new(&profile);
    let temp = tempfile::tempdir().unwrap();
    let library = ImageStore::new(temp.path());
    let file = temp.path().join("white.mp4");
    assert!(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=white:s=160x90:d=3:r=30",
                "-f",
                "lavfi",
                "-i",
                "sine=f=1000:sample_rate=48000:d=3",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let mut clip = Clip::new(library.import_clip(&file).unwrap());
    clip.repeat = true;
    clip.stretch = true;
    clip.trim = Trim {
        start_ms: 417,
        end_ms: Some(2594),
    };
    clip.fades = Fades {
        audio: Fade {
            in_ms: 400,
            out_ms: 700,
        },
        video: Fade {
            in_ms: 800,
            out_ms: 500,
        },
    };
    let fades = clip.fades;
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let mut draft = Scene::new(2, "Fades".into());
    draft.background = [0; 3];
    draft.add(Input::Media { clip }).unwrap();
    draft.layers[0].portrait.opacity = 60;
    let bundle = temp.path().join("fades.orange-scene");
    library.export_scene(&draft, &bundle).unwrap();
    let scene = store.import_scene(&bundle).unwrap();
    assert_eq!(scene, draft);
    drop(temp);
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
        json!({"session":{"id":SESSION,"room_id":1,"revision":1,"title":"Fades","actor_key":"scene"},
        "video":Profile{rate,..Default::default()},
        "recording":{"canvas":"landscape","directory":dir.path(),"segment_seconds":60},
        "scene":blank}),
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

    let active = wait(&addr, |s| {
        s["version"] == 1
            && s["media"][0]["loops"].as_u64().unwrap_or(0) >= 2
            && s["media"][0]["position"].as_u64().unwrap_or(0) > 12000
    });
    assert_eq!(active["media"][0]["fades"], json!(fades));
    let start = active["sample_48k"].as_u64().unwrap();
    let now = admin(&addr, json!({"command":"snapshot"}));
    for output in &outputs {
        let current = now["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == output["destination"])
            .unwrap();
        assert_eq!(current["state"], "sending");
        assert_eq!(output["connection"], current["connection"]);
    }
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":SESSION}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let mut results = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let origin = outputs
            .iter()
            .find(|o| o["destination"] == ["wide", "tall"][i])
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap();
        results.push(measure(
            &dir.path().join(format!("out{i}.flv")),
            origin,
            start,
            rate,
            [255, 153][i],
        ));
    }
    let journal = orange_sessions::record(&profile, 1, SESSION).unwrap();
    assert_eq!(journal.recordings.len(), 1);
    assert!(journal.recordings[0].complete);
    let local = measure(Path::new(&journal.recordings[0].path), 0, start, rate, 255);
    json!({"fps":rate.fps(),"settings":fades,"excerpt_ms":PERIOD,"start_48k":start,
        "scene_round_trip":true,"same_connections":true,"receivers":results,"recording":local})
}

#[test]
#[ignore = "requires local packaged worker, FFmpeg and two loopback receivers"]
fn media_fades_follow_trimmed_loops_on_both_canvases_and_recording() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = check(rate);
        eprintln!("Media fade evidence {report}");
    }
}
