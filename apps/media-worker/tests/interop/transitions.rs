#[path = "motion.rs"]
mod motion;
#[path = "slides.rs"]
mod slides;
#[path = "ticker.rs"]
mod ticker;
#[path = "zoom.rs"]
mod zoom;
use super::media::amplitude;
use super::pattern::{start_executable, wait_exit};
use super::*;
use orange_program::scene::{
    ImageStore, Input, Scene,
    media::Clip,
    transition::{Effect, Palette, Transition},
};

use orange_program::video::{Profile, Rate};

const ID: &str = "afe815d7e48fa66d7eceb7a88ff471c4";
const COLORS: [[u8; 3]; 2] = [[216, 28, 32], [24, 40, 216]];
const EFFECTS: [Effect; 4] = [
    Effect::Dissolve,
    Effect::FadeBlack,
    Effect::WipeRight,
    Effect::WipeLeft,
];
const NOTES: [f64; 2] = [500., 1000.];
pub(super) fn clip(root: &Path, hz: u32) -> Clip {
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

// Expected colour at the centre of a downscaled cell. Reject cells on a
// moving boundary so compression and scaling cannot masquerade as a stripe.
// This uses continuous geometry, independent of the integer row painter.
fn colour_at(
    effect: Effect,
    point: (f64, f64),
    aspect: f64,
    t: f64,
    old: [u8; 3],
    new: [u8; 3],
) -> Option<([f64; 3], usize)> {
    if t == 0. {
        return Some((old.map(f64::from), 0));
    }
    if t == 1. {
        return Some((new.map(f64::from), 3));
    }
    if let Effect::FadeColor(rgb) = effect {
        let (image, weight) = if t < 0.5 {
            (old, 1. - 2. * t)
        } else {
            (new, 2. * t - 1.)
        };
        return Some((
            std::array::from_fn(|i| {
                weight * f64::from(image[i]) + (1. - weight) * f64::from(rgb[i])
            }),
            if t == 0.5 {
                1
            } else if t > 0.75 {
                3
            } else {
                0
            },
        ));
    }
    let (x, y) = point;
    let p = effect.palette().unwrap();
    let pos = match effect {
        Effect::SweepRight(_) => (x * aspect + y / 4.) / (aspect + 0.25),
        Effect::SweepLeft(_) => ((1. - x) * aspect + y / 4.) / (aspect + 0.25),
        Effect::DiamondOpen(_) => {
            ((2. * x - 1.).abs() * aspect + (2. * y - 1.).abs()) / (aspect + 1.)
        }
        _ => unreachable!(),
    };
    let d = 1.25 * t * t * (3. - 2. * t) - pos;
    if [0., 0.0625, 0.25].iter().any(|z| (d - z).abs() < 0.022) {
        return None;
    }
    let region = if d < 0. {
        0
    } else if d < 0.0625 {
        2
    } else if d < 0.25 {
        1
    } else {
        3
    };
    Some(([old, p.main, p.accent, new][region].map(f64::from), region))
}

fn check_capture(
    path: &Path,
    origin: u64,
    starts: &[(Effect, u64)],
    reference: &[Value],
    portrait: bool,
    rate: Rate,
) -> Value {
    let fps = u64::from(rate.fps());
    let colored = starts.iter().any(|(e, _)| e.palette().is_some());
    let detailed = colored || starts.iter().any(|(e, _)| e.is_slide() || e.is_zoom());
    let origin_frame = (origin * fps + 500) / 1000;
    let steps = fps * 4 / 5;
    let video = packets(path, "v");
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 1. / fps as f64).abs() < 0.001)
    );
    for (i, packet) in video.iter().enumerate() {
        if !reference.is_empty() {
            assert_eq!(
                packet["data_hash"],
                reference[origin_frame as usize + i]["data_hash"]
            );
        }
    }
    let (cols, rows) = if detailed { (160, 96) } else { (64, 32) };
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            &format!("scale={cols}:{rows}:flags=area"),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames: Vec<_> = raw.chunks_exact(cols * rows * 3).collect();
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
    for (n, &(effect, start)) in starts.iter().enumerate() {
        let old = COLORS[n % 2];
        let new = COLORS[1 - n % 2];
        let mut checks = vec![];
        // Sample a grid on each frame independently of the production
        // rasterizer. Ignore cells crossed by a moving edge during scaling.
        let aspect: f64 = if portrait { 9. / 16. } else { 16. / 9. };
        let mut examined = 0;
        let mut max_error = 0.0_f64;
        let mut regions = [0u64; 4];
        let mut errors = Vec::new();
        let mut worst_mean = 0.0_f64;
        for step in 0..=steps {
            let index = ((start * fps + 500) / 1000 - origin_frame + step) as usize;
            let ms = (index as u64 * 1000 + fps / 2) / fps;
            let observed = (seconds(&video[index]) * 1000.).round() as u64;
            assert!(observed.abs_diff(ms) <= u64::from(fps == 30));
            let t = step as f64 / steps as f64;
            let eased = t * t * (3. - 2. * t);
            let mut incoming = 0;
            let mut count = 0;
            let mut frame_error = 0.;
            let step_y = if detailed { 3 } else { 4 };
            let step_x = if detailed { 5 } else { 8 };
            for y in (step_y / 2..rows).step_by(step_y) {
                for x in (step_x / 2..cols).step_by(step_x) {
                    let u = (x as f64 + 0.5) / cols as f64;
                    let v = (y as f64 + 0.5) / rows as f64;
                    let pixel = frames[index].as_chunks::<3>().0[y * cols + x];
                    if detailed {
                        let expected_pixel = if effect.is_slide() {
                            slides::colour_at(effect, u, v, eased, n)
                        } else if effect.is_zoom() {
                            zoom::colour_at(effect, u, v, eased, n)
                        } else {
                            colour_at(effect, (u, v), aspect, t, old, new)
                        };
                        let Some((expected, region)) = expected_pixel else {
                            continue;
                        };
                        for k in 0..3 {
                            let error = (f64::from(pixel[k]) - expected[k]).abs();
                            max_error = max_error.max(error);
                            // Quantisation can affect isolated 4:2:0 samples. Bound the
                            // peak, the distribution and every frame's mean separately.
                            frame_error += error;
                            errors.push(error);
                            assert!(
                                error <= 20.,
                                "{effect:?} frame {index} ({x},{y}) {pixel:?} expected {expected:?}, t={t}"
                            );
                        }
                        count += 1;
                        regions[region] += 1;
                        incoming += usize::from(region == 3);
                        continue;
                    }
                    let radius = ((2. * u - 1.) * aspect).hypot(2. * v - 1.) / aspect.hypot(1.);
                    let edge = match effect {
                        Effect::WipeRight => Some(t - u),
                        Effect::WipeLeft => Some(t + u - 1.),
                        Effect::WipeDown => Some(t - v),
                        Effect::WipeUp => Some(t + v - 1.),
                        Effect::PushRight => Some(eased - u),
                        Effect::PushLeft => Some(eased + u - 1.),
                        Effect::PushDown => Some(eased - v),
                        Effect::PushUp => Some(eased + v - 1.),
                        Effect::SplitOpen => Some(eased - (2. * u - 1.).abs()),
                        Effect::SplitClose => Some(eased + (2. * u - 1.).abs() - 1.),
                        Effect::IrisOpen => Some(eased - radius),
                        Effect::IrisClose => Some(eased + radius - 1.),
                        _ => None,
                    };
                    if edge.is_some_and(|d| d.abs() < 0.052) && step != 0 && step != steps {
                        continue;
                    }
                    let (a, b, c) = match effect {
                        Effect::Dissolve => (1. - t, t, 0.),
                        Effect::FadeBlack | Effect::FadeWhite => {
                            let a = (1. - 2. * t).max(0.);
                            let b = (2. * t - 1.).max(0.);
                            (
                                a,
                                b,
                                if effect == Effect::FadeWhite {
                                    255. * (1. - a - b)
                                } else {
                                    0.
                                },
                            )
                        }
                        _ if edge.unwrap() > 0. => (0., 1., 0.),
                        _ => (1., 0., 0.),
                    };
                    for k in 0..3 {
                        let expected = a * f64::from(old[k]) + b * f64::from(new[k]) + c;
                        let error = (f64::from(pixel[k]) - expected).abs();
                        max_error = max_error.max(error);
                        assert!(
                            error < 12.,
                            "{effect:?} {ms} ms ({x},{y}) {pixel:?} channel {k} expected {expected}"
                        );
                    }
                    count += 1;
                    if b > 0.5 {
                        incoming += 1;
                    }
                }
            }
            assert!(count >= 32);
            if detailed {
                let mean = frame_error / (3 * count) as f64;
                worst_mean = worst_mean.max(mean);
                assert!(
                    count >= 640 && mean <= 4.,
                    "{effect:?} frame={index} {count} points mean={mean}"
                );
            }
            examined += count;
            if step % (steps / 4) == 0 {
                checks.push([incoming, count]);
            }
        }
        let outliers = errors.iter().filter(|&&v| v >= 12.).count();
        let p99 = if detailed {
            assert!(
                outliers * 1000 <= errors.len(),
                "{effect:?} has {outliers} channel errors of 12 or more"
            );
            errors.sort_unstable_by(f64::total_cmp);
            let p99 = errors[errors.len() * 99 / 100];
            assert!(p99 <= 8., "{effect:?} p99={p99}");
            p99
        } else {
            0.
        };
        if effect.is_slide() || effect.is_zoom() {
            assert!(regions[0] > 500 && regions[3] > 500);
        }
        if colored {
            assert!(regions[0] > 500 && regions[1] > 500 && regions[3] > 500);
            if !matches!(effect, Effect::FadeColor(_)) {
                assert!(regions[2] > 100, "{regions:?}");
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
        results.push(json!({"effect":effect,"start_ms":start,"incoming_of_sampled":checks,"grid_checks":examined,"region_checks":regions,"max_error":max_error,"p99":p99,"worst_frame_mean":worst_mean,"channel_errors_at_least_12":outliers,"audio":audio}));
    }
    json!({"origin_ms":origin,"frames":video.len(),"checked":results})
}

#[test]
#[ignore = "requires Windows Media Foundation, FFmpeg and two local receivers"]
fn four_effects_keep_shared_music_and_both_canvases_on_the_recording_clock() {
    exercise(&EFFECTS, Rate::Fps25);
}

#[test]
#[ignore = "packaged worker and two local FFmpeg receivers with synthetic colours and tones"]
fn spatial_transitions_and_white_fade_match_the_rendered_outputs() {
    let added: Vec<_> = Effect::ALL
        .into_iter()
        .filter(|e| {
            *e != Effect::Cut
                && !EFFECTS.contains(e)
                && e.palette().is_none()
                && !e.is_slide()
                && !e.is_zoom()
        })
        .collect();
    assert_eq!(added.len(), 11);
    exercise(&added, Rate::Fps25);
}

#[test]
#[ignore = "packaged worker and two loopback receivers for palette transitions"]
fn palette_transitions_on_two_canvases_preserve_shared_audio_and_recording() {
    let p = Palette {
        main: [23, 150, 89],
        accent: [245, 198, 45],
    };
    let q = Palette {
        main: [117, 27, 143],
        accent: [54, 225, 184],
    };
    let effects = [
        Effect::FadeColor([241, 138, 64]),
        Effect::SweepRight(p),
        Effect::SweepLeft(q),
        Effect::DiamondOpen(p),
    ];
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(&effects, rate);
    }
}

fn exercise(effects: &[Effect], rate: Rate) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bed = clip(root, 310);
    let scenes = [0, 1].map(|index| {
        let mut scene = Scene::new(index as u32 + 1, format!("场景 {}", index + 1));
        scene.background = COLORS[index];
        if effects.iter().any(|e| e.is_slide() || e.is_zoom()) {
            slides::markers(&mut scene, index);
        }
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
        json!({"scene":scenes[0],"video":Profile{rate,..Default::default()},"session":{"id":ID,"room_id":1,"revision":1,"title":"转场","actor_key":""},
        "recording":{"directory":root,"canvas":"portrait","segment_seconds":60}}),
    );
    let before = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|e| e["state"] == "sending"))
    });
    let mut starts = vec![];
    for (n, effect) in effects.iter().copied().enumerate() {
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
        if effect.is_zoom() {
            assert_eq!(mid["scene"]["transition"]["effect"], json!(effect));
        }
        if let Some(mut p) = effect.palette() {
            assert_eq!(mid["scene"]["transition"]["effect"], json!(effect));
            let mut different = request.clone();
            p.main[0] ^= 255;
            different["transition"]["effect"] = json!(effect.with_palette(p));
            assert_eq!(admin(&addr, different)["error"], "scene change pending");
        }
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
        starts.push((effect, start / 48));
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
    assert_eq!(events.len(), effects.len() + 1);
    for (n, effect) in effects.iter().enumerate() {
        assert!(
            events.iter().any(|e| e.contains(&format!(
                "{} ms · {} 800 ms",
                starts[n].1 + 800,
                effect.label()
            ))),
            "{events:?}"
        );
    }
    if effects.iter().any(|e| e.is_zoom()) {
        assert_eq!(journal.lost, 0);
        assert_eq!(journal.recordings.len(), 1);
        assert!(journal.recordings[0].complete);
        assert_eq!(journal.outputs.len(), 2);
        for output in &journal.outputs {
            assert_eq!(output.connections.total, 1);
            assert_eq!(output.retries, 0);
            assert!(output.interruptions.is_empty());
            assert!(
                output
                    .minutes
                    .iter()
                    .all(|m| m.skipped_frames == 0 && m.lagged_packets == 0)
            );
        }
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
    let mut report = json!({"version":env!("CARGO_PKG_VERSION"),"fps":rate.fps(),"events":events,"recording":check_capture(recording,0,&starts,&[],true,rate)});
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
        report[name] = check_capture(
            &file,
            origin,
            &starts,
            if i == 1 { &local } else { &[] },
            i == 1,
            rate,
        );
    }
    if effects.iter().any(|e| e.is_zoom()) {
        eprintln!("Corner zoom evidence {report}");
    } else if effects.iter().any(|e| e.is_slide()) {
        eprintln!("Slide transition evidence {report}");
    } else if effects.iter().any(|e| e.palette().is_some()) {
        eprintln!("Palette transition evidence {report}");
    }
    if let Some(path) = proof {
        std::fs::write(
            path.join("evidence.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}
