//! Interrupt real Mandarin speech at a non-zero PCM boundary. A solo
//! monitor measures the exact role waveform. Two independent media tones
//! must survive in the recorder and the external RTMP decoder.
use super::*;
use orange_program::video::{Profile, Rate};

const TONES: [u32; 2] = [3000, 5200];
const ROUNDS: usize = 30;

#[test]
#[ignore = "local Mandarin synthesis, FFmpeg and a loopback publisher"]
fn interrupt_mixed_role_at_25fps() {
    exercise(Rate::Fps25);
}

#[test]
#[ignore = "local Mandarin synthesis, FFmpeg and a loopback publisher"]
fn interrupt_mixed_role_at_30fps() {
    exercise(Rate::Fps30);
}

fn exercise(rate: Rate) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let mut scene = Scene::new(1, "混播打断".into());
    for hz in TONES {
        let path = root.join(format!("tone-{hz}.wav"));
        assert!(
            tool("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency={hz}:sample_rate=48000:duration=120")
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let mut clip = Clip::new(store.import_clip(&path).unwrap());
        clip.repeat = true;
        scene.add(Input::Media { clip }).unwrap();
    }
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut levels = Levels::default();
    levels.routes.monitor.programme = false;
    let mut cfg = config(root, &scene, levels);
    cfg["session"]["actor_key"] = json!("orange-duck");
    cfg["scene_host"] = json!({"name":"主持","asset":asset});
    cfg["video"] = json!(Profile {
        rate,
        ..Default::default()
    });
    cfg["recording"]["segment_seconds"] = json!(300);
    let target = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{target}/live");
    let mut sink = receiver(&format!("{url}/check"), root, "stream");
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([
            {"id":"wide","server":url,"stream_key":"check","canvas":"landscape"}
        ]),
        cfg,
    );
    let ready = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["scene"]["renderer_pid"].is_number()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 750
    });
    let (header, mut monitor) = super::super::listening::subscribe(&addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    let first = Block::read(&mut monitor).unwrap();
    let start = first.sample;
    let mut samples = first.pcm.to_vec();
    let read = |samples: &mut Vec<i16>, monitor: &mut BufReader<TcpStream>| {
        let b = Block::read(monitor).unwrap();
        assert_eq!(
            b.sample,
            start + samples.len() as u64,
            "monitor discontinuity"
        );
        samples.extend(b.pcm);
    };
    let mut rows = vec![];
    let mut times = vec![];
    let mut audible = Vec::new();
    let mut previous = 0;
    for round in 1..=ROUNDS {
        let ack = admin(
            &addr,
            json!({"command":"speak","session_id":ID,"request_id":format!("release-{round}"),
            "text":"大家好，欢迎来到橙子直播间，现在为大家介绍今天的活动安排。"}),
        );
        assert!(ack["generation"].is_u64(), "{ack}");
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            read(&mut samples, &mut monitor);
            let tail = &samples[samples.len() - 1920..];
            if tail.last().unwrap().unsigned_abs() > 500
                && tail.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>() > 1000 * 1000 * 1920
            {
                break;
            }
            if Instant::now() >= until {
                let state = admin(&addr, json!({"command":"snapshot"}));
                panic!(
                    "round {round}: no voiced boundary, state {}, error {}, monitor peak {}",
                    state["cue"]["state"],
                    state["cue"]["error"],
                    samples.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0)
                );
            }
        }
        let stop = admin(&addr, json!({"command":"interrupt","session_id":ID}));
        let confirmed = Instant::now();
        assert_eq!(stop["interrupted"], true);
        let stopped = wait(&addr, |s| {
            s["cue"]["generation"] == stop["generation"] && s["cue"]["silenced"] == true
        });
        let observed = confirmed.elapsed().as_micros() as u64;
        let cue = &stopped["cue"];
        assert_eq!(cue["state"], "cancelled");
        let receipt = cue["stop_us"].as_u64().unwrap();
        if cue["had_audio"] == true {
            audible.push(receipt);
            audible.sort_unstable();
        }
        let stats = &stopped["interruptions"];
        assert_eq!(stats["generation"], stop["generation"]);
        assert_eq!(stats["last_us"], receipt);
        assert_eq!(stats["audible"], audible.len());
        assert_eq!(stats["silent"], round - audible.len());
        if !audible.is_empty() {
            assert_eq!(stats["p50_us"], audible[audible.len().div_ceil(2) - 1]);
            assert_eq!(
                stats["p95_us"],
                audible[(audible.len() * 95).div_ceil(100) - 1]
            );
        }
        let length = cue["release_samples"].as_u64().unwrap();
        let end = cue["silenced_sample_48k"].as_u64().unwrap();
        let begin = end - length;
        assert!(begin > previous && begin >= start + samples.len() as u64);
        while start + (samples.len() as u64) < end + 24000 {
            read(&mut samples, &mut monitor)
        }
        let i = (begin - start) as usize;
        let j = (end - start) as usize;
        let before = samples[i - 1];
        assert_eq!(length, if before == 0 { 0 } else { 144 });
        if length != 0 {
            assert_eq!(cue["had_audio"], true);
            assert_eq!(samples[i], before);
            assert!(
                samples[i..j]
                    .windows(2)
                    .all(|p| p[1].unsigned_abs() <= p[0].unsigned_abs()
                        && p[0].abs_diff(p[1]) <= 345)
            );
            assert_eq!(samples[j - 1], 0);
        }
        assert!(
            samples[j..].iter().all(|v| *v == 0),
            "late speech after stop"
        );
        rows.push(
            json!({"generation":stop["generation"],"frame_sample":begin,"silent_sample":end,
            "last_amplitude":before.unsigned_abs(),"release_samples":length,
            "stop_us":receipt,"poll_after_ack_us":observed}),
        );
        times.push(receipt);
        previous = end;
    }
    let file = finish(&mut worker, &addr, root);
    wait_exit(&mut sink);
    let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(record.lost, 0);
    assert_eq!(record.outputs[0].retries, 0);
    assert_eq!(
        record.events.iter().filter(|e| e.2 == "voice_stop").count(),
        ROUNDS
    );
    let network = root.join("stream.flv");
    let origin = ready["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap()
        * 48
        + (seconds(&packets(&network, "a")[0]) * 48000.).round() as u64;
    let disk = check(&audio(&file), 0, &mut rows, "recording");
    let remote = check(&audio(&network), origin, &mut rows, "network");
    times.sort_unstable();
    let ramps = rows.iter().filter(|r| r["release_samples"] == 144).count();
    assert!(ramps >= 20, "insufficient nonzero transitions: {ramps}");
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"rate":rate,
        "audible":audible.len(),"audible_p95_us":audible[(audible.len()*95).div_ceil(100)-1],
        "turns":ROUNDS,"ramps":ramps,"stop_us_p50":times[14],"stop_us_p95":times[28],"stop_us_max":times[29],
        "tones_hz":TONES,"network":remote,"recording":disk,"event_count":ROUNDS,"rows":rows});
    if let Some(dir) = proof() {
        std::fs::write(
            dir.join("interrupt.json"),
            serde_json::to_vec_pretty(&summary).unwrap(),
        )
        .unwrap();
    }
    println!(
        "Interrupts {rate:?} {ramps} ramps, p95 {} us, max {} us, {remote}",
        times[28], times[29]
    );
    assert!(times[28] <= 250000);
}

// Project 20 ms windows onto the two exact tones, independently of their
// phase. Check speech on both paths, including post-stop AAC carryover.
fn check(samples: &[i16], origin: u64, rows: &mut [Value], path: &str) -> Value {
    let mut minimum = [f64::MAX; 2];
    let mut residual = 0f64;
    let mut windows = 0;
    let mut offsets = Vec::new();
    for row in rows {
        let at = (row["silent_sample"].as_u64().unwrap() - origin) as usize;
        let mut peak = 0f64;
        let mut tail_ms = 0;
        for (index, chunk) in samples[at - 9600..at + 19200]
            .as_chunks::<960>()
            .0
            .iter()
            .enumerate()
        {
            let mut remaining = chunk.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / 960.;
            for (i, hz) in TONES.iter().enumerate() {
                let (mut x, mut y) = (0., 0.);
                for (n, &s) in chunk.iter().enumerate() {
                    let angle = std::f64::consts::TAU * f64::from(*hz) * n as f64 / 48000.;
                    x += f64::from(s) * angle.cos();
                    y += f64::from(s) * angle.sin();
                }
                let amplitude = x.hypot(y) / 480.;
                minimum[i] = minimum[i].min(amplitude);
                remaining -= amplitude * amplitude / 2.;
            }
            let rms = remaining.max(0.).sqrt();
            peak = peak.max(rms);
            if index >= 10 && rms > 650. {
                tail_ms = (index - 9) * 20;
            }
            if index >= 18 {
                residual = residual.max(rms);
            }
            windows += 1;
        }
        assert!(peak > 650., "{path} missing voice for {row}, peak {peak}");
        offsets.push(tail_ms);
        row[path] = json!({"voice_peak_rms":peak.round() as u64,"tail_ms":tail_ms});
    }
    offsets.sort_unstable();
    let result = json!({"windows":windows,"min_amplitude":minimum,"max_tail_rms":residual,
        "tail_ms_p95":offsets[28],"tail_ms_max":offsets[29]});
    assert!(
        minimum.iter().all(|&v| v > 2400.) && residual < 250.,
        "{result}"
    );
    result
}
