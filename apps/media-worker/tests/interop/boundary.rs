//! Decode every packet across live recording cuts and final programme
//! shutdown. Only synthetic tones and a local loopback receiver are used.
use super::*;
use orange_program::video::{Profile, Rate};

fn check(path: &Path, rate: Rate, mask: Option<u8>) -> Value {
    let pictures = packets(path, "v");
    let aac = packets(path, "a");
    let pcm = audio(path);
    let step = rate.samples() as i64;
    assert!(pictures.len() >= 20);
    assert!(
        pictures
            .windows(2)
            .all(|w| ((seconds(&w[1]) - seconds(&w[0])) * 48000. - step as f64).abs() <= 49.)
    );
    assert_eq!(pcm.len(), aac.len() * 1024);
    let video_end = pictures.len() as i64 * step;
    let audio_end =
        ((seconds(aac.last().unwrap()) - seconds(&pictures[0])) * 48000.).round() as i64 + 1024;
    let mut last_signal = None;
    let mut rejected_peak = 0f64;
    if let Some(mask) = mask {
        for i in (0..=pcm.len() - 9600)
            .step_by(4800)
            .chain(std::iter::once(pcm.len() - 9600))
        {
            let levels = spectrum(&pcm, i);
            for (n, v) in levels.into_iter().enumerate() {
                if mask & (1 << n) != 0 {
                    assert!(v > 2200., "missing tone {n}, {levels:?}, at {i}");
                } else {
                    rejected_peak = rejected_peak.max(v);
                    assert!(v < 140., "wrong audio bus {n}, {levels:?}, at {i}");
                }
            }
        }
        let last = pcm.iter().rposition(|v| v.unsigned_abs() > 100).unwrap();
        last_signal = Some(pcm.len() - 1 - last);
    }
    json!({"frames":pictures.len(),"aac_packets":aac.len(),"video_end":video_end,"audio_end":audio_end,
        "coverage_delta":audio_end-video_end,"samples_after_signal":last_signal,"tone_mask":mask,"max_foreign_amplitude":rejected_peak})
}

fn recording_check(path: &Path, rate: Rate, mask: Option<u8>, expect_short: bool) -> Value {
    let mut stats = check(path, rate, mask);
    let inspection = orange_program::recording::recovery::inspect(path).unwrap();
    assert_eq!(stats["frames"], inspection.frames);
    assert_eq!(stats["aac_packets"], inspection.audio_packets);
    let timing = &inspection.timing;
    assert_eq!(timing.audio_rate, Some(48_000));
    let video_origin = timing.video.first_pts_us.unwrap();
    let samples = |us: i64| ((us - video_origin) as f64 * 0.048).round() as i64;
    let delta = timing.tail_us().unwrap();
    stats["packet_timing"] = json!({
        "video_end_us": timing.video.end_us,
        "audio_end_us": timing.audio.end_us,
        "tail_us": delta,
        "estimated_fps": timing.estimated_video_fps,
        "flagged": timing.unusual_tail(),
        "video_intervals": timing.video.large_intervals,
        "audio_intervals": timing.audio.large_intervals,
    });
    for (observed, reference) in [
        (samples(timing.video.end_us.unwrap()), "video_end"),
        (samples(timing.audio.end_us.unwrap()), "audio_end"),
        ((delta as f64 * 0.048).round() as i64, "coverage_delta"),
    ] {
        assert!(
            observed.abs_diff(stats[reference].as_i64().unwrap()) <= 96,
            "inspection disagrees with decoded packet timeline: {stats}"
        );
    }
    assert_eq!(timing.unusual_tail(), expect_short, "{stats}");
    assert_eq!(timing.video.first_irregular_us, None, "{stats}");
    assert_eq!(timing.audio.first_irregular_us, None, "{stats}");
    stats
}

fn covered(stats: &Value) {
    // Allow the encoder's last packet to pad the final partial unit.
    // Both tracks inherit timestamps rounded to milliseconds in FLV.
    let delta = stats["coverage_delta"].as_i64().unwrap();
    assert!(
        (-96..=1120).contains(&delta),
        "incomplete audio coverage {stats}"
    );
    if let Some(padding) = stats["samples_after_signal"].as_u64() {
        assert!(padding <= 1120, "tone cut short: {stats}");
    }
}

fn operation(addr: &str, mut request: Value) {
    request["session_id"] = ID.into();
    let reply = admin(addr, request);
    assert!(reply["error"].is_null(), "{reply}");
}

#[test]
#[ignore = "native AAC encoders, isolated recording and one loopback listener"]
fn live_pause_stop_restart_and_session_end_cover_every_last_picture() {
    for (rate, container, private, timer) in [
        (Rate::Fps25, "flv", true, false),
        (Rate::Fps30, "mp4", false, true),
        (Rate::Fps30, "mp4", true, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (mut scene, _) = setup(root);
        for (n, layer) in scene.layers.iter_mut().enumerate() {
            let Input::Media { clip } = &mut layer.input else {
                unreachable!()
            };
            clip.sends = Sends {
                stream: n == 0,
                recording: n == usize::from(private),
                monitor: false,
            };
        }
        let mut cfg = config(root, &scene, Levels::default());
        cfg["recording"]["container"] = container.into();
        cfg["video"] = json!(Profile {
            rate,
            ..Default::default()
        });
        let spec = cfg["recording"].clone();
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = format!("rtmp://{addr}/live");
        let mut sink = receiver(&format!("{url}/check"), root, "continuous");
        let (mut child, desk) = start_executable(
            &exe(),
            root,
            json!([
                {"id":"wide","server":url,"stream_key":"check","canvas":"landscape"}
            ]),
            cfg,
        );
        let running = wait(&desk, |s| {
            s["destinations"][0]["state"] == "sending"
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1470
        });
        let connection = running["destinations"][0]["connection"].clone();
        operation(
            &desk,
            json!({"command":"pause_recording","expected_run":1,"paused":true}),
        );
        let paused = wait(&desk, |s| s["recording"]["state"] == "paused");
        let ms = paused["recording"]["duration_ms"].as_u64().unwrap();
        // In private-mix runs, route a third marker to the recording
        // only while it is paused. It must be absent on both sides of
        // the cut, and the live receiver must never hear it.
        if private {
            route(
                &desk,
                0,
                3,
                Sends {
                    stream: false,
                    recording: true,
                    monitor: false,
                },
            );
            wait(&desk, |s| {
                s["recording"]["state"] == "paused"
                    && s["scene"]["media"][2]["sends"]["recording"] == true
            });
        }
        std::thread::sleep(Duration::from_millis(450));
        let settled = admin(&desk, json!({"command":"snapshot"}));
        assert_eq!(settled["recording"]["state"], "paused");
        assert_eq!(settled["recording"]["bytes"], paused["recording"]["bytes"]);
        assert_eq!(settled["recording"]["duration_ms"], ms);
        if private {
            route(
                &desk,
                1,
                3,
                Sends {
                    stream: false,
                    recording: false,
                    monitor: false,
                },
            );
        }
        operation(
            &desk,
            json!({"command":"pause_recording","expected_run":1,"paused":false}),
        );
        wait(&desk, |s| {
            s["recording"]["parts"] == 2
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > ms + 1300
        });
        operation(&desk, json!({"command":"stop_recording","expected_run":1}));
        wait(&desk, |s| s["recording"]["state"] == "stopped");
        operation(
            &desk,
            json!({"command":"start_recording","expected_run":1,"recording":spec}),
        );
        let last = wait(&desk, |s| {
            s["recording"]["run"] == 2 && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1150
        });
        assert_eq!(last["destinations"][0]["connection"], connection);
        assert_eq!(
            admin(
                &desk,
                json!({"command":"stop_recording","session_id":ID,"expected_run":1})
            )["error"],
            "recording changed"
        );
        if timer {
            operation(
                &desk,
                json!({"command":"set_end_timer","edit":{"expected":0,"change":{"operation":"arm","seconds":3}}}),
            );
        } else {
            operation(&desk, json!({"command":"shutdown"}));
        }
        wait_exit(&mut child);
        wait_exit(&mut sink);
        let profile = root.join(crate::WORKER_PROFILE);
        let reason = orange_sessions::end_reason(&profile, ID).unwrap().unwrap();
        assert_eq!(reason, if timer { "timer_stop" } else { "operator_stop" });
        let record = orange_sessions::record(&profile, 1, ID).unwrap();
        assert_eq!(record.recordings.len(), 3);
        assert_eq!(record.recording_runs.len(), 2);
        assert!(
            record
                .recording_runs
                .iter()
                .all(|x| x.closed && x.fault.is_none())
        );
        let parts = record
            .recordings
            .iter()
            .map(|f| {
                assert!(f.complete);
                recording_check(
                    Path::new(&f.path),
                    rate,
                    Some(if private { 2 } else { 1 }),
                    false,
                )
            })
            .collect::<Vec<_>>();
        let stream = check(&root.join("continuous.flv"), rate, Some(1));
        let report = json!({"version":env!("CARGO_PKG_VERSION"),"fps":rate.fps(),"container":container,
            "private":private,"reason":reason,"parts":parts,"stream":stream,
            "same_connection":true,"stale_stop_rejected":true,"sealed":true,"paused_marker":private,"stable_pause":true});
        eprintln!("Recording boundary evidence {report}");
        for item in &parts {
            covered(item)
        }
        covered(&stream)
    }
}

#[test]
#[ignore = "packaged native worker and isolated FFmpeg recording checks"]
fn recording_only_scene_and_full_screen_presenter_end_cleanly() {
    for (rate, presenter) in [(Rate::Fps25, false), (Rate::Fps30, true)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (scene, _) = setup(root);
        let mut cfg = config(root, &scene, Levels::default());
        cfg["recording"]["container"] = "mp4".into();
        cfg["video"] = json!(Profile {
            rate,
            ..Default::default()
        });
        if presenter {
            cfg.as_object_mut().unwrap().remove("scene");
            cfg["session"]["actor_key"] = "orange-duck".into();
            cfg["native"] = json!({"asset":orange_avatar::Asset::Builtin{id:"orange-duck".into()},"name":"测试","opening":""});
        }
        let (mut child, desk) = start_executable(&exe(), root, json!([]), cfg);
        wait(&desk, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1600
        });
        operation(&desk, json!({"command":"shutdown"}));
        wait_exit(&mut child);
        let profile = root.join(crate::WORKER_PROFILE);
        let record = orange_sessions::record(&profile, 1, ID).unwrap();
        assert!(record.recordings[0].complete);
        let stats = recording_check(
            Path::new(&record.recordings[0].path),
            rate,
            if presenter { None } else { Some(7) },
            false,
        );
        eprintln!(
            "Local boundary evidence {}",
            json!({"presenter":presenter,"fps":rate.fps(),"recording":stats})
        );
        covered(&stats);
    }
}

#[test]
#[ignore = "requires the 0.2.116 media worker and local FFmpeg tools"]
fn legacy_recordings_expose_short_audio_in_both_containers() {
    use orange_program::recording::recovery::{flv_to_mp4, inspect, save_copy};
    let worker = PathBuf::from(std::env::var_os("ORANGE_TEST_PREVIOUS_WORKER").unwrap());
    for (rate, container) in [(Rate::Fps25, "flv"), (Rate::Fps30, "mp4")] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (scene, _) = setup(root);
        let mut cfg = config(root, &scene, Levels::default());
        cfg["recording"]["container"] = container.into();
        cfg["video"] = json!(Profile {
            rate,
            ..Default::default()
        });
        let (mut child, desk) = start_executable(&worker, root, json!([]), cfg);
        wait(&desk, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1600
        });
        operation(&desk, json!({"command":"shutdown"}));
        wait_exit(&mut child);
        let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        let path = Path::new(&record.recordings[0].path);
        let stats = recording_check(path, rate, Some(7), true);
        assert!(stats["coverage_delta"].as_i64().unwrap() < -1024);
        let copy = if container == "flv" {
            flv_to_mp4(path, root).unwrap()
        } else {
            save_copy(path, root).unwrap()
        };
        assert_eq!(copy.source.timing, inspect(path).unwrap().timing);
        let copied = recording_check(&copy.path, rate, Some(7), true);
        eprintln!(
            "Legacy timing evidence {}",
            json!({"fps":rate.fps(),"container":container,
            "recording":stats,"review_copy":copied})
        );
    }
}
