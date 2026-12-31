//! Measure actual programme, recording and monitor signal levels while a
//! single known presenter clip keeps playing through live mix revisions.
use super::*;
use orange_program::{
    mix::{Compressor, Levels},
    monitor_feed::{Block, VERSION},
    video::Rate,
};

#[path = "equalizer.rs"]
mod equalizer;

fn monitor_pcm(addr: &str) -> (u64, Vec<i16>) {
    let (header, mut socket) = super::super::listening::subscribe(addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    let mut samples = Vec::new();
    let mut first = 0;
    for i in 0..14 {
        let b = Block::read(&mut socket).unwrap();
        if i == 0 {
            first = b.sample;
        }
        assert_eq!(b.sample, first + i * 1920);
        samples.extend_from_slice(&b.pcm);
    }
    (first + 9600, samples)
}

fn monitor(addr: &str) -> (u64, u32) {
    let (at, samples) = monitor_pcm(addr);
    (at, amplitude(&samples, 9600, 770.).round() as u32)
}

fn timed_pcm(path: &Path, origin: u64, rate: Rate) -> (u64, Vec<i16>, Value) {
    let v = packets(path, "v");
    let a = packets(path, "a");
    for (packets, period) in [(&v, 1. / f64::from(rate.fps())), (&a, 1024. / 48000.)] {
        let first = seconds(&packets[0]);
        for (i, p) in packets.iter().enumerate() {
            assert!(
                (seconds(p) - first - i as f64 * period).abs() < 0.002,
                "packet gap {i}"
            );
        }
    }
    let raw = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm = raw
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect::<Vec<_>>();
    let first = origin * 48 + (seconds(&a[0]) * 48000.).round() as u64;
    (
        first,
        pcm,
        json!({"frames":v.len(),"audio_packets":a.len()}),
    )
}

fn verify(path: &Path, origin: u64, times: &[u64], expected: &[u32], rate: Rate) -> Value {
    let (first, pcm, mut report) = timed_pcm(path, origin, rate);
    let measured = times
        .iter()
        .map(|&at| amplitude(&pcm, (at - first) as usize, 770.).round() as u32)
        .collect::<Vec<_>>();
    for (v, goal) in measured.iter().zip(expected) {
        assert!(
            v.abs_diff(*goal) < if *goal == 0 { 30 } else { 110 },
            "{measured:?} expected {expected:?}"
        );
    }
    report["amplitudes"] = json!(measured);
    report
}

#[test]
#[ignore = "packaged presenter, isolated profile, local monitor, two FFmpeg receivers"]
fn live_speech_compression_preserves_routes_and_signal_timing() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let (mut child, addr, mut sinks) = launch(root, rate);
        let initial = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 900
                && s["destinations"]
                    .as_array()
                    .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
        });
        assert_eq!(initial["mix"]["speech_compression"], 1);
        let load = command(
            &initial,
            json!({"op":"arm","approved":true,"automatic":false,"pcm":tone(10)}),
        );
        assert_eq!(admin(&addr, load)["backup_revision"], 1);
        let armed = wait(&addr, |s| s["backup_voice"]["samples"] == 480000);
        assert_eq!(
            admin(&addr, command(&armed, json!({"op":"play"})))["backup_revision"],
            2
        );
        let playing = wait(&addr, |s| s["cue"]["state"] == "speaking");
        let mut levels: Levels = serde_json::from_value(playing["mix"]["levels"].clone()).unwrap();
        let mut times = vec![];
        let mut tapped = vec![];
        let mut live = vec![];
        let mut recorded = vec![];
        let mut meters = vec![];
        let mut applied = vec![];
        let mut version = playing["mix"]["version"].as_u64().unwrap();
        for stage in 0..5 {
            if stage > 0 {
                match stage {
                    1 => levels.effects.presenter_compressor = Some(Compressor::default()),
                    2 => {
                        levels.effects.presenter_compressor = Some(Compressor {
                            threshold_db: -24,
                            ratio: 5,
                            attack_ms: 4,
                            release_ms: 140,
                        })
                    }
                    3 => levels.routes.recording.presenter = false,
                    _ => {
                        levels.routes.recording.presenter = true;
                        levels.effects.presenter_compressor = None;
                    }
                }
                let edit = json!({"command":"set_levels","session_id":ID,"expected":version,"levels":levels});
                if stage == 1 {
                    let mut invalid = edit.clone();
                    invalid["levels"]["effects"]["presenter_compressor"]["ratio"] = 0.into();
                    assert!(admin(&addr, invalid)["error"].is_string());
                }
                version += 1;
                assert_eq!(admin(&addr, edit.clone())["version"], version);
                assert_eq!(admin(&addr, edit.clone())["version"], version);
                let mut stale = edit;
                stale["levels"]["mute_all"] = true.into();
                assert_eq!(admin(&addr, stale)["error"], "mix changed");
            }
            let s = wait(&addr, |s| s["mix"]["applied_version"] == version);
            let at = s["mix"]["applied_sample"].as_u64().unwrap();
            assert_eq!(at % rate.samples() as u64, 0);
            applied.push(at);
            let (point, value) = monitor(&addr);
            assert!(point > at);
            times.push(point);
            tapped.push(value);
            // Both tested levels are above the high edge of the 6 dB knee.
            let db = match stage {
                1 => (20. * (6000.0_f64 / 32768.).log10() + 18.) * 2. / 3.,
                2 | 3 => (20. * (6000.0_f64 / 32768.).log10() + 24.) * 0.8,
                _ => 0.,
            };
            let goal = (6000. * 10_f64.powf(-db / 20.)).round() as u32;
            live.push(goal);
            recorded.push(if stage == 3 { 0 } else { goal });
            assert!(value.abs_diff(goal) < 24, "{stage}: {value} vs {goal}");
            let after = admin(&addr, json!({"command":"snapshot"}));
            assert_eq!(after["cue"]["state"], "speaking");
            assert_eq!(after["cue"]["generation"], playing["cue"]["generation"]);
            assert_eq!(after["recording"]["run"], initial["recording"]["run"]);
            let readings = ["stream", "recording", "monitor"].map(|key| {
                let m = &after["mix"]["outputs"][key];
                assert_eq!(m["mic_compression_db10"], 0);
                let measured = m["presenter_compression_db10"].as_u64().unwrap();
                let expected = if stage == 3 && key == "recording" {
                    0
                } else {
                    (db * 10.).round() as u64
                };
                assert!(
                    measured.abs_diff(expected) <= 1,
                    "{stage}: {key} {measured} vs {expected}"
                );
                measured
            });
            meters.push(readings);
            for i in 0..2 {
                assert_eq!(
                    after["destinations"][i]["connection"],
                    initial["destinations"][i]["connection"]
                );
            }
        }
        assert_eq!(
            admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
            true
        );
        wait_exit(&mut child);
        let mut outputs = vec![];
        for (i, sink) in sinks.iter_mut().enumerate() {
            wait_exit(sink);
            let origin = initial["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap();
            outputs.push(verify(
                &root.join(format!("out{i}.flv")),
                origin,
                &times,
                &live,
                rate,
            ));
        }
        let db = root.join(crate::WORKER_PROFILE).join("SceneStudio");
        let log = orange_sessions::record(&db, 1, ID).unwrap();
        assert_eq!(log.recordings.len(), 1);
        assert!(log.recordings[0].complete);
        let mp4 = verify(
            Path::new(&log.recordings[0].path),
            0,
            &times,
            &recorded,
            rate,
        );
        eprintln!(
            "Speech compression evidence {}",
            json!({"version":env!("CARGO_PKG_VERSION"),"fps":rate.fps(),
            "applied":applied,"measured_at":times,"monitor":tapped,"expected":live,"expected_recording":recorded,
            "reduction_db10":meters,"outputs":outputs,"recording":mp4,"same_connections":true,"same_turn":true,"stale_denied":true,"invalid_denied":true})
        );
    }
}
