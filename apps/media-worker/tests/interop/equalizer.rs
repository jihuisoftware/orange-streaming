//! A simultaneous three-tone probe detects wrong-band and wrong-bus edits.
use super::*;
use orange_program::mix::SpeechEq;

const HZ: [f64; 3] = [160., 1600., 6400.];
type Spectrum = [u32; 3];

fn probe() -> String {
    let mut bytes = Vec::with_capacity(960000);
    for i in 0..480000 {
        let phase = std::f64::consts::TAU * f64::from(i) / 48000.;
        let x = HZ.map(|f| (phase * f).sin() * 3000.).iter().sum::<f64>();
        bytes.extend_from_slice(&(x.round() as i16).to_le_bytes());
    }
    STANDARD.encode(bytes)
}

fn measure(pcm: &[i16], position: usize, expected: Spectrum, tolerance: u32) -> Spectrum {
    let actual = HZ.map(|hz| amplitude(pcm, position, hz).round() as u32);
    for (v, t) in actual.into_iter().zip(expected) {
        assert!(
            v.abs_diff(t) <= if t == 0 { 30 } else { tolerance },
            "{actual:?} expected {expected:?}"
        );
    }
    actual
}

fn verify_bands(
    path: &Path,
    origin: u64,
    times: &[u64],
    targets: &[Spectrum],
    rate: Rate,
) -> Value {
    let (first, pcm, mut report) = timed_pcm(path, origin, rate);
    assert_eq!(times.len(), targets.len());
    let measured = times
        .iter()
        .zip(targets)
        .map(|(&sample, &target)| measure(&pcm, (sample - first) as usize, target, 165))
        .collect::<Vec<_>>();
    report["amplitudes"] = json!(measured);
    report
}

#[test]
#[ignore = "packaged worker, synthetic presenter, two FFmpeg receivers and local recording"]
fn live_speech_eq_preserves_routes_and_timing() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (mut child, addr, mut receivers) = launch(root, rate);
        let initial = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 900
                && s["destinations"]
                    .as_array()
                    .is_some_and(|d| d.len() == 2 && d.iter().all(|r| r["state"] == "sending"))
        });
        assert_eq!(initial["mix"]["speech_eq"], 1);
        let arm = command(
            &initial,
            json!({"op":"arm","approved":true,"automatic":false,"pcm":probe()}),
        );
        assert_eq!(admin(&addr, arm)["backup_revision"], 1);
        let armed = wait(&addr, |s| s["backup_voice"]["samples"] == 480000);
        assert_eq!(
            admin(&addr, command(&armed, json!({"op":"play"})))["backup_revision"],
            2
        );
        let speaking = wait(&addr, |s| s["cue"]["state"] == "speaking");
        let mut levels: Levels = serde_json::from_value(speaking["mix"]["levels"].clone()).unwrap();
        let mut version = speaking["mix"]["version"].as_u64().unwrap();
        let mut times = vec![];
        let mut applied = vec![];
        let mut monitor = vec![];
        let mut recorded = vec![];
        // Independent steady-state magnitudes including adjacent-band response.
        let live = [
            [3000; 3],
            [5986, 3028, 3002],
            [2973, 1504, 2846],
            [3002, 3162, 5986],
            [3002, 3162, 5986],
            [3000; 3],
        ];
        for (stage, goal) in live.into_iter().enumerate() {
            if stage > 0 {
                levels.effects.presenter_eq = match stage {
                    1 => Some(SpeechEq {
                        low_db: 6,
                        ..Default::default()
                    }),
                    2 => Some(SpeechEq {
                        mid_db: -6,
                        ..Default::default()
                    }),
                    3 | 4 => Some(SpeechEq {
                        high_db: 6,
                        ..Default::default()
                    }),
                    _ => None,
                };
                levels.routes.recording.presenter = stage != 4;
                let edit = json!({"command":"set_levels","session_id":ID,"expected":version,"levels":levels});
                if stage == 1 {
                    let mut bad = edit.clone();
                    bad["levels"]["effects"]["presenter_eq"]["low_db"] = 10.into();
                    assert!(admin(&addr, bad)["error"].is_string());
                }
                version += 1;
                assert_eq!(admin(&addr, edit.clone())["version"], version);
                assert_eq!(admin(&addr, edit.clone())["version"], version);
                let mut stale = edit;
                stale["levels"]["mute_all"] = true.into();
                assert_eq!(admin(&addr, stale)["error"], "mix changed");
            }
            let state = wait(&addr, |s| s["mix"]["applied_version"] == version);
            let at = state["mix"]["applied_sample"].as_u64().unwrap();
            assert_eq!(at % rate.samples() as u64, 0);
            let (point, pcm) = monitor_pcm(&addr);
            assert!(point > at);
            applied.push(at);
            times.push(point);
            monitor.push(measure(&pcm, 9600, goal, 3));
            recorded.push(if stage == 4 { [0; 3] } else { goal });
            let after = admin(&addr, json!({"command":"snapshot"}));
            assert_eq!(after["cue"]["state"], "speaking");
            assert_eq!(after["cue"]["generation"], speaking["cue"]["generation"]);
            assert_eq!(after["recording"]["run"], initial["recording"]["run"]);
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
        for (i, receiver) in receivers.iter_mut().enumerate() {
            wait_exit(receiver);
            let origin = initial["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap();
            outputs.push(verify_bands(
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
        let mp4 = verify_bands(
            Path::new(&log.recordings[0].path),
            0,
            &times,
            &recorded,
            rate,
        );
        println!(
            "Speech EQ evidence {}",
            json!({"fps":rate.fps(),"hz":HZ,"applied":applied,"measured_at":times,
            "monitor":monitor,"expected":live,"expected_recording":recorded,"outputs":outputs,"recording":mp4,
            "same_connections":true,"same_turn":true,"stale_denied":true,"invalid_denied":true})
        );
    }
}
