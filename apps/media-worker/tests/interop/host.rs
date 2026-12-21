use super::pattern::{start_executable, wait_exit};
use super::*;
use base64::Engine;
use orange_avatar::Asset;
use orange_program::scene::{ImageStore, Input, Rect, Scene};

#[path = "handoff.rs"]
mod handoff;

fn executable() -> PathBuf {
    std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")))
}
fn wait(addr: &str, canvas: &str, accept: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(22);
    loop {
        let s = admin(
            addr,
            json!({"command":"snapshot","preview":true,"canvas":canvas}),
        );
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["cue"]["state"], "failed", "{}", s["cue"]);
        if accept(&s) {
            return s;
        }
        assert!(
            Instant::now() < until,
            "scene={} cue={} source={}",
            s["scene"],
            s["cue"],
            s["source"]
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}
fn evidence(name: &str) -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|root| {
        let path = PathBuf::from(root).join(format!(
            "host-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&path).unwrap();
        eprintln!("host evidence: {}", path.display());
        path
    })
}
fn scene_for(asset: &Asset, id: u32) -> Scene {
    let mut scene = Scene::new(id, "形象讲解".into());
    scene.background = [22, 38, 74];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    scene.layers[0].landscape.bounds = Rect {
        x: 400,
        y: 0,
        w: 600,
        h: 1000,
    };
    scene.layers[0].portrait.bounds = Rect {
        x: 0,
        y: 300,
        w: 1000,
        h: 650,
    };
    scene
}
fn jpeg(state: &Value) -> image::RgbImage {
    image::load_from_memory(
        &base64::engine::general_purpose::STANDARD
            .decode(state["preview"]["jpeg"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap()
    .to_rgb8()
}
fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| u32::from(x.abs_diff(y)))
        .sum()
}

#[test]
#[ignore = "requires a built avatar worker beside the media worker"]
fn layered_2d_glb_vrm_over_light_and_dark_scenes() {
    let root = tempfile::tempdir().unwrap();
    let proof = evidence("formats");
    for name in ["orange-duck", "studio-fox", "seed-san"] {
        let asset = Asset::Builtin { id: name.into() };
        let mut scene = scene_for(&asset, 1);
        let (mut worker, addr) = start_executable(
            &executable(),
            root.path(),
            json!([]),
            json!({
                "scene":scene,"scene_host":{"asset":asset,"name":name}
            }),
        );
        for version in [0, 1] {
            if version == 1 {
                scene.background = [237, 217, 191];
                let reply = admin(
                    &addr,
                    json!({"command":"take_scene","expected":0,"scene":scene}),
                );
                assert_eq!(reply["accepted"], 1, "{reply}");
            }
            for canvas in ["landscape", "portrait"] {
                let state = wait(&addr, canvas, |s| {
                    s["scene"]["version"] == version
                        && s["scene"]["renderer_pid"].is_number()
                        && s["preview"]["jpeg"].is_string()
                });
                let image = jpeg(&state);
                let (w, h) = image.dimensions();
                // Two corners inside the actual layer must show the background.
                let (x, y) = if canvas == "landscape" {
                    (w * 44 / 100, h / 20)
                } else {
                    (w / 20, h * 40 / 100)
                };
                let d = distance(image.get_pixel(x, y).0, scene.background);
                let count = image
                    .pixels()
                    .filter(|p| distance(p.0, scene.background) > 75)
                    .count();
                eprintln!("{name} {canvas} v{version}: foreground={count} corner delta={d}");
                assert!(d < 30 && count > 400 && count < 36000);
                if let Some(dir) = &proof {
                    image
                        .save(dir.join(format!("{name}-{canvas}-{version}.png")))
                        .unwrap();
                }
            }
        }
        let mut wrong = scene.clone();
        wrong.layers[0].input = Input::Avatar {
            digest: "0".repeat(64),
        };
        assert!(
            admin(
                &addr,
                json!({"command":"take_scene","expected":1,"scene":wrong})
            )["error"]
                .is_string()
        );
        assert_eq!(
            admin(&addr, json!({"command":"snapshot"}))["scene"]["version"],
            1
        );
        drop(worker.0.stdin.take());
        wait_exit(&mut worker);
    }
}

const ID: &str = "001100112233445566778899aabbccdd";

// Measure the music and everything else separately. Each window contains a
// whole number of periods, so this is insensitive to the AAC encoder delay.
pub(super) fn audio_levels(pcm: &[u8], from: u64, len: usize) -> (f64, f64) {
    assert!(len.is_multiple_of(96));
    let mut sin = 0.;
    let mut cos = 0.;
    let mut power = 0.;
    for (i, pair) in pcm[from as usize * 2..][..2 * len]
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
    {
        let v = f64::from(i16::from_le_bytes(*pair));
        let angle = std::f64::consts::TAU * i as f64 / 96.;
        sin += v * angle.sin();
        cos += v * angle.cos();
        power += v * v;
    }
    let music = 2. * sin.hypot(cos) / len as f64;
    (
        music,
        (power / len as f64 - music * music / 2.).max(0.).sqrt(),
    )
}

// Locate mouth pixels in the unencoded model, independently of the caption
// position. Then measure those pixels in the actual decoded recording.
fn mouth_mask(asset: &Asset, scene: &Scene) -> Vec<usize> {
    use orange_program::{canvas::Canvas, scene::Compositor};
    let actor = asset.read().unwrap().load().unwrap();
    let mut comp = Compositor::prepare(scene, Canvas::Landscape, true).unwrap();
    let [closed, open] = [0, 100].map(|mouth| {
        let mut frames = Default::default();
        let image = actor
            .render_layer(
                orange_avatar::Pose {
                    mouth,
                    ..Default::default()
                },
                640,
                640,
            )
            .unwrap();
        scene.place_host(&mut frames, image);
        let mut out = vec![0; 320 * 180 * 4];
        comp.render_frames(0, &mut out, &frames);
        out
    });
    (0..320 * 180)
        .filter(|i| {
            let p = i * 4;
            distance(
                closed[p..p + 3].try_into().unwrap(),
                open[p..p + 3].try_into().unwrap(),
            ) > 75
        })
        .collect()
}

#[test]
#[ignore = "requires local Mandarin TTS, Windows Media Foundation and matching workers"]
fn mixed_speech_delay_aligns_to_video_and_takeover_drops_the_pending_utterance() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let asset = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let scene = scene_for(&asset, 1);
    let mut levels = orange_program::mix::Levels::default();
    levels.effects.presenter_ms = 537;
    let (mut worker, addr) = start_executable(
        &executable(),
        dir.path(),
        json!([]),
        json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"同步验收","actor_key":"orange-duck"},
            "scene":scene,"scene_host":{"asset":asset,"name":"小橙","rundown":{"show_captions":true}},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},
            "mix":{"levels":levels}
        }),
    );
    let duration = |s: &Value| s["recording"]["duration_ms"].as_u64().unwrap_or(0);
    wait(&addr, "landscape", |s| {
        duration(s) > 400 && s["scene"]["renderer_pid"].is_number()
    });
    let line = "欢迎来到橙子直播间。下面为大家介绍今天的直播节目。";
    let speak = |id: &str| {
        command(
            &addr,
            json!({"command":"speak","request_id":id,"text":line}),
        )
    };
    speak("first");
    let first = wait(&addr, "landscape", |s| s["cue"]["state"] == "speaking");
    let audio_at = first["cue"]["start_sample_48k"].as_u64().unwrap();
    let picture = audio_at - 537 * 48;
    assert!(picture.is_multiple_of(1920));
    wait(&addr, "landscape", |s| duration(s) > audio_at / 48 + 1100);
    command(&addr, json!({"command":"interrupt"}));
    wait(&addr, "landscape", |s| {
        s["cue"]["state"] == "cancelled" && duration(s) > audio_at / 48 + 1580
    });
    // Compare with the same synthesized sentence at zero offset to cancel
    // the voice engine's initial silence and the AAC encoder's priming.
    levels.effects.presenter_ms = 0;
    command(
        &addr,
        json!({"command":"set_levels","expected":0,"levels":levels}),
    );
    wait(&addr, "landscape", |s| s["mix"]["applied_version"] == 1);
    speak("baseline");
    let base =
        wait(&addr, "landscape", |s| s["cue"]["state"] == "speaking")["cue"]["start_sample_48k"]
            .as_u64()
            .unwrap();
    wait(&addr, "landscape", |s| duration(s) > base / 48 + 1100);
    command(&addr, json!({"command":"interrupt"}));
    let silence = wait(&addr, "landscape", |s| {
        s["cue"]["state"] == "cancelled" && duration(s) > base / 48 + 1580
    });
    levels.effects.presenter_ms = 1000;
    command(
        &addr,
        json!({"command":"set_levels","expected":1,"levels":levels}),
    );
    wait(&addr, "landscape", |s| s["mix"]["applied_version"] == 2);
    speak("cancel-before-onset");
    let pending = wait(&addr, "landscape", |s| {
        if s["preview"]["jpeg"].is_null() {
            return false;
        }
        let img = jpeg(s);
        img.enumerate_pixels()
            .filter(|(x, y, p)| *x < 120 && *y > 140 && p[0] > 160)
            .count()
            > 15
    });
    assert!(pending["cue"]["start_sample_48k"].is_null());
    command(
        &addr,
        json!({"command":"set_handoff","expected":0,"human":true}),
    );
    let held = wait(&addr, "landscape", |s| {
        s["handoff"]["pending"] == false && s["handoff"]["human"] == true
    });
    let at = held["handoff"]["sample_48k"].as_u64().unwrap();
    wait(&addr, "landscape", |s| duration(s) > at / 48 + 1400);
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&profile, 1, ID).unwrap();
    let file = Path::new(&journal.recordings[0].path);
    let raw = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<_> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    let onset = pcm.iter().position(|v| v.unsigned_abs() > 800).unwrap();
    let tail = pcm[(duration(&silence) * 48) as usize..]
        .iter()
        .map(|v| v.unsigned_abs())
        .max()
        .unwrap();
    let pixels = decode(
        file,
        &[
            "-an",
            "-vf",
            "scale=320:180:flags=area",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    let frames = pixels.as_chunks::<57600>().0;
    let ink = |f: &[u8; 57600]| {
        f.as_chunks::<320>().0[141..158]
            .iter()
            .flat_map(|row| &row[..120])
            .filter(|&&v| v > 160)
            .count()
    };
    let caption_at = frames.iter().position(|f| ink(f) > 15).unwrap() as u64 * 1920;
    let baseline_onset = pcm[base as usize..]
        .iter()
        .position(|v| v.unsigned_abs() > 800)
        .unwrap();
    let baseline_frame = frames
        .iter()
        .enumerate()
        .skip(base as usize / 1920 - 5)
        .find(|(_, f)| ink(f) > 15)
        .unwrap()
        .0;
    assert_eq!(baseline_frame as u64 * 1920, base);
    let delta = ((onset as i64 - caption_at as i64) - baseline_onset as i64) as f64 / 48.;
    let result = json!({"scheduled_sample":audio_at,"first_caption_sample":caption_at,
        "baseline_frame":baseline_frame,"baseline_lead_in_samples":baseline_onset,"measured_offset_ms":delta,
        "decoded_voice_sample":onset,"takeover":at,"post_interrupt_peak":tail});
    eprintln!("{result}");
    if let Some(root) = evidence("offset") {
        std::fs::copy(file, root.join("offset.flv")).unwrap();
        std::fs::write(root.join("offset.json"), result.to_string()).unwrap();
    }
    assert_eq!(caption_at, picture);
    assert!((delta - 537.).abs() < 5., "measured delay {delta} ms");
    assert!((audio_at..audio_at + 12000).contains(&(onset as u64)));
    assert!(tail < 60);
    assert!(frames[at as usize / 1920..].iter().all(|f| ink(f) < 10));
}

#[test]
#[ignore = "requires offline Mandarin TTS, FFmpeg and the matching Windows workers"]
fn mixed_speech_transition_gates_opening_keeps_shared_host_and_cancels_on_exit() {
    transition_recording("flv");
}

#[test]
#[ignore = "requires offline Mandarin TTS, FFmpeg and the matching Windows workers"]
fn mixed_speech_mp4_records_captioned_host_and_scene_transitions() {
    transition_recording("mp4");
}
fn transition_recording(container: &str) {
    let dir = tempfile::tempdir().unwrap();
    let actor = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let slate = |id: u32, heading: &str, sub: &str, background, host: bool| {
        let mut scene = if host {
            scene_for(&actor, id)
        } else {
            Scene::new(id, heading.into())
        };
        scene.name = heading.into();
        scene.background = background;
        let orange = [255, 137, 66];
        let ivory = [255, 249, 231];
        let label = |text: &str, rgb, size| Input::Text {
            text: text.into(),
            rgb,
            size,
        };
        for (input, x, y, w, h) in [
            (Input::Solid { rgb: orange }, 75, 147, 16, 28),
            (label("ORANGE   STREAMING", ivory, 30), 102, 125, 400, 70),
            (
                label(heading, ivory, 112),
                72,
                326,
                if host { 460 } else { 860 },
                200,
            ),
            (label(sub, orange, 46), 76, 554, 520, 96),
            (Input::Solid { rgb: orange }, 76, 713, 66, 10),
        ] {
            scene.add(input).unwrap();
            scene.layers.last_mut().unwrap().landscape.bounds = Rect { x, y, w, h };
        }
        scene.validate().unwrap();
        scene
    };
    let intro = slate(1, "橙子直播间", "今天的节目即将开始", [23, 30, 57], false);
    let live = slate(2, "欢迎光临", "虚拟讲解员  /  小橙", [36, 49, 80], true);
    let follow = slate(3, "今日看点", "场景切换与现场演示", [15, 64, 68], true);
    let end = slate(4, "现场演示", "接下来由主播讲解", [23, 30, 57], false);
    let (mut worker, addr) = start_executable(
        &executable(),
        dir.path(),
        json!([]),
        json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"节目转场","actor_key":"orange-duck"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60,"container":container},
            "scene":intro,
            "scene_host":{"asset":actor,"name":"小橙","opening":"欢迎来到橙子直播间。我是小橙。今天我们将演示直播中如何切换场景，以及如何把讲解交给现场的主播。","rundown":{"show_captions":true}}
        }),
    );
    let take = |expected: u32, scene: &Scene, effect: &str| {
        let reply = command(
            &addr,
            json!({"command":"take_scene","expected":expected,"scene":scene,
            "transition":{"effect":effect,"duration_ms":600}}),
        );
        assert_eq!(reply["accepted"], expected + 1);
        let during = wait(&addr, "landscape", |s| {
            s["scene"]["transition"]["elapsed_ms"].as_u64().unwrap_or(0) >= 120
        });
        let start = during["scene"]["transition"]["start_sample_48k"]
            .as_u64()
            .unwrap();
        let done = wait(&addr, "landscape", |s| {
            s["scene"]["version"] == expected + 1
        });
        assert_eq!(done["scene"]["sample_48k"], start + 28800);
        (start, during, done)
    };
    wait(&addr, "landscape", |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1000
    });
    let (enter, during, entered) = take(0, &live, "fade_black");
    assert_ne!(during["cue"]["state"], "speaking");
    let speaking = wait(&addr, "landscape", |s| s["cue"]["state"] == "speaking");
    let onset = speaking["cue"]["start_sample_48k"].as_u64().unwrap();
    assert!(onset >= enter + 28800);
    let pid = &entered["scene"]["renderer_pid"];
    assert!(pid.is_number());
    let generation = &speaking["cue"]["generation"];
    std::thread::sleep(Duration::from_millis(1500));
    let (middle, during, changed) = take(1, &follow, "wipe_right");
    for s in [&during, &changed] {
        assert_eq!(&s["scene"]["renderer_pid"], pid);
        assert_eq!(&s["cue"]["generation"], generation);
        assert_eq!(s["cue"]["state"], "speaking");
    }
    std::thread::sleep(Duration::from_millis(1600));
    let (exit, during, exited) = take(2, &end, "dissolve");
    assert_eq!(during["cue"]["state"], "cancelled");
    assert_eq!(exited["cue"]["state"], "cancelled");
    assert!(exited["scene"]["renderer_pid"].is_null());
    std::thread::sleep(Duration::from_millis(1150));
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let record = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    let file = Path::new(&record.recordings[0].path);
    let pcm = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let peak = |t: u64, count: u64| {
        pcm[t as usize * 2..(t + count) as usize * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .max()
            .unwrap()
    };
    let peaks = [
        peak(0, enter + 26880),
        peak(onset, 48000),
        peak(middle, 28800),
        peak(middle + 28800, 72000),
        peak(exit + 9600, 48000),
    ];
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            "scale=320:180:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<172800>().0;
    let gold = |sample: u64| {
        frames[sample as usize / 1920]
            .as_chunks::<3>()
            .0
            .chunks(320)
            .flat_map(|row| &row[185..])
            .filter(|p| p[0] > 180 && p[1] > 110 && p[2] < 110)
            .count()
    };
    let counts = [
        gold(enter),
        gold(enter + 28800),
        gold(middle + 28800),
        gold(exit + 28800),
    ];
    let result = json!({"start":enter,"speech":onset,"change":middle,"exit":exit,"peaks":peaks,"actor":counts,"frames":frames.len()});
    eprintln!("{result}");
    if let Some(root) = evidence(if container == "mp4" {
        "native-mp4"
    } else {
        "handoff"
    }) {
        assert_eq!(file.extension().unwrap(), container);
        std::fs::copy(file, root.join(format!("host.{container}"))).unwrap();
        std::fs::write(root.join("check.json"), result.to_string()).unwrap();
        for (name, sample) in [
            ("intro", enter),
            ("welcome", onset + 19200),
            ("second", middle + 48000),
            ("end", exit + 38400),
        ] {
            image::RgbImage::from_raw(320, 180, frames[sample as usize / 1920].to_vec())
                .unwrap()
                .save(root.join(format!("{name}.png")))
                .unwrap();
        }
    }
    assert!(peaks[0] < 100 && peaks[1..4].iter().all(|&p| p > 1500) && peaks[4] < 100);
    assert!(counts[0] < 10 && counts[1] > 500 && counts[2] > 500 && counts[3] < 10);
    assert!(frames[enter as usize / 1920 + 8].iter().all(|&v| v < 10));
}

#[test]
#[ignore = "requires Windows Chinese voice, FFmpeg, Media Foundation and the avatar worker"]
fn mixed_speech_live_faders_and_ducking_in_aac() {
    use orange_program::mix::Levels;
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let asset = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = scene_for(&asset, 1);
    let mut clip = super::media::generate(&ImageStore::new(&profile), dir.path(), "wav");
    clip.repeat = true;
    clip.audio.percent = 70;
    scene.add(Input::Media { clip }).unwrap();
    let mut levels = Levels {
        duck_background: true,
        ..Default::default()
    };
    levels.presenter.percent = 50;
    let (mut worker, addr) = start_executable(
        &executable(),
        dir.path(),
        json!([]),
        json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"场景调音","actor_key":"orange-duck"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},
            "scene":scene,"scene_host":{"asset":asset,"name":"卡通鸭"},"mix":{"levels":levels}
        }),
    );
    let sample = |s: &Value| s["scene"]["media_sample"].as_u64().unwrap_or(0);
    let at = |t| wait(&addr, "landscape", |s| sample(s) > t);
    let apply = |expected: u64, levels: Levels| {
        let reply = command(
            &addr,
            json!({"command":"set_levels","expected":expected,"levels":levels}),
        );
        assert_eq!(reply["version"], expected + 1);
        let s = wait(&addr, "landscape", |s| {
            s["mix"]["applied_version"] == expected + 1
        });
        let t = s["mix"]["applied_sample"].as_u64().unwrap();
        assert!(t.is_multiple_of(1920));
        t
    };
    let before = at(38400);
    assert!(before["scene"]["renderer_pid"].is_number());
    let speak = |id: &str| {
        command(
            &addr,
            json!({"command":"speak","request_id":id,"text":"欢迎来到橙子直播工作台。现在我正在和背景音乐一起介绍今天的新品。稍后将由真人主播继续讲解。"}),
        );
        let s = wait(&addr, "landscape", |s| s["cue"]["state"] == "speaking");
        s["cue"]["start_sample_48k"].as_u64().unwrap()
    };
    let start = speak("duck");
    let reduced = wait(&addr, "landscape", |s| {
        sample(s) > start + 48000
            && s["mix"]["meter"]["reduction_percent"] == 75
            && s["mix"]["meter"]["presenter"].as_u64().unwrap_or(0) > 1500
    });
    assert_eq!(reduced["cue"]["state"], "speaking");
    levels.presenter.muted = true;
    let muted = apply(0, levels);
    let recovered = at(muted + 62400);
    assert_eq!(recovered["cue"]["state"], "speaking");
    assert_eq!(recovered["mix"]["meter"]["reduction_percent"], 0);
    command(&addr, json!({"command":"interrupt"}));
    levels.programme.muted = true;
    levels.presenter.muted = false;
    levels.presenter.percent = 100;
    levels.duck_background = false;
    let voice_only = apply(1, levels);
    let second = speak("solo");
    at(second + 57600);
    levels.mute_all = true;
    let silent = apply(2, levels);
    at(silent + 33600);
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&profile, 1, ID).unwrap();
    let path = Path::new(&journal.recordings[0].path);
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let base = audio_levels(&pcm, 9600, 19200);
    let dip = audio_levels(&pcm, start + 14400, 28800);
    let back = audio_levels(&pcm, muted + 38400, 19200);
    let solo = audio_levels(&pcm, second + 14400, 28800);
    let stopped = audio_levels(&pcm, silent + 9600, 19200);
    let result = json!({"base":base,"ducked":dip,"restored":back,"voice_only":solo,"mute_all":stopped,
        "start":start,"mute_role":muted,"mute_music":voice_only,"restart":second,"silence":silent});
    eprintln!("{result}");
    if let Some(root) = evidence("ducking") {
        std::fs::copy(path, root.join("levels.flv")).unwrap();
        std::fs::write(root.join("levels.json"), result.to_string()).unwrap();
    }
    assert!(base.0 > 2500. && base.1 < 80.);
    assert!((0.16..0.34).contains(&(dip.0 / base.0)));
    assert!((0.95..1.05).contains(&(back.0 / base.0)) && back.1 < 80.);
    assert!(solo.0 < 300. && solo.1 > 1000.);
    assert!((0.43..0.57).contains(&(dip.1 / solo.1)));
    assert!(stopped.0 < 10. && stopped.1 < 10.);
}

#[test]
#[ignore = "requires Windows Chinese voice, FFmpeg, Media Foundation and the avatar worker"]
fn mixed_speech_stops_on_interrupt_and_cut_while_music_continues() {
    let proof = evidence("speech");
    for name in ["orange-duck", "copper-fox", "seed-san"] {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join(crate::WORKER_PROFILE);
        let asset = Asset::Builtin { id: name.into() };
        let mut scene = scene_for(&asset, 1);
        let mask = mouth_mask(&asset, &scene);
        assert!(!mask.is_empty(), "{name}");
        let mut music = super::media::generate(&ImageStore::new(&profile), dir.path(), "wav");
        music.repeat = true;
        music.audio.percent = 35;
        scene
            .add(Input::Media {
                clip: music.clone(),
            })
            .unwrap();
        let mut plain = Scene::new(2, "无人场景".into());
        plain.add(Input::Media { clip: music }).unwrap();
        let (mut worker, addr) = start_executable(
            &executable(),
            dir.path(),
            json!([]),
            json!({
                "session":{"id":ID,"room_id":1,"revision":1,"title":"混播验收","actor_key":name},
                "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},
                "scene":scene,"scene_host":{"asset":asset,"name":name,"rundown":{"show_captions":true}}
            }),
        );
        let sample = |s: &Value| s["scene"]["media_sample"].as_u64().unwrap_or(0);
        wait(&addr, "landscape", |s| {
            s["scene"]["renderer_pid"].is_number()
                && sample(s) > 24000
                && s["recording"]["state"] == "recording"
        });
        let speak = |id: &str| {
            command(
                &addr,
                json!({"command":"speak","request_id":id,"text":"欢迎来到橙子直播工作台。现在我正在和背景音乐一起介绍今天的新品。稍后将由真人主播继续讲解。"}),
            );
            wait(&addr, "landscape", |s| {
                s["cue"]["state"] == "speaking"
                    && sample(s) >= s["cue"]["start_sample_48k"].as_u64().unwrap() + 72000
            })
        };
        let talking = speak("first");
        let start = talking["cue"]["start_sample_48k"].as_u64().unwrap();
        let interrupt = sample(&talking);
        command(&addr, json!({"command":"interrupt"}));
        wait(&addr, "landscape", |s| {
            s["cue"]["state"] == "cancelled" && sample(s) > interrupt + 48000
        });
        let again = speak("second");
        command(
            &addr,
            json!({"command":"take_scene","expected":0,"scene":plain}),
        );
        let cut = wait(&addr, "landscape", |s| {
            s["scene"]["version"] == 1
                && s["cue"]["state"] == "cancelled"
                && s["scene"]["renderer_pid"].is_null()
        });
        let after = sample(&cut);
        assert!(after >= sample(&again));
        wait(&addr, "landscape", |s| sample(s) > after + 48000);
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut worker);
        let journal = orange_sessions::record(&profile, 1, ID).unwrap();
        let path = Path::new(&journal.recordings[0].path);
        let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let levels = [
            start,
            interrupt + 16800,
            sample(&again) - 48000,
            after + 16800,
        ]
        .map(|t| audio_levels(&pcm, t, 24000));
        let raw = decode(
            path,
            &[
                "-an",
                "-vf",
                "scale=320:180:flags=area",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        let frames = raw.as_chunks::<172800>().0;
        let motion = |frame: usize| {
            mask.iter()
                .map(|&i| {
                    let rgb = |f: usize| frames[f][3 * i..3 * i + 3].try_into().unwrap();
                    distance(rgb(5), rgb(frame))
                })
                .sum::<u32>() as f64
                / mask.len() as f64
        };
        let max_motion = |a: u64, b: u64| {
            (a as usize / 1920..b as usize / 1920)
                .map(motion)
                .fold(0f64, f64::max)
        };
        let speaking = max_motion(start, interrupt);
        let stopped = max_motion(interrupt + 16800, interrupt + 40800);
        let results = json!({"levels":levels,"start":start,"interrupt":interrupt,"cut":after,
            "pixels":mask.len(),"speaking":speaking,"stopped":stopped,"frames":frames.len()});
        eprintln!("{name} {results}");
        if let Some(root) = &proof {
            std::fs::copy(path, root.join(format!("{name}.flv"))).unwrap();
            std::fs::write(root.join(format!("{name}.json")), results.to_string()).unwrap();
        }
        assert!(levels.iter().all(|(music, _)| *music > 850.));
        assert!(levels[0].1 > 250. && levels[2].1 > 250.);
        assert!(levels[1].1 < 80. && levels[3].1 < 80.);
        assert!(speaking > stopped + 15., "{name}");
    }
}

fn command(addr: &str, mut cmd: Value) -> Value {
    cmd["session_id"] = json!(ID);
    let result = admin(addr, cmd);
    assert!(result["error"].is_null(), "{result}");
    result
}

#[cfg(windows)]
#[test]
#[ignore = "requires FFmpeg, Windows Media Foundation and a matching avatar worker"]
fn renderer_loss_only_removes_the_actor_while_video_and_music_continue() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(&dir.path().join(crate::WORKER_PROFILE));
    let exe = executable();
    let asset = Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = scene_for(&asset, 2);
    let mut clip = super::media::generate(&store, dir.path(), "mp4");
    clip.repeat = true;
    scene.add(Input::Media { clip }).unwrap();
    scene.layers.swap(0, 1);
    let (mut worker, addr) = start_executable(
        &exe,
        dir.path(),
        json!([]),
        json!({
            "session":{"id":ID,"room_id":1,"revision":1,"title":"混合节目","actor_key":"orange-duck"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},
            "scene":Scene::new(1,"等待出场".into()),"scene_host":{"asset":asset,"name":"鸭子"}
        }),
    );
    wait(&addr, "landscape", |s| {
        s["scene"]["version"] == 0 && s["recording"]["state"] == "recording"
    });
    assert!(
        admin(
            &addr,
            json!({"command":"speak","session_id":ID,"request_id":"early","text":"不应播报"})
        )["error"]
            .is_string()
    );
    command(
        &addr,
        json!({"command":"take_scene","expected":0,"scene":scene}),
    );
    let before = wait(&addr, "landscape", |s| {
        s["scene"]["version"] == 1
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["media"][0]["position"].as_u64().unwrap_or(0) > 32000
    });
    let pid = before["scene"]["renderer_pid"].as_u64().unwrap();
    let sample = |s: &Value| s["scene"]["media_sample"].as_u64().unwrap();
    let start = sample(&before);
    stop_test_renderer(pid as u32, &exe.with_file_name("orange-avatar-worker.exe"));
    let gap = wait(&addr, "landscape", |s| {
        s["scene"]["renderer_pid"].is_null() && sample(s) > start + 9600
    });
    let back = wait(&addr, "landscape", |s| {
        s["scene"]["renderer_pid"]
            .as_u64()
            .is_some_and(|p| p != pid)
    });
    let last = wait(&addr, "landscape", |s| sample(s) > sample(&back) + 24000);
    assert_eq!(last["scene"]["version"], 1);
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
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
            "scale=160:90:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<43200>().0;
    let proof = evidence("recovery");
    if let Some(root) = &proof {
        std::fs::copy(path, root.join("recovery.flv")).unwrap();
    }
    let mut counts = vec![];
    for at in [start, sample(&gap), sample(&back) + 9600] {
        let frame = &frames[at as usize / 1920];
        let gold = frame
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p[0] > 180 && p[1] > 110 && p[2] < 110)
            .count();
        counts.push(gold);
        eprintln!(
            "sample={at}, frame={} gold={gold}, corners {:?} {:?}",
            at / 1920,
            &frame[..3],
            &frame[frame.len() - 3..]
        );
        if let Some(root) = &proof {
            image::RgbImage::from_raw(160, 90, frame.to_vec())
                .unwrap()
                .save(root.join(format!("{at}.png")))
                .unwrap();
        }
        assert!(
            frame[0] > 170 && frame[frame.len() - 1] > 170,
            "underlying video is absent"
        );
    }
    assert!(
        counts[0] > 100 && counts[1] < 15 && counts[2] > 100,
        "{counts:?}"
    );
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let first = 2 * sample(&gap) as usize;
    let peak = pcm[first..first + 9600]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 2000);
    eprintln!(
        "actor foreground {counts:?}, background sound peak {peak}, {} video frames",
        video.len()
    );
    if let Some(root) = proof {
        std::fs::write(
            root.join("recovery.json"),
            json!({"foreground":counts,"gap_peak":peak,"before":start,
            "missing":sample(&gap),"back":sample(&back),"frames":video.len()})
            .to_string(),
        )
        .unwrap();
    }
}
