use super::{
    pattern::{start_executable, wait_exit},
    *,
};
use orange_program::{
    canvas::Canvas,
    monitor_feed::{Block, VERSION},
    scene::{ImageStore, Input, Scene, media::Clip},
    video::{Encoder, Profile, Rate, Resolution},
};
pub(super) const ID: &str = "bbabcafe100012341234123412340000";
pub(super) fn worker() -> PathBuf {
    std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")))
}
pub(super) fn hardware(choices: &[Encoder]) -> Option<&Encoder> {
    std::env::var("ORANGE_TEST_HARDWARE_ENCODER")
        .ok()
        .map(|id| {
            choices
                .iter()
                .find(|e| e.id == id && e.name.starts_with("硬件 · "))
                .expect("selected hardware encoder missing")
        })
}
fn proof() -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        let out = PathBuf::from(base).join(format!(
            "profiles-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&out).unwrap();
        eprintln!("Profile evidence: {}", out.display());
        out
    })
}
pub(super) fn config(dir: &Path, video: &Profile) -> Value {
    json!({"session":{"id":ID,"room_id":1,"revision":1,"title":"输出参数","actor_key":"scene"},
        "video":video,"recording":{"directory":dir,"canvas":"landscape","segment_seconds":60}})
}
pub(super) fn wait(addr: &str, accept: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(35);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["cue"]["state"], "failed", "{}", s["cue"]);
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        if accept(&s) {
            return s;
        }
        assert!(Instant::now() < end, "{s}");
        std::thread::sleep(Duration::from_millis(35));
    }
}
pub(super) fn finish(process: &mut Process, addr: &str, dir: &Path, profile: &Profile) -> PathBuf {
    assert_eq!(
        admin(addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(process);
    let history = orange_sessions::record(&dir.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert!(
        history
            .events
            .iter()
            .any(|e| e.2 == "video_profile" && e.3 == profile.description())
    );
    assert_eq!(history.recordings.len(), 1);
    assert!(history.recordings[0].complete);
    PathBuf::from(&history.recordings[0].path)
}
fn inspect(path: &Path, canvas: Canvas, profile: &Profile) -> Value {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name,profile,r_frame_rate",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let stream = serde_json::from_slice::<Value>(&out.stdout).unwrap()["streams"][0].clone();
    let (w, h) = profile.resolution.size(canvas);
    assert_eq!(stream["width"], w, "{stream}");
    assert_eq!(stream["height"], h, "{stream}");
    assert_eq!(stream["codec_name"], "h264");
    let v = packets(path, "v");
    let a = packets(path, "a");
    let fps = profile.rate.fps();
    assert!(v.len() > fps as usize && v[0]["flags"].as_str().unwrap().contains('K'));
    for (i, p) in v.iter().enumerate() {
        let ideal = i as f64 / f64::from(fps);
        assert!(
            (seconds(p) - ideal).abs() < 0.0012,
            "frame {i}: {} vs {ideal}",
            seconds(p)
        );
    }
    assert!(
        a.windows(2)
            .all(|pair| (0.020..0.023).contains(&(seconds(&pair[1]) - seconds(&pair[0]))))
    );
    let end_diff = (seconds(v.last().unwrap()) - seconds(a.last().unwrap())).abs();
    assert!(end_diff < 0.100, "{end_diff}");
    let decoded = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=area",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(decoded.len(), 256 * v.len());
    json!({"stream":stream,"frames":v.len(),"audio_packets":a.len(),"last_pts_delta_ms":end_diff*1000.,
        "keyframes":v.iter().filter(|p|p["flags"].as_str().unwrap().contains('K')).count()})
}

#[test]
#[ignore = "one minute at 720p30 with two loopback FFmpeg receivers"]
fn dual_output_minute_checks_sixty_independent_audio_video_events() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = Profile {
        rate: Rate::Fps30,
        ..Default::default()
    };
    let mut cfg = config(root, &profile);
    cfg["test_pattern"] = json!({"tone":true});
    cfg["recording"]["segment_seconds"] = json!(180);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("out{i}")));
    let (mut process, addr) = start_executable(
        &worker(),
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let ready = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|d| d.len() == 2 && d.iter().all(|e| e["state"] == "sending"))
    });
    let now = Instant::now();
    let mut worst = f64::MAX;
    let mut windows = 0;
    let mut previous = None;
    let final_state = loop {
        std::thread::sleep(Duration::from_millis(400));
        let s = admin(&addr, json!({"command":"snapshot"}));
        assert_eq!(s["source"], "publishing");
        for i in 0..2 {
            assert_eq!(
                s["destinations"][i]["connection"],
                ready["destinations"][i]["connection"]
            );
            assert_eq!(s["destinations"][i]["quality"]["skipped_frames"], 0);
        }
        let frame = s["programme"]["frame"].as_u64().unwrap();
        if let Some(fps) = s["programme"]["actual_fps"].as_f64()
            && previous != Some(frame)
        {
            worst = worst.min(fps);
            windows += 1;
            previous = Some(frame);
        }
        if s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > ready["recording"]["duration_ms"].as_u64().unwrap_or(0) + 61600
        {
            break s;
        }
        assert!(now.elapsed() < Duration::from_secs(100), "{s}");
    };
    let file = finish(&mut process, &addr, root, &profile);
    let proof = proof();
    let recording = packets(&file, "v");
    let mut report = json!({"minimum_sampled_fps":worst,"windows":windows,"wall_ms":now.elapsed().as_millis(),
        "last":final_state["programme"],"destinations":final_state["destinations"]});
    if let Some(path) = &proof {
        std::fs::copy(&file, path.join("local.flv")).unwrap();
    }
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let name = ["wide", "tall"][i];
        let file = root.join(format!("out{i}.flv"));
        let canvas = [Canvas::Landscape, Canvas::Portrait][i];
        let data = inspect(&file, canvas, &profile);
        let video = packets(&file, "v");
        let audio = packets(&file, "a");
        let origin = ready["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == name)
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap();
        if i == 0 {
            for (n, p) in video.iter().enumerate() {
                assert_eq!(
                    p["data_hash"],
                    recording[n + ((origin * 30 + 500) / 1000) as usize]["data_hash"]
                );
            }
        }
        let raw = decode(
            &file,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=neighbor",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        let frames = raw.as_chunks::<256>().0;
        let raw = decode(&file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let pcm = raw.as_chunks::<2>().0;
        let mut deltas = vec![];
        for n in 1..frames.len() {
            if frames[n][248] < 180 || frames[n - 1][248] >= 180 {
                continue;
            }
            let point = ((seconds(&video[n]) - seconds(&audio[0])) * 48000.).round() as usize;
            if point < 9600 || point + 9600 > pcm.len() {
                continue;
            }
            let window = &pcm[point - 9600..point + 9600];
            let first = window
                .iter()
                .position(|s| i16::from_le_bytes(*s).unsigned_abs() > 1000)
                .expect("missing calibration tone");
            assert!(
                window[15600..]
                    .iter()
                    .all(|s| i16::from_le_bytes(*s).unsigned_abs() < 500)
            );
            deltas.push((first as f64 - 9600.) / 48.);
            if deltas.len() == 60 {
                break;
            }
        }
        assert_eq!(deltas.len(), 60);
        let mut abs: Vec<_> = deltas.iter().copied().map(f64::abs).collect();
        abs.sort_by(f64::total_cmp);
        let drift = (deltas[0] - deltas[59]).abs();
        assert!(abs[56] <= 100. && drift < 10., "{deltas:?}");
        eprintln!("{name}: {data}, p95 {:.3} ms, drift {drift:.3} ms", abs[56]);
        report[name] = json!({"media":data,"onsets_ms":deltas,"abs_p95_ms":abs[56],"first_last_delta_ms":drift});
        if let Some(out) = &proof {
            std::fs::copy(file, out.join(format!("{name}.flv"))).unwrap();
        }
    }
    if let Some(out) = proof {
        std::fs::write(
            out.join("minute.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "Windows Mandarin TTS and matching release workers, no capture devices"]
fn mixed_speech_thirty_fps_uses_the_same_rundown_and_handoff_clock() {
    let evidence = proof();
    for layer in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let spec = Profile {
            rate: Rate::Fps30,
            resolution: if layer {
                Resolution::P1080
            } else {
                Resolution::P540
            },
            bitrate_kbps: if layer { 4800 } else { 1300 },
            encoder: None,
        };
        let mut cfg = config(dir.path(), &spec);
        cfg["session"]["actor_key"] = "orange-duck".into();
        let asset = orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        };
        let host = json!({"asset":asset,"name":"小橙","rundown":{"show_captions":true,
            "items":[{"kind":"product","title":"本场看点","text":"欢迎来到橙子直播间。今天我们一起看看如何制作一场简单的直播节目。"}]}});
        if layer {
            let mut scene = Scene::new(1, "讲解".into());
            scene.background = [30, 45, 72];
            scene
                .add(Input::Avatar {
                    digest: asset.content_digest().unwrap().into(),
                })
                .unwrap();
            scene
                .add(Input::Text {
                    text: "橙子直播间".into(),
                    rgb: [255, 170, 61],
                    size: 58,
                })
                .unwrap();
            scene.layers[1].landscape.bounds = orange_program::scene::Rect {
                x: 655,
                y: 95,
                w: 300,
                h: 100,
            };
            cfg["scene"] = json!(scene);
            cfg["scene_host"] = host;
        } else {
            cfg["native"] = host;
        }
        let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
        let cursor = |s: &Value| s["rundown"]["cursor_samples"].as_u64().unwrap_or(0);
        let initial = wait(&addr, |s| {
            s["rundown"]["state"] == "playing" && cursor(s) > 76000
        });
        assert!(cursor(&initial).is_multiple_of(1600));
        let handoff = |expected: u32, human: bool| {
            let ack = admin(
                &addr,
                json!({"command":"set_handoff","expected":expected,"human":human,"session_id":ID}),
            );
            assert_eq!(ack["revision"], expected + 1);
            let state = wait(&addr, |s| {
                s["handoff"]["pending"] == false && s["handoff"]["revision"] == expected + 1
            });
            assert!(
                state["handoff"]["sample_48k"]
                    .as_u64()
                    .unwrap()
                    .is_multiple_of(1600)
            );
            state
        };
        let hold = handoff(0, true);
        let held = hold["handoff"]["sample_48k"].as_u64().unwrap();
        let progress = |s: &Value| s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48;
        let still = wait(&addr, |s| progress(s) > held + 45600);
        assert_eq!(cursor(&hold), cursor(&still));
        let back = handoff(1, false);
        let resume = back["handoff"]["sample_48k"].as_u64().unwrap();
        wait(&addr, |s| cursor(s) >= cursor(&hold) + 62400);
        let reply = admin(
            &addr,
            json!({"command":"speak","session_id":ID,"host_revision":2,
            "request_id":"break","text":"现在是临时插播时间，下一段即将开始。"}),
        );
        assert!(reply["generation"].is_number(), "{reply}");
        let speaking = wait(&addr, |s| s["cue"]["state"] == "speaking");
        let inserted = speaking["cue"]["start_sample_48k"].as_u64().unwrap();
        assert!(inserted.is_multiple_of(1600));
        let end = wait(&addr, |s| progress(s) > inserted + 62400);
        let path = finish(&mut process, &addr, dir.path(), &spec);
        let pcm = decode(&path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let peak = |from: u64| {
            pcm[from as usize * 2..][..48000]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                .max()
                .unwrap()
        };
        let peaks = [
            peak(held - 38400),
            peak(held + 9600),
            peak(resume + 7200),
            peak(inserted + 14400),
        ];
        let frames = decode(
            &path,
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
        let subtitle = |sample: u64| {
            let frame = &frames.as_chunks::<57600>().0[sample as usize / 1600];
            // The standalone slate is light and the mixed scene is dark.
            // Count contrast against the margin, not all light pixels.
            let background = frame[150 * 320 + 8];
            frame.as_chunks::<320>().0[140..158]
                .iter()
                .flat_map(|row| &row[36..96])
                .filter(|&&p| p.abs_diff(background) > 70)
                .count()
        };
        let captions = [
            subtitle(held - 19200),
            subtitle(held + 19200),
            subtitle(resume + 19200),
        ];
        let report = json!({"clip":inspect(&path,Canvas::Landscape,&spec),"actual_fps":end["programme"]["actual_fps"],
            "hold":held,"resume":resume,"interruption":inserted,"speech_peaks":peaks,"subtitle_pixels":captions});
        eprintln!("{report}");
        if let Some(out) = &evidence {
            let name = if layer { "scene" } else { "standalone" };
            std::fs::copy(path, out.join(format!("{name}.flv"))).unwrap();
            std::fs::write(out.join(format!("{name}.json")), report.to_string()).unwrap();
        }
        assert!(peaks[0] > 1000 && peaks[1] < 50 && peaks[2] > 1000 && peaks[3] > 1000);
        assert!(captions[0] > 10 && captions[1] < 5 && captions[2] > 10);
    }
}

#[test]
#[ignore = "Windows Media Foundation, FFmpeg and 1080p local playback"]
fn native_full_hd_decoder_and_target_bitrate_change_actual_video_payload() {
    let base = tempfile::tempdir().unwrap();
    let source = base.path().join("motion.mp4");
    assert!(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1920x1080:rate=30:duration=5",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "14",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let evidence = proof();
    let mut rates = vec![];
    for bitrate_kbps in [900, 5400] {
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(&dir.path().join(crate::WORKER_PROFILE));
        let spec = Profile {
            resolution: Resolution::P1080,
            rate: Rate::Fps30,
            bitrate_kbps,
            encoder: None,
        };
        let mut scene = Scene::new(1, "全高清".into());
        scene
            .add(Input::Media {
                clip: Clip::new(store.import_clip(&source).unwrap()),
            })
            .unwrap();
        {
            let mut players = orange_capture::player::Players::default();
            players.sync_profile(&store, &scene, &spec).unwrap();
            players.prepare(Duration::from_secs(10)).unwrap();
            let mut frames = Default::default();
            players.sample_outputs(0, &mut frames, &mut [[0; 1600]; 3], None, 0);
            assert_eq!(frames[&1].dimensions(), (1920, 1080));
        }
        let mut cfg = config(dir.path(), &spec);
        cfg["scene"] = json!(scene);
        let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
        let last = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3200
        });
        assert!(last["scene"]["media"][0]["error"].is_null());
        let file = finish(&mut process, &addr, dir.path(), &spec);
        let report = inspect(&file, Canvas::Landscape, &spec);
        let out = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v",
                "-show_entries",
                "packet=size",
                "-of",
                "csv=p=0",
            ])
            .arg(&file)
            .output()
            .unwrap();
        assert!(out.status.success());
        let sizes: Vec<usize> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|s| s.trim().parse().unwrap())
            .collect();
        let measured = sizes[..90].iter().sum::<usize>() as f64 * 8. / 3000.;
        let result = json!({"target_kbps":bitrate_kbps,"first_three_seconds_kbps":measured,"clip":report,
            "actual_fps":last["programme"]["actual_fps"]});
        eprintln!("{result}");
        rates.push(measured);
        if let Some(out) = &evidence {
            std::fs::copy(file, out.join(format!("{bitrate_kbps}.flv"))).unwrap();
            std::fs::write(out.join(format!("{bitrate_kbps}.json")), result.to_string()).unwrap();
        }
    }
    assert!(rates[1] > rates[0] * 1.5, "{rates:?}");
}

#[test]
#[ignore = "Windows Media Foundation H.264 and independent FFmpeg decoding"]
fn selectable_encoder_produces_native_sizes_and_rejects_missing_selection() {
    let out = Command::new(worker()).arg("--encoders").output().unwrap();
    assert!(out.status.success());
    let choices: Vec<Encoder> = serde_json::from_slice(&out.stdout).unwrap();
    eprintln!("encoders: {}", json!(choices));
    let proof = proof();
    let mut records = vec![];
    for (res, rate, kbps, canvas) in [
        (Resolution::P540, Rate::Fps25, 850, Canvas::Portrait),
        (Resolution::P720, Rate::Fps30, 3600, Canvas::Landscape),
        (Resolution::P1080, Rate::Fps30, 5800, Canvas::Portrait),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile {
            resolution: res,
            rate,
            bitrate_kbps: kbps,
            encoder: hardware(&choices)
                .or_else(|| choices.first())
                .map(|e| e.id.clone()),
        };
        let mut cfg = config(dir.path(), &profile);
        cfg["recording"]["canvas"] = json!(canvas);
        cfg["test_pattern"] = json!({"tone":true});
        let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
        let state = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 2450
        });
        assert_eq!(state["programme"]["profile"], json!(profile));
        let file = finish(&mut process, &addr, dir.path(), &profile);
        let report = json!({"settings":profile,"fps":state["programme"]["actual_fps"],"recording":inspect(&file,canvas,&profile)});
        eprintln!("{report}");
        records.push(report);
        if let Some(path) = &proof {
            std::fs::copy(file, path.join(format!("{}p.flv", res.short_edge()))).unwrap();
        }
    }
    let cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"trial",
        "destinations":[{"id":"a","server":"rtmp://127.0.0.1/live","stream_key":"demo"}],
        "test_pattern":{},"video":{"encoder":"0".repeat(32)}});
    let mut child = Command::new(worker())
        .arg("--preflight")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{}", json!({"preflight":cfg})).unwrap();
    let output = child.wait_with_output().unwrap();
    let report: orange_program::preflight::Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ready() && report.failure().unwrap().contains("编码器"));
    if let Some(path) = proof {
        std::fs::write(
            path.join("profiles.json"),
            serde_json::to_vec_pretty(
                &json!({"encoders":choices,"recordings":records,"unavailable":report}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "local landscape/portrait RTMP receivers, 30 fps MP4 and monitor PCM"]
fn thirty_fps_media_switches_both_outputs_and_keeps_legacy_monitor_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("motion.mp4");
    assert!(
        tool("ffmpeg")
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "nullsrc=s=320x180:r=30:d=8,geq=lum='if(mod(N,2),200,46)':cb=128:cr=128",
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let mut scene = Scene::new(1, "画面".into());
    let mut clip = Clip::new(store.import_clip(&path).unwrap());
    clip.stretch = true;
    clip.repeat = true;
    scene.add(Input::Media { clip }).unwrap();
    let mut music = super::media::generate(&store, root, "wav");
    music.repeat = true;
    scene.add(Input::Media { clip: music }).unwrap();
    let profile = Profile {
        resolution: Resolution::P540,
        rate: Rate::Fps30,
        bitrate_kbps: 1400,
        encoder: None,
    };
    let mut cfg = config(root, &profile);
    cfg["scene"] = json!(scene);
    cfg["mix"] = json!({});
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("net{i}")));
    let (mut process, addr) = start_executable(
        &worker(),
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let live = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|d| d.len() == 2 && d.iter().all(|e| e["state"] == "sending"))
    });
    let (header, mut listen) = super::listening::subscribe(&addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    assert_eq!(header["block_samples"], 1920);
    let mut start = 0u64;
    let mut pictures = 0;
    let mut audio = vec![];
    for i in 0..45 {
        let b = Block::read(&mut listen).unwrap();
        if i == 0 {
            start = b.sample;
        }
        assert_eq!(b.sample, start + i * 1920);
        audio.extend(b.pcm);
        if !b.jpeg.is_empty() {
            assert_eq!(image::load_from_memory(&b.jpeg).unwrap().width(), 320);
            pictures += 1;
        }
    }
    assert!(pictures >= 20);
    for t in (0..audio.len() - 9600).step_by(9600) {
        assert!(super::media::amplitude(&audio, t, 500.) > 3900.);
    }
    drop(listen);
    let mut next = Scene::new(2, "结束画面".into());
    next.background = [28, 178, 92];
    next.add(scene.layers[1].input.clone()).unwrap();
    let mut levels = orange_program::mix::Levels::default();
    levels.routes.recording.programme = false;
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_levels","session_id":ID,"expected":0,"levels":levels})
        )["version"],
        1
    );
    let change = wait(&addr, |s| s["mix"]["applied_version"] == 1)["mix"]["applied_sample"]
        .as_u64()
        .unwrap();
    assert!(change.is_multiple_of(1600));
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":0,"scene":next,
        "transition":{"effect":"fade_black","duration_ms":600}})
        )["accepted"],
        1
    );
    let mid = wait(&addr, |s| {
        s["scene"]["transition"]["elapsed_ms"].as_u64().unwrap_or(0) >= 100
    });
    let at = mid["scene"]["transition"]["start_sample_48k"]
        .as_u64()
        .unwrap();
    let end = wait(&addr, |s| {
        s["scene"]["version"] == 1
            && s["scene"]["media_sample"].as_u64().unwrap_or(0) > at + 96000
            && s["programme"]["audio_encoders"] == 2
    });
    assert_eq!(end["scene"]["sample_48k"], at + 28800);
    let local = finish(&mut process, &addr, root, &profile);
    let proof = proof();
    let mut report = json!({"monitor_blocks":45,"monitor_pictures":pictures,"switch_sample":at,"audio_change":change,
        "programme":end["programme"],"recording":inspect(&local,Canvas::Landscape,&profile)});
    let record = decode(&local, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    assert!(
        record.as_chunks::<2>().0[change as usize + 9600..]
            .iter()
            .all(|p| i16::from_le_bytes(*p).unsigned_abs() < 50)
    );
    if let Some(out) = &proof {
        std::fs::copy(&local, out.join("recording.flv")).unwrap();
    }
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let file = root.join(format!("net{i}.flv"));
        let name = ["wide", "tall"][i];
        let origin = live["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == name)
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap();
        let canvas = [Canvas::Landscape, Canvas::Portrait][i];
        report[name] = inspect(&file, canvas, &profile);
        let raw = decode(
            &file,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=area",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        let frames = raw.as_chunks::<256>().0;
        let offset = (origin * 30 + 500) / 1000;
        let index = (at / 1600 - offset) as usize;
        assert!(index >= 40);
        // Every decoded frame before the transition alternates dark/light.
        // Re-encoding a 25 fps source with 30 fps timestamps would fail here.
        let changes = frames[..index]
            .windows(2)
            .filter(|w| w[0][0].abs_diff(w[1][0]) > 100)
            .count();
        eprintln!("{name}: {changes} changes in {index} frames");
        assert_eq!(changes, index - 1);
        assert!(frames[index + 9][0] < 8);
        assert!(
            frames[index + 18..]
                .iter()
                .all(|f| f[0].abs_diff(frames.last().unwrap()[0]) < 8)
        );
        let sound = decode(&file, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
        let pcm: Vec<_> = sound
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        assert!(super::media::amplitude(&pcm, pcm.len() - 14400, 500.) > 3800.);
        report[name]["motion_frames"] = json!(index);
        report[name]["changes"] = json!(changes);
        if let Some(out) = &proof {
            std::fs::copy(file, out.join(format!("{name}.flv"))).unwrap();
        }
    }
    eprintln!("{report}");
    if let Some(out) = proof {
        std::fs::write(
            out.join("clock.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "packaged Windows worker, synthetic pattern and nonexistent device only"]
fn live_audio_input_changes_preserve_recording_and_guard_monitor() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile::default();
    let mut cfg = config(dir.path(), &profile);
    cfg["test_pattern"] = json!({"tone":true});
    cfg["mix"] = json!({});
    let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
    let before = wait(&addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 1200)
    });
    assert_eq!(before["mix"]["switchable"], true);
    let missing = "orange-nonexistent-endpoint-for-isolated-test";
    let edit = json!({"command":"switch_audio_input","session_id":ID,"expected":0,"input":"system","device":missing});
    let mut stale = edit.clone();
    stale["session_id"] = json!("f".repeat(32));
    assert_eq!(admin(&addr, stale)["error"], "stale session");
    let (header, monitor) = super::listening::subscribe(&addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    assert_eq!(admin(&addr, edit.clone())["error"], "monitor active");
    drop(monitor);
    wait(&addr, |s| s["mix"]["monitor_attached"] == false);
    assert_eq!(admin(&addr, edit.clone())["version"], 1);
    assert_eq!(admin(&addr, edit)["error"], "mix changed");
    let after = wait(&addr, |s| s["mix"]["applied_version"] == 1);
    assert_eq!(after["mix"]["input_change"]["state"], "unavailable");
    assert!(after["mix"]["system"].is_null() && !after.to_string().contains(missing));
    let detach = json!({"command":"switch_audio_input","session_id":ID,"expected":1,"input":"microphone","device":null});
    assert_eq!(admin(&addr, detach)["version"], 2);
    let last = wait(&addr, |s| {
        s["mix"]["applied_version"] == 2
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 3200
    });
    assert_eq!(last["recording"]["run"], before["recording"]["run"]);
    assert_eq!(last["mix"]["input_change"]["state"], "disconnected");
    let recording = finish(&mut process, &addr, dir.path(), &profile);
    let stats = inspect(&recording, Canvas::Landscape, &profile);
    let mut data = vec![];
    orange_sessions::export(&dir.path().join(crate::WORKER_PROFILE), 1, ID, &mut data).unwrap();
    let history = String::from_utf8(data).unwrap();
    assert!(!history.contains(missing));
    assert_eq!(history.matches("audio_input").count(), 2);
    eprintln!("Uninterrupted recording after refused, failed and detached inputs: {stats}");
}
