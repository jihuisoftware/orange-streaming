//! Decode the same animated rectangle on two receivers and a local file.
//! Use packet timestamps and known source geometry, not the production interpolator.
use super::*;
use orange_program::{
    scene::{
        Rect,
        motion::{Interpolation, Key, Repeat, Track},
    },
    video::{Profile, Rate},
};

fn target() -> Scene {
    let mut scene = Scene::new(2, "Motion".into());
    scene.background = [0; 3];
    scene.add(Input::Solid { rgb: [255; 3] }).unwrap();
    let layer = &mut scene.layers[0];
    layer.landscape.bounds = Rect {
        x: 60,
        y: 300,
        w: 200,
        h: 300,
    };
    layer.portrait.bounds = Rect {
        x: 300,
        y: 80,
        w: 240,
        h: 280,
    };
    let track = |bounds, opacity| {
        Some(Box::new(Track {
            start_opacity: 100,
            repeat: Repeat::PingPong,
            keys: vec![Key {
                at_ms: 1200,
                bounds,
                opacity,
                interpolation: Interpolation::Linear,
            }],
        }))
    };
    layer.motion.landscape = track(
        Rect {
            x: 640,
            y: 300,
            w: 300,
            h: 300,
        },
        100,
    );
    layer.motion.portrait = track(
        Rect {
            x: 300,
            y: 580,
            w: 340,
            h: 200,
        },
        60,
    );
    scene
}

fn measure(file: &Path, portrait: bool, origin: u64, times: [u64; 3], rate: Rate) -> Value {
    let [begin, exit, again] = times.map(|s| s as f64 / 48.);
    let (w, h) = if portrait { (90, 160) } else { (160, 90) };
    let video = packets(file, "v");
    let bytes = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-pix_fmt",
            "gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(video.len() * w * h, bytes.len());
    let mut counts = [0usize; 6];
    let mut worst_edge = 0f64;
    let mut worst_level = 0f64;
    let mut previous = None;
    for (packet, image) in video.iter().zip(bytes.chunks_exact(w * h)) {
        let ms = seconds(packet) * 1000. + origin as f64;
        if let Some(last) = previous {
            let step: f64 = ms - last;
            assert!((step - 1000. / f64::from(rate.fps())).abs() <= 1.1);
        }
        previous = Some(ms);
        let peak = *image.iter().max().unwrap();
        if ms < begin - 2. || (exit + 402. ..again - 2.).contains(&ms) {
            assert!(peak < 12, "unexpected pixels at {ms}, {peak}");
            counts[0] += 1;
            continue;
        }
        let (elapsed, gain, part) = if ms >= again - 2. {
            ((ms - again).max(0.), 1., 5)
        } else if ms >= exit {
            (ms - begin, (1. - (ms - exit) / 400.).max(0.), 4)
        } else {
            (
                ms - begin,
                ((ms - begin) / 400.).clamp(0., 1.),
                if ms < begin + 400. {
                    1
                } else if ms < begin + 1200. {
                    2
                } else {
                    3
                },
            )
        };
        if gain < 0.2 {
            continue;
        }
        let p = 1. - ((elapsed % 2400.) / 1200. - 1.).abs();
        let (x, y, width, height, level) = if portrait {
            (
                0.3,
                0.08 + 0.50 * p,
                0.24 + 0.10 * p,
                0.28 - 0.08 * p,
                255. * (1. - 0.4 * p),
            )
        } else {
            (0.06 + 0.58 * p, 0.30, 0.20 + 0.10 * p, 0.30, 255.)
        };
        let brightness = (f64::from(peak) - gain * level).abs();
        assert!(
            brightness <= 14.,
            "at {ms}ms, {peak} expected {} on {portrait}",
            gain * level
        );
        worst_level = worst_level.max(brightness);
        let mut edges = [w, h, 0, 0];
        for (i, v) in image.iter().enumerate() {
            if *v <= peak / 2 {
                continue;
            }
            edges[0] = edges[0].min(i % w);
            edges[1] = edges[1].min(i / w);
            edges[2] = edges[2].max(i % w + 1);
            edges[3] = edges[3].max(i / w + 1);
        }
        let expected = [
            x * w as f64,
            y * h as f64,
            (x + width) * w as f64,
            (y + height) * h as f64,
        ];
        for (got, want) in edges.into_iter().zip(expected) {
            let error = (got as f64 - want).abs();
            assert!(
                error <= 1.6,
                "edge mismatch at {ms}ms {edges:?} {expected:?}"
            );
            worst_edge = worst_edge.max(error);
        }
        counts[part] += 1;
    }
    assert!(
        counts
            .iter()
            .zip([12, 6, 15, 28, 6, 16])
            .all(|(n, min)| *n >= min),
        "{counts:?}"
    );
    json!({"portrait":portrait,"frames":video.len(),"counts":counts,"max_edge_error_px":worst_edge,"max_luma_error":worst_level})
}

/// Run the same preload, dissolve, cut and re-entry sequence for different
/// test patterns, each with an independent decoder-side measurement.
pub(super) fn trial(
    rate: Rate,
    scene: Scene,
    hold_ms: u64,
    modify: fn(&mut Value),
    measure: fn(&Path, bool, u64, [u64; 3], Rate) -> Value,
) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let store = ImageStore::new(&profile);
    let file = root.join("marker.orange-scene");
    store.export_scene(&scene, &file).unwrap();
    let animated = store.import_scene(&file).unwrap();
    assert_eq!(animated, scene);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = crate::pattern::start_local(
        &exe,
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}
        ]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},"session":{"id":ID,"room_id":1,"revision":1,"title":"Motion","actor_key":""},
        "recording":{"directory":root,"canvas":"portrait","segment_seconds":60}}),
        true,
    );
    let before = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|e| e["state"] == "sending"))
    });

    let slot = "a".repeat(32);
    let ack = admin(
        &addr,
        json!({"command":"preload_scene","expected":0,"slot":slot,"gate":0,"scene":animated,"captures":{},"session_id":ID}),
    );
    assert_eq!(ack["preloaded"], slot, "{ack}");
    std::thread::sleep(Duration::from_millis(900));
    let request = json!({"command":"take_scene","expected":0,"preload":slot,"scene":animated,"captures":{},"session_id":ID,
        "transition":{"effect":"dissolve","duration_ms":400}});
    let mut changed = request.clone();
    modify(&mut changed["scene"]["layers"][0]);
    assert!(admin(&addr, changed)["error"].is_string());
    assert_eq!(admin(&addr, request.clone())["accepted"], 1);
    let switched = |version: u64| {
        wait(&addr, |s| s["scene"]["version"] == version)["scene"]["sample_48k"]
            .as_u64()
            .unwrap()
    };
    let first = switched(1) - 19_200;
    std::thread::sleep(Duration::from_millis(hold_ms));
    assert_eq!(admin(&addr, request)["accepted"], 1);
    let back = json!({"command":"take_scene","expected":1,"scene":blank,"session_id":ID,
        "transition":{"effect":"dissolve","duration_ms":400}});
    assert_eq!(admin(&addr, back)["accepted"], 2);
    let exit = switched(2) - 19_200;
    std::thread::sleep(Duration::from_millis(275));
    let second = json!({"command":"take_scene","expected":2,"scene":animated,"session_id":ID});
    assert_eq!(admin(&addr, second)["accepted"], 3);
    let again = switched(3);
    std::thread::sleep(Duration::from_millis(990));
    let done = admin(&addr, json!({"command":"snapshot"}));
    for (prior, after) in before["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .zip(done["destinations"].as_array().unwrap())
    {
        assert_eq!(prior["connection"], after["connection"]);
        assert_eq!(after["state"], "sending");
    }
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let times = [first, exit, again];
    let mut receivers = vec![];
    for (i, child) in sinks.iter_mut().enumerate() {
        wait_exit(child);
        let target = before["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["destination"] == ["wide", "tall"][i])
            .unwrap();
        receivers.push(measure(
            &root.join(format!("out{i}.flv")),
            i == 1,
            target["source_origin_ms"].as_u64().unwrap(),
            times,
            rate,
        ));
    }
    let recording = measure(Path::new(&record.recordings[0].path), true, 0, times, rate);
    json!({"fps":rate.fps(),"preload_hold_ms":900,"changed_key_rejected":true,"take_samples_48k":times,"duplicate_accepted_once":true,
        "round_trip":true,"same_connections":true,"receivers":receivers,"recording":recording})
}

#[test]
#[ignore = "packaged worker with two local receivers and FFmpeg"]
fn keyframes_start_on_take_continue_through_transitions_and_restart_on_reentry() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = trial(
            rate,
            target(),
            2150,
            |layer| layer["motion"]["portrait"]["keys"][0]["opacity"] = 42.into(),
            measure,
        );
        eprintln!("Motion evidence {report}");
    }
}
