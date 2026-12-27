//! A single live session with three different mixes. Confirm the actual AAC
//! outputs and authenticated monitor feed against a known 500 Hz background.
use super::*;
use orange_program::mix::{DuckTrigger, Ducking};

const LENGTH: usize = 20 * 1920;
fn measure(path: &Path) -> Vec<u8> {
    audio(path).into_iter().flat_map(i16::to_le_bytes).collect()
}
fn read_monitor(addr: &str) -> (u64, (f64, f64)) {
    let (header, mut socket) = super::super::listening::subscribe(addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    let mut data = Vec::new();
    let mut start = 0;
    for i in 0..30 {
        let block = Block::read(&mut socket).unwrap();
        if i == 0 {
            start = block.sample;
        }
        assert_eq!(block.sample, start + i * 1920);
        data.extend(block.pcm.iter().flat_map(|v| v.to_le_bytes()));
    }
    (
        start + 9600,
        super::super::host::audio_levels(&data, 9600, LENGTH),
    )
}

#[test]
#[ignore = "Local Chinese speech, packaged scene workers, FFmpeg and a loopback RTMP receiver"]
fn live_ducking_changes_trigger_depth_and_routes_without_restarting() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = Scene::new(1, "Ducking".into());
    let mut bed = super::super::media::generate(
        &ImageStore::new(&root.join(crate::WORKER_PROFILE)),
        root,
        "wav",
    );
    bed.repeat = true;
    scene.add(Input::Media { clip: bed }).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut levels = Levels {
        duck_background: true,
        ducking: Ducking {
            trigger: DuckTrigger::Presenter,
            floor_percent: 55,
            attack_ms: 65,
            hold_ms: 950,
            release_ms: 200,
            threshold_db: -54,
            ..Default::default()
        },
        ..Default::default()
    };
    levels.presenter.percent = 55;
    levels.routes.recording.presenter = false;
    let mut cfg = config(root, &scene, levels);
    cfg["session"]["actor_key"] = json!("orange-duck");
    cfg["scene_host"] = json!({"name":"小橙","asset":asset});
    let target = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{target}/live");
    let mut receiver = receiver(&format!("{url}/check"), root, "stream");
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
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
    });
    assert_eq!(ready["mix"]["custom_ducking"], true);
    let origin = ready["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap();
    let capture = |speech: bool, expected: [u8; 3]| {
        let snapshot = wait(&addr, |s| {
            assert_ne!(
                s["cue"]["state"], "failed",
                "synthesis failed: {}",
                s["cue"]["error"]
            );
            let out = &s["mix"]["outputs"];
            (s["cue"]["state"] == "speaking") == speech
                && ["stream", "recording", "monitor"]
                    .into_iter()
                    .zip(expected)
                    .all(|(k, v)| {
                        out[k]["reduction_percent"] == v
                            && out[k]["system_reduction_percent"] == 0
                            && (if v > 0 {
                                out[k]["duck_rms"].as_u64().is_some_and(|v| v > 100)
                            } else {
                                out[k]["duck_rms"] == 0
                            })
                    })
        });
        let applied = snapshot["mix"]["applied_sample"].as_u64().unwrap();
        let (sample, pcm) = read_monitor(&addr);
        assert!(applied.is_multiple_of(1920) && sample > applied);
        let current = admin(&addr, json!({"command":"snapshot"}));
        assert_eq!(current["destinations"][0]["source_origin_ms"], origin);
        assert_eq!(current["cue"]["state"] == "speaking", speech);
        let rms = ["stream", "recording", "monitor"]
            .map(|k| snapshot["mix"]["outputs"][k]["duck_rms"].as_u64().unwrap());
        (sample, pcm, applied, rms)
    };
    let base = capture(false, [0; 3]);
    let ack = admin(
        &addr,
        json!({"command":"speak","session_id":ID,"request_id":"ducking-voice",
        "text":"欢迎来到橙子直播工作台。现在我们来听听背景声音和解说声音如何配合。调音师将切换两次设置，请留意不同线路的声音变化，最后我们会回到原来的背景声音。"}),
    );
    assert!(ack["generation"].is_u64(), "{ack}");
    let first = capture(true, [45, 0, 45]);
    levels.ducking.trigger = DuckTrigger::Microphone;
    adjust(&addr, 0, levels);
    let bypass = capture(true, [0; 3]);
    levels.ducking.trigger = DuckTrigger::Presenter;
    levels.ducking.floor_percent = 15;
    levels.routes.stream.presenter = false;
    levels.routes.recording.presenter = true;
    adjust(&addr, 1, levels);
    let second = capture(true, [0, 85, 85]);
    assert_eq!(
        admin(&addr, json!({"command":"interrupt","session_id":ID}))["interrupted"],
        true
    );
    let restored = capture(false, [0; 3]);
    let local = finish(&mut worker, &addr, root);
    wait_exit(&mut receiver);
    let file = root.join("stream.flv");
    let first_sample = origin * 48 + (seconds(&packets(&file, "a")[0]) * 48000.).round() as u64;
    // audio() checks the timestamp of every packet in both outputs.
    let net = measure(&file);
    let disk = measure(&local);
    let mut phases = vec![];
    for (phase, (sample, monitor, applied, rms), percent, spoken) in [
        ("initial", base, [100, 100, 100], [false; 3]),
        ("presenter", first, [55, 100, 55], [true, false, true]),
        ("microphone", bypass, [100; 3], [true, false, true]),
        ("rerouted", second, [100, 15, 15], [false, true, true]),
        ("interrupted", restored, [100; 3], [false; 3]),
    ] {
        let network = super::super::host::audio_levels(&net, sample - first_sample, LENGTH);
        let recording = super::super::host::audio_levels(&disk, sample, LENGTH);
        let results = [network, recording, monitor];
        phases.push(json!({"phase":phase,"sample":sample,"applied":applied,
            "trigger_rms":rms,"expected_percent":percent,"speech":spoken,"levels":results}));
        for (i, (music, voice)) in results.into_iter().enumerate() {
            let actual = music / 4095. * 100.;
            assert!(
                (actual - f64::from(percent[i])).abs() < if spoken[i] { 9. } else { 4. },
                "{phase} bus {i} {results:?}"
            );
            assert!(
                if spoken[i] {
                    voice > 300.
                } else {
                    voice < 100.
                },
                "{phase} bus {i} {results:?}"
            );
        }
    }
    eprintln!(
        "Ducking evidence {}",
        json!({"order":["stream","recording","monitor"],"measurements":["500_hz_amplitude","other_rms"],
        "window_samples":LENGTH,"origin_ms":origin,"clock_continuous":true,"phases":phases})
    );
}
