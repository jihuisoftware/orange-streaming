#[path = "fades.rs"]
mod fades;
#[path = "subtitles.rs"]
mod subtitles;
use super::pattern::{start_executable, wait_exit};
use super::*;
use orange_program::scene::{ImageStore, Input, Scene, media::Clip};

pub(super) fn generate(store: &ImageStore, dir: &Path, ext: &str) -> Clip {
    let dest = dir.join(format!("场景 测试素材.{ext}"));
    let mut cmd = tool("ffmpeg");
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if ext == "mp4" {
        cmd.args(["-f","lavfi","-i","color=red:s=320x180:r=30:d=3,drawbox=x=0:y=90:w=320:h=90:color=blue:t=fill,drawbox=x=75:y=0:w=160:h=180:color=green:t=fill:enable='gte(t,1)'",
            "-f","lavfi","-i","sine=f=1000:sample_rate=44100:d=3","-pix_fmt","yuv420p","-c:v","libx264","-preset","ultrafast","-c:a","aac"]);
    } else {
        cmd.args(["-f", "lavfi", "-i", "sine=f=500:sample_rate=48000:d=1.2"]);
    }
    assert!(cmd.arg(&dest).status().unwrap().success());
    let key = store.import_clip(&dest).unwrap();
    std::fs::remove_file(dest).unwrap();
    Clip::new(key)
}

#[test]
#[ignore = "requires Windows Media Foundation and FFmpeg"]
fn silent_video_can_be_transferred_and_played_without_an_audio_reader() {
    let dir = tempfile::tempdir().unwrap();
    let source = ImageStore::new(&dir.path().join("source"));
    let receiver = ImageStore::new(&dir.path().join("receiver"));
    let file = dir.path().join("静音.mp4");
    assert!(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=160x90:d=0.5:r=25",
                "-an",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let mut clip = Clip::new(source.import_clip(&file).unwrap());
    clip.hide_at_end = false;
    clip.sends.recording = false;
    clip.sends.stream = false;
    let mut scene = Scene::new(1, "静音片段".into());
    scene.add(Input::Media { clip }).unwrap();
    let bundle = dir.path().join("scene.orange-scene");
    source.export_scene(&scene, &bundle).unwrap();
    let restored = receiver.import_scene(&bundle).unwrap();
    assert_eq!(scene, restored);
    let mut players = orange_capture::player::Players::default();
    players.sync(&receiver, &restored).unwrap();
    let layer = restored.clips().next().unwrap().0;
    assert_eq!(players.prepared_audio(layer), None);
    players.prepare(Duration::from_secs(10)).unwrap();
    assert_eq!(players.prepared_audio(layer), Some(false));
    let mut frames = Default::default();
    for i in 0..30 {
        let mut pcm = [0; 1920];
        players.sample(i * 1920, &mut frames, &mut pcm);
        assert!(pcm.iter().all(|s| *s == 0));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(players.statuses()[0].finished);
    assert!(frames[&1].get_pixel(10, 10)[2] > 200);
}

#[test]
#[ignore = "requires Windows Media Foundation and FFmpeg"]
fn native_decoder_reads_mp4_and_music() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    for ext in ["mp4", "wav", "mp3", "m4a"] {
        let clip = generate(&store, dir.path(), ext);
        let mut scene = Scene::new(1, "测试".into());
        scene.add(Input::Media { clip }).unwrap();
        let mut players = orange_capture::player::Players::default();
        players.sync(&store, &scene).unwrap();
        players
            .prepare(Duration::from_secs(10))
            .unwrap_or_else(|e| panic!("{ext} preflight: {e}"));
        let mut frames = Default::default();
        let mut peak = 0;
        for i in 0..8 {
            let mut pcm = [0; 1920];
            players.sample(i * 1920, &mut frames, &mut pcm);
            peak = peak.max(pcm.iter().map(|s| s.unsigned_abs()).max().unwrap());
            std::thread::sleep(Duration::from_millis(12));
        }
        let state = players.statuses();
        eprintln!("{ext} peak {peak}, {:?}", state[0]);
        assert!(peak > 1500 && state[0].position > 0 && state[0].error.is_none());
        if ext == "mp4" {
            let f = frames.get(&1).expect("video frame");
            assert_eq!(f.dimensions(), (320, 180));
            assert!(f.get_pixel(319, 179)[2] > 190);
            eprintln!(
                "top {:?},bottom {:?}",
                f.get_pixel(40, 30),
                f.get_pixel(40, 150)
            );
            assert!(f.get_pixel(40, 30)[0] > 190);
            assert!(f.get_pixel(40, 150)[2] > 190);
        } else {
            assert!(frames.is_empty());
        }
    }
}

const SESSION: &str = "fa023def000001234567899900001234";
fn wait(addr: &str, check: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        if let Some(items) = s["scene"]["media"].as_array() {
            assert!(items.iter().all(|p| p["error"].is_null()), "{s}");
            if check(&s["scene"]) {
                return s["scene"].clone();
            }
        }
        assert!(Instant::now() < deadline, "timeout {s}");
        std::thread::sleep(Duration::from_millis(45));
    }
}
fn position(s: &Value) -> u64 {
    s["media_sample"].as_u64().unwrap()
}
fn operate(addr: &str, layer: u32, revision: u64, transport: Value) -> Value {
    let command = json!({"command":"media_control","session_id":SESSION,"version":0,"revision":revision,"layer":layer,"transport":transport});
    let ack = admin(addr, command.clone());
    assert_eq!(ack["media_revision"], revision + 1, "{ack}");
    assert_eq!(admin(addr, command)["error"], "media changed");
    wait(addr, |s| {
        s["media_revision"] == revision + 1 && s["media_pending"] == false
    })
}

pub(super) fn amplitude(data: &[i16], start: usize, hz: f64) -> f64 {
    let n = 9600;
    let mut real = 0.;
    let mut imaginary = 0.;
    for (i, &sample) in data[start..start + n].iter().enumerate() {
        let phase = std::f64::consts::TAU * i as f64 * hz / 48000.;
        real += phase.cos() * f64::from(sample);
        imaginary += phase.sin() * f64::from(sample);
    }
    real.hypot(imaginary) * 2. / n as f64
}

#[test]
#[ignore = "requires Windows MF and two independent FFmpeg RTMP receivers"]
fn media_take_reaches_both_canvases_in_sync() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(&dir.path().join(crate::WORKER_PROFILE));
    let mut next = Scene::new(2, "影片".into());
    next.add(Input::Media {
        clip: generate(&store, dir.path(), "mp4"),
    })
    .unwrap();
    let ports: Vec<_> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut sinks: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, server)| receiver(&format!("{server}/test"), dir.path(), &format!("out{i}")))
        .collect();
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = start_executable(
        &exe,
        dir.path(),
        json!([
            {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}
        ]),
        json!({"scene":Scene::new(1,"空背景".into())}),
    );
    let until = Instant::now() + Duration::from_secs(25);
    let outputs = loop {
        let state = admin(&addr, json!({"command":"snapshot"}));
        let targets = state["destinations"].as_array().unwrap();
        if targets.len() == 2 && targets.iter().all(|o| o["state"] == "sending") {
            break targets.clone();
        }
        assert!(Instant::now() < until, "{state}");
        std::thread::sleep(Duration::from_millis(100));
    };
    std::thread::sleep(Duration::from_millis(500));
    let accepted = admin(
        &addr,
        json!({"command":"take_scene","expected":0,"scene":next}),
    );
    assert_eq!(accepted["accepted"], 1, "{accepted}");
    let end = wait(&addr, |s| {
        s["version"] == 1 && s["media"][0]["finished"] == true
    });
    let origin = end["sample_48k"].as_u64().unwrap() / 48;
    let completed = position(&end) / 48;
    assert!((completed - origin).abs_diff(3000) <= 120, "{end}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown"}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let evidence = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|root| {
        let out = PathBuf::from(root).join(format!(
            "clip-take-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&out).unwrap();
        out
    });
    let mut report = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let name = ["wide", "tall"][i];
        let path = dir.path().join(format!("out{i}.flv"));
        let base = outputs.iter().find(|o| o["destination"] == name).unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap();
        let video = packets(&path, "v");
        assert!(
            video
                .windows(2)
                .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
        );
        let rgb = decode(
            &path,
            &[
                "-an",
                "-vf",
                "scale=64:64:flags=neighbor",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        let frames = rgb.as_chunks::<12288>().0;
        assert_eq!(frames.len(), video.len());
        let index = (26 * 64 + 32) * 3;
        let red = frames.iter().position(|f| f[index] > 180).unwrap();
        let green = frames
            .iter()
            .position(|f| f[index + 1] > 85 && f[index] < 60)
            .unwrap();
        let red_ms = base + (seconds(&video[red]) * 1000.).round() as u64;
        let green_ms = base + (seconds(&video[green]) * 1000.).round() as u64;
        assert_eq!(red_ms, origin);
        assert!((green_ms - origin).abs_diff(1000) <= 80);
        assert!(frames.last().unwrap()[index] < 50);
        let audio = decode(&path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let pcm: Vec<_> = audio
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        let start = pcm
            .iter()
            .position(|v| v.unsigned_abs() > 1000)
            .expect("sound missing");
        let sound_ms = (base as f64 + seconds(&packets(&path, "a")[0]) * 1000. + start as f64 / 48.)
            .round() as u64;
        assert!(sound_ms.abs_diff(red_ms) <= 100, "{sound_ms} vs {red_ms}");
        let measurement = json!({"canvas":name,"first_video_ms":red_ms,"first_audio_ms":sound_ms,
            "colour_change_ms":green_ms,"frames":frames.len(),"end_programme_ms":completed});
        eprintln!("{measurement}");
        report.push(measurement);
        if let Some(out) = &evidence {
            std::fs::copy(path, out.join(format!("{name}.flv"))).unwrap();
        }
    }
    if let Some(out) = evidence {
        std::fs::write(
            out.join("report.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        eprintln!("dual canvas evidence {}", out.display());
    }
}

#[test]
#[ignore = "requires Windows Media Foundation and independent FFmpeg decoding"]
fn video_and_looped_music_survive_pause_hide_restart_and_missing_take() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let store = ImageStore::new(&profile);
    let mut scene = Scene::new(1, "媒体播放".into());
    scene
        .add(Input::Media {
            clip: generate(&store, dir.path(), "mp4"),
        })
        .unwrap();
    let mut music = generate(&store, dir.path(), "wav");
    music.repeat = true;
    music.audio.percent = 50;
    scene.add(Input::Media { clip: music }).unwrap();
    let executable = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    eprintln!("media worker {}", executable.display());
    let (mut worker, addr) = start_executable(
        &executable,
        dir.path(),
        json!([]),
        json!({
            "session":{"id":SESSION,"room_id":1,"revision":1,"title":"素材播放","actor_key":"scene"},
            "recording":{"canvas":"landscape","directory":dir.path(),"segment_seconds":60},
            "scene":scene
        }),
    );
    wait(&addr, |s| position(s) >= 28000);
    let paused = operate(&addr, 1, 0, json!({"op":"pause"}));
    assert_eq!(paused["media"][0]["paused"], true);
    let after = wait(&addr, |s| position(s) > position(&paused) + 43000);
    assert_eq!(
        paused["media"][0]["position"],
        after["media"][0]["position"]
    );
    assert!(after["media"][1]["loops"].as_u64().unwrap() >= 1);
    let play = operate(&addr, 1, 1, json!({"op":"play"}));
    wait(&addr, |s| {
        s["media"][0]["position"].as_u64().unwrap() > 76000
    });
    let mut missing = scene.clone();
    if let Input::Media { clip } = &mut missing.layers[0].input {
        clip.file.digest = "0".repeat(64);
    }
    assert!(
        admin(
            &addr,
            json!({"command":"take_scene","expected":0,"session_id":SESSION,"scene":missing})
        )["error"]
            .is_string()
    );
    let end = wait(&addr, |s| s["media"][0]["finished"] == true);
    assert_eq!(end["version"], 0);
    wait(&addr, |s| position(s) > position(&end) + 30000);
    let restart = operate(&addr, 1, 2, json!({"op":"restart"}));
    wait(&addr, |s| {
        s["media"][0]["position"].as_u64().unwrap() > 20000
    });
    let mute = operate(
        &addr,
        2,
        3,
        json!({"op":"volume","fader":{"muted":true,"percent":50}}),
    );
    let final_state = wait(&addr, |s| position(s) > position(&mute) + 40000);
    assert!(final_state["media"][1]["loops"].as_u64().unwrap() >= 3);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":SESSION}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&profile, 1, SESSION).unwrap();
    assert!(journal.recordings[0].complete);
    let path = Path::new(&journal.recordings[0].path);
    let video = packets(path, "v");
    assert!(
        video
            .windows(2)
            .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
    );
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=neighbor",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<768>().0;
    let pixel = |sample: u64| {
        let offset = 3 * (4 * 16 + 8);
        &frames[sample as usize / 1920][offset..offset + 3]
    };
    let paused_pixel = pixel(position(&paused) + 9600);
    let green = pixel(position(&play) + 48000);
    let hidden = pixel(position(&end) + 9600);
    let again = pixel(position(&restart) + 14400);
    eprintln!("video RGB pause {paused_pixel:?} play {green:?} end {hidden:?} restart {again:?}");
    assert!(
        paused_pixel[0] > 180
            && green[1] > 85
            && green[0] < 70
            && hidden[0] < 60
            && hidden[2] < 90
            && again[0] > 180
    );
    let audio = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<i16> = audio
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    let mut readings = vec![];
    for (phase, sample, video_on, music_on) in [
        ("first", 0, true, true),
        ("pause", position(&paused), false, true),
        ("play", position(&play), true, true),
        ("ended", position(&end), false, true),
        ("music muted", position(&mute), true, false),
    ] {
        let from = sample as usize + 9600;
        let voice = amplitude(&pcm, from, 1000.);
        let bgm = amplitude(&pcm, from, 500.);
        eprintln!("{phase}: video {voice:.1} music {bgm:.1}");
        assert!(if video_on { voice > 1900. } else { voice < 90. });
        assert!(if music_on { bgm > 1000. } else { bgm < 90. });
        readings.push(
            json!({"phase":phase,"sample":sample,"video_amplitude":voice,"music_amplitude":bgm}),
        );
    }
    if let Some(root) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
        let out = PathBuf::from(root).join(format!(
            "clips-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&out).unwrap();
        std::fs::copy(path, out.join("recording.flv")).unwrap();
        store
            .export_scene(&scene, &out.join("demo.orange-scene"))
            .unwrap();
        let measurements = json!({"frames":video.len(),"music_loops":final_state["media"][1]["loops"],"readings":readings});
        std::fs::write(
            out.join("report.json"),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
        eprintln!("media evidence {}", out.display());
    }
}
