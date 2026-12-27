//! Exercise a portable keyed MP4 over graphics, on two independent canvases.
//! Generate a deterministic green-screen fixture from the project's original duck.
#[path = "blackout.rs"]
mod blackout;
use super::{
    pattern::{start_executable, wait_exit},
    profiles::{ID, config, finish, wait, worker},
    *,
};
use image::{Rgba, RgbaImage};
use orange_program::{
    canvas::Canvas,
    scene::{
        Compositor, ImageStore, Input, Rect, Scene,
        effects::{Effects, Key},
        media::Clip,
    },
    video::{Profile, Rate},
};
fn footage(file: &Path) {
    let duck = orange_avatar::builtin("orange-duck")
        .unwrap()
        .load()
        .unwrap();
    let mut output = tool("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-video_size",
            "480x480",
            "-framerate",
            "30",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(file)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = output.stdin.take().unwrap();
    for n in 0..90 {
        let pose = orange_avatar::Pose {
            blink: (39..43).contains(&n),
            mouth: [0, 35, 75, 35][n / 6 % 4],
            greeting: (12..36).contains(&n) || (60..72).contains(&n),
            ..Default::default()
        };
        let front = duck.render_layer(pose, 460, 460).unwrap();
        let mut frame = RgbaImage::from_pixel(480, 480, Rgba([16, 232, 30, 255]));
        image::imageops::overlay(&mut frame, front.as_ref(), 10, 10);
        // An asymmetric four-point spark makes mirroring observable after H.264.
        for x in 370u32..446 {
            for y in 40u32..116 {
                if (x.abs_diff(408) as f32).sqrt() + (y.abs_diff(78) as f32).sqrt() < 5.9 {
                    frame.put_pixel(x, y, Rgba([255, 245, 164, 255]));
                }
            }
        }
        input.write_all(frame.as_raw()).unwrap();
    }
    drop(input);
    assert!(output.wait().unwrap().success());
}
fn rect(x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect { x, y, w, h }
}
fn template(root: &Path, store: &ImageStore) -> Scene {
    let mut s = Scene::new(1, "小橘直播间".into());
    let bg = root.join("sky.png");
    let mut image = RgbaImage::from_fn(1000, 1000, |x, y| {
        let (x, y) = (x as f32 / 1000., y as f32 / 1000.);
        let glow = (1. - ((x - 0.88).hypot(y - 0.16)) * 1.15).max(0.);
        let shift = (1. - x - y * 1.4).max(0.);
        let waves = if y > 0.81 + 0.055 * (x * 6.1).sin() {
            8.
        } else {
            0.
        };
        let ring = if ((x - 0.85).hypot(y - 0.12) % 0.16) < 0.0016 {
            10.
        } else {
            0.
        };
        Rgba([
            (15. + shift * 21. + ring) as u8,
            (23. + glow * 45. + waves + ring) as u8,
            (55. + glow * 45. + shift * 40. + waves + ring) as u8,
            255,
        ])
    });
    for i in 0..115 {
        let x = 14 + (i * 389) % 960;
        let y = 13 + (i * 613) % 970;
        image.put_pixel(x, y, Rgba([140, 168, 199, 255]));
    }
    image.save(&bg).unwrap();
    s.add(Input::Image {
        digest: store.import_file(&bg).unwrap(),
        stretch: true,
    })
    .unwrap();
    let wide = rect(500, 100, 450, 800);
    let tall = rect(100, 420, 800, 450);
    let place = |s: &mut Scene, input, wide, tall, fx| {
        s.add(input).unwrap();
        let l = s.layers.last_mut().unwrap();
        l.landscape.bounds = wide;
        l.portrait.bounds = tall;
        l.landscape.effects = fx;
        l.portrait.effects = fx;
    };
    let card = root.join("card.png");
    RgbaImage::from_fn(640, 640, |x, y| {
        let t = y as f32 / 640.;
        let d = (x as f32 - 320.).hypot(y as f32 - 337.);
        let ring = if d < 257. { 22. } else { 0. };
        Rgba([
            (22. + 42. * t + ring) as u8,
            (146. + 46. * t + ring) as u8,
            (171. + 4. * t + ring) as u8,
            255,
        ])
    })
    .save(&card)
    .unwrap();
    let corners = Effects {
        radius: 22,
        ..Default::default()
    };
    place(
        &mut s,
        Input::Image {
            digest: store.import_file(&card).unwrap(),
            stretch: true,
        },
        wide,
        tall,
        corners,
    );
    let file = root.join("duck-green.mp4");
    footage(&file);
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.repeat = true;
    place(
        &mut s,
        Input::Media { clip },
        wide,
        tall,
        Effects {
            key: Some(Key {
                threshold: 6,
                softness: 29,
                despill: 85,
                ..Default::default()
            }),
            border: 9,
            border_rgb: [147, 239, 222],
            ..corners
        },
    );
    s.layers[2].landscape.effects.mirror = true;
    let text = |label: &str, size, rgb| Input::Text {
        text: label.into(),
        size,
        rgb,
    };
    place(
        &mut s,
        Input::Solid {
            rgb: [255, 129, 66],
        },
        rect(74, 277, 14, 62),
        rect(100, 119, 25, 35),
        Effects {
            radius: 50,
            ..Default::default()
        },
    );
    place(
        &mut s,
        text("ORANGE   /   LIVE", 38, [151, 240, 226]),
        rect(103, 260, 320, 94),
        rect(152, 110, 693, 56),
        Default::default(),
    );
    place(
        &mut s,
        text("小橘直播间", 156, [255, 252, 242]),
        rect(68, 352, 395, 214),
        rect(90, 177, 820, 115),
        Default::default(),
    );
    place(
        &mut s,
        text("欢迎光临，一起聊聊吧", 48, [186, 206, 230]),
        rect(75, 560, 390, 105),
        rect(101, 287, 798, 66),
        Default::default(),
    );
    s
}
fn verify(file: &Path, canvas: Canvas) -> Value {
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            "scale=200:200:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<120000>().0;
    let (x, y, w, h) = match canvas {
        Canvas::Landscape => (100, 20, 90, 160),
        Canvas::Portrait => (20, 84, 160, 90),
    };
    let mut samples = vec![];
    for (n, p) in frames.iter().enumerate() {
        let rgb =
            |u: usize, v: usize| p.as_chunks::<3>().0[(y + v * h / 1000) * 200 + x + u * w / 1000];
        let mid = rgb(500, 500);
        let corner = rgb(10, 10);
        let stage = rgb(500, 60);
        assert!(corner[0] < 65 && corner[1] < 110, "{n} corner {corner:?}");
        assert!(
            stage[0] < 100 && stage[1] > 100 && stage[2] > 125,
            "{n} stage {stage:?}"
        );
        let spark = rgb(
            if canvas == Canvas::Landscape {
                150
            } else {
                850
            },
            162,
        );
        assert!(spark[0] > 175 && spark[1] > 170, "{n} marker {spark:?}");
        let green = p
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|c| c[1] > 175 && c[0] < 80 && c[2] < 80)
            .count();
        assert!(green < 5, "{n} leaked screen {green}");
        let orange = p
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|c| c[0] > 190 && c[1] > 100 && c[2] < 120)
            .count();
        assert!(orange > 650, "{n} foreground {orange}");
        samples.push((mid, orange));
    }
    assert!(frames.len() > 115);
    let changes = samples
        .windows(2)
        .filter(|p| p[0].1.abs_diff(p[1].1) > 30)
        .count();
    assert!(changes >= 4, "missing action frames: {changes}");
    let video = packets(file, "v");
    assert!(
        video
            .windows(2)
            .all(|w| (0.032..0.035).contains(&(seconds(&w[1]) - seconds(&w[0]))))
    );
    assert_eq!(video.len(), frames.len());
    json!({"frames":frames.len(),"large_foreground_changes":changes,"duration":seconds(video.last().unwrap())+1./30.})
}
#[test]
#[ignore = "Windows native media playback, system Chinese font, FFmpeg and two local RTMP receivers"]
fn keyed_clip_roundtrips_into_both_outputs_and_local_recording() {
    let source = tempfile::tempdir().unwrap();
    let origin = ImageStore::new(source.path());
    let scene = template(source.path(), &origin);
    let package = source.path().join("OrangeLive.orange-scene");
    origin.export_scene(&scene, &package).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let restored = store.import_scene(&package).unwrap();
    assert_eq!(restored, scene);
    let proof = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        let folder = PathBuf::from(base).join(format!(
            "effects-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        eprintln!("Effects evidence: {}", folder.display());
        std::fs::copy(&package, folder.join("OrangeLive.orange-scene")).unwrap();
        std::fs::copy(
            source.path().join("duck-green.mp4"),
            folder.join("source.mp4"),
        )
        .unwrap();
        folder
    });
    drop(source);
    let mut players = orange_capture::player::Players::default();
    players.sync(&store, &restored).unwrap();
    players.prepare(Duration::from_secs(10)).unwrap();
    let mut frames = Default::default();
    players.sample(0, &mut frames, &mut [0; 1920]);
    assert!(
        frames.contains_key(&3),
        "the very first preview must include the keyed clip"
    );
    eprintln!(
        "silent clip length in samples: {}",
        players.statuses()[0].duration
    );
    let pictures = store.load(&restored).unwrap();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut preview = Compositor::with_pictures(&restored, canvas, true, &pictures).unwrap();
        let [w, h] = preview.size();
        let mut pixels = vec![0; w * h * 4];
        preview.render_frames(0, &mut pixels, &frames);
        let (sx, sy) = if canvas == Canvas::Landscape {
            (181, 41)
        } else {
            (140, 158)
        };
        let star = pixels.as_chunks::<4>().0[sy * w + sx];
        assert!(
            star[0] > 170 && star[1] > 165,
            "{canvas:?} preview marker {star:?}"
        );
        assert!(
            !pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] < 60 && p[1] > 180 && p[2] < 60)
        );
        if let Some(out) = &proof {
            RgbaImage::from_raw(w as u32, h as u32, pixels)
                .unwrap()
                .save(out.join(format!("preview-{}.png", canvas.key())))
                .unwrap();
        }
    }
    drop(players);
    let spec = Profile {
        rate: Rate::Fps30,
        ..Default::default()
    };
    let mut cfg = config(root, &spec);
    cfg["scene"] = json!(restored);
    cfg["recording"]["container"] = "mp4".into();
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
            .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let at = live["scene"]["media_sample"].as_u64().unwrap();
    let mut wrong = scene.clone();
    wrong.layers[2].portrait.effects.radius = 51;
    assert!(
        admin(
            &addr,
            json!({"session_id":ID,"command":"take_scene","expected":0,"scene":wrong})
        )["error"]
            .is_string()
    );
    let last = wait(&addr, |s| {
        s["scene"]["media_sample"].as_u64().unwrap_or_default() > at + 240000
    });
    assert_eq!(last["scene"]["version"], 0);
    assert!(last["scene"]["media"][0]["loops"].as_u64().unwrap() > 0);
    let recording = finish(&mut process, &addr, root, &spec);
    let mut report =
        json!({"fps":last["programme"]["actual_fps"],"loops":last["scene"]["media"][0]["loops"]});
    if let Some(out) = &proof {
        std::fs::copy(&recording, out.join("OrangeLive.mp4")).unwrap();
    }
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let net = root.join(format!("net{i}.flv"));
        let canvas = [Canvas::Landscape, Canvas::Portrait][i];
        if let Some(out) = &proof {
            std::fs::copy(&net, out.join(format!("{}.flv", canvas.key()))).unwrap();
        }
        report[canvas.key()] = verify(&net, canvas);
    }
    report["recording"] = verify(&recording, Canvas::Landscape);
    eprintln!("{report}");
    if let Some(out) = proof {
        std::fs::write(
            out.join("result.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}
