use super::media::amplitude;
use super::pattern::{start_executable, wait_exit};
use super::*;
use orange_program::scene::{
    ImageStore, Input, Scene,
    media::Clip,
    transition::{Effect, Transition},
};

const ID: &str = "afe815d7e48fa66d7eceb7a88ff471c4";
const COLORS: [[u8; 3]; 2] = [[216, 28, 32], [24, 40, 216]];
const EFFECTS: [Effect; 4] = [
    Effect::Dissolve,
    Effect::FadeBlack,
    Effect::WipeRight,
    Effect::WipeLeft,
];
const NOTES: [f64; 2] = [500., 1000.];
fn clip(root: &Path, hz: u32) -> Clip {
    let file = root.join(format!("{hz}.wav"));
    assert!(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency={hz}:sample_rate=48000:duration=20")
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.repeat = true;
    clip
}
fn wait(addr: &str, accept: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        if accept(&s) {
            return s;
        }
        assert!(Instant::now() < deadline, "{s}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn check_capture(path: &Path, origin: u64, starts: &[u64], reference: &[Value]) -> Value {
    let video = packets(path, "v");
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    for (i, packet) in video.iter().enumerate() {
        if !reference.is_empty() {
            assert_eq!(
                packet["data_hash"],
                reference[origin as usize / 40 + i]["data_hash"]
            );
        }
    }
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=64:32:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<6144>().0;
    assert_eq!(frames.len(), video.len());
    let decoded = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<_> = decoded
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    let first_audio = (seconds(&packets(path, "a")[0]) * 48000.).round() as usize;
    let mut results = Vec::new();
    for (n, &start) in starts.iter().enumerate() {
        let effect = EFFECTS[n];
        let old = COLORS[n % 2];
        let new = COLORS[1 - n % 2];
        let mut checks = vec![];
        // Read the real frame timestamps and compare against independently
        // calculated colours at eight positions on every transition frame.
        for step in 0..=20 {
            let ms = start - origin + step * 40;
            let index = (ms / 40) as usize;
            assert_eq!((seconds(&video[index]) * 1000.).round() as u64, ms);
            let t = step as f64 / 20.;
            let mut row = vec![];
            for x in (4..64).step_by(8) {
                let pos = (x as f64 + 0.5) / 64.;
                if matches!(effect, Effect::WipeLeft | Effect::WipeRight)
                    && (pos - t).abs().min((1. - pos - t).abs()) < 0.03
                {
                    continue;
                }
                let (a, b) = match effect {
                    Effect::Dissolve => (1. - t, t),
                    Effect::FadeBlack => ((1. - 2. * t).max(0.), (2. * t - 1.).max(0.)),
                    Effect::WipeRight if pos < t => (0., 1.),
                    Effect::WipeLeft if pos > 1. - t => (0., 1.),
                    _ => (1., 0.),
                };
                let pixel = frames[index].as_chunks::<3>().0[16 * 64 + x];
                for k in 0..3 {
                    let expected = a * f64::from(old[k]) + b * f64::from(new[k]);
                    assert!(
                        (f64::from(pixel[k]) - expected).abs() < 12.,
                        "{effect:?} {ms} ms, x={x}, got {pixel:?}, channel {k} expected {expected}"
                    );
                }
                if matches!(x, 12 | 52) {
                    row.push(pixel);
                }
            }
            if step % 5 == 0 {
                checks.push(row);
            }
        }
        let mut audio = vec![];
        for delta in [200, 400, 600] {
            let from = ((start - origin + delta - 100) * 48) as usize - first_audio;
            let levels =
                [NOTES[n % 2], NOTES[1 - n % 2], 310.].map(|freq| amplitude(&pcm, from, freq));
            let fraction = delta as f64 / 800.;
            eprintln!("{effect:?} {delta} ms {levels:?}");
            assert!((levels[0] / 4095. - (1. - fraction)).abs() < 0.10);
            assert!((levels[1] / 4095. - fraction).abs() < 0.10);
            assert!((levels[2] / 4095. - 1.).abs() < 0.08);
            audio.push(levels);
        }
        results.push(json!({"effect":effect,"start_ms":start,"pixels":checks,"audio":audio}));
    }
    json!({"origin_ms":origin,"frames":video.len(),"checked":results})
}

#[test]
#[ignore = "requires Windows Media Foundation, FFmpeg and two local receivers"]
fn four_effects_keep_shared_music_and_both_canvases_on_the_recording_clock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bed = clip(root, 310);
    let scenes = [0, 1].map(|index| {
        let mut scene = Scene::new(index as u32 + 1, format!("场景 {}", index + 1));
        scene.background = COLORS[index];
        scene.add(Input::Media { clip: bed.clone() }).unwrap();
        scene
            .add(Input::Media {
                clip: clip(root, NOTES[index] as u32),
            })
            .unwrap();
        scene
    });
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
    let (mut worker, addr) = start_executable(
        &exe,
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}
        ]),
        json!({"scene":scenes[0],"session":{"id":ID,"room_id":1,"revision":1,"title":"转场","actor_key":""},
        "recording":{"directory":root,"canvas":"portrait","segment_seconds":60}}),
    );
    let before = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|e| e["state"] == "sending"))
    });
    let mut starts = vec![];
    for (n, effect) in EFFECTS.into_iter().enumerate() {
        std::thread::sleep(Duration::from_millis(420));
        let tr = Transition {
            effect,
            duration_ms: 800,
        };
        let request = json!({"command":"take_scene","session_id":ID,"scene":scenes[1-n%2],"expected":n,"transition":tr});
        let mut invalid = request.clone();
        invalid["transition"]["duration_ms"] = json!(2010);
        assert!(admin(&addr, invalid)["error"].is_string());
        assert_eq!(admin(&addr, request.clone())["accepted"], n + 1);
        let mid = wait(&addr, |s| {
            s["scene"]["transition"]["elapsed_ms"].as_u64().unwrap_or(0) >= 200
        });
        assert_eq!(mid["scene"]["pending"], true);
        assert_eq!(mid["scene"]["version"], n);
        assert_eq!(admin(&addr, request.clone())["accepted"], n + 1);
        let mut other = request.clone();
        other["transition"]["duration_ms"] = json!(120);
        assert_eq!(admin(&addr, other)["error"], "scene change pending");
        let start = mid["scene"]["transition"]["start_sample_48k"]
            .as_u64()
            .unwrap();
        let done = wait(&addr, |s| s["scene"]["version"] == n + 1);
        assert_eq!(done["scene"]["sample_48k"], start + 38400);
        assert_eq!(done["scene"]["pending"], false);
        let media = &done["scene"]["media"][0];
        assert_eq!(
            media["position"], done["scene"]["media_sample"],
            "shared file restarted"
        );
        assert_eq!(admin(&addr, request)["accepted"], n + 1);
        starts.push(start / 48);
    }
    std::thread::sleep(Duration::from_millis(450));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    let events: Vec<_> = journal
        .events
        .iter()
        .filter(|e| e.2 == "scene_take")
        .map(|e| e.3.clone())
        .collect();
    assert_eq!(events.len(), 5);
    for (n, effect) in EFFECTS.iter().enumerate() {
        assert!(
            events.iter().any(|e| e.contains(&format!(
                "{} ms · {} 800 ms",
                starts[n] + 800,
                effect.label()
            ))),
            "{events:?}"
        );
    }
    let recording = Path::new(&journal.recordings[0].path);
    let local = packets(recording, "v");
    let proof = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        let path = PathBuf::from(base).join(format!(
            "transitions-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&path).unwrap();
        eprintln!("Transition evidence {}", path.display());
        std::fs::copy(recording, path.join("recording.flv")).unwrap();
        path
    });
    let mut report = json!({"events":events,"recording":check_capture(recording,0,&starts,&[])});
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let file = root.join(format!("out{i}.flv"));
        let name = ["wide", "tall"][i];
        let target = before["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == name)
            .unwrap();
        let origin = target["source_origin_ms"].as_u64().unwrap();
        if let Some(path) = &proof {
            std::fs::copy(&file, path.join(format!("{name}.flv"))).unwrap();
        }
        report[name] = check_capture(&file, origin, &starts, if i == 1 { &local } else { &[] });
    }
    if let Some(path) = proof {
        std::fs::write(
            path.join("evidence.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}
