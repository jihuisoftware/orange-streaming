//! A recipient can air a local programme without access to the author's
//! room, speech, layer texts, asset digests, video or subtitle file.
use super::{
    pattern::{start_executable, wait_exit},
    profiles::{ID, config, finish, wait, worker},
    *,
};
use orange_program::{
    scene::{
        Deck, ImageStore, Input,
        blueprint::{Binding, Blueprint, Role},
        media::{Format, MediaFile},
    },
    video::{Profile, Rate},
};

// Reproducible local replacements. The vivid paw and cyan sky are colour
// markers used by the independent decoder. They never enter the layout.
fn local_art(image: &Path, video: &Path) {
    image::RgbaImage::from_fn(192, 192, |x, y| {
        let disk = |a: i32, b: i32, r: i32| (x as i32 - a).pow(2) + (y as i32 - b).pow(2) <= r * r;
        let paw = [
            (44, 87, 15),
            (74, 57, 16),
            (118, 57, 16),
            (148, 87, 15),
            (96, 108, 25),
            (77, 126, 23),
            (115, 126, 23),
        ]
        .iter()
        .any(|&(a, b, r)| disk(a, b, r));
        image::Rgba(if paw {
            [255, 239, 203, 255]
        } else if disk(96, 96, 94) {
            [235, 43, 139, 255]
        } else {
            [0; 4]
        })
    })
    .save(image)
    .unwrap();
    let mut encoder = tool("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgb24",
            "-video_size",
            "320x180",
            "-framerate",
            "30",
            "-i",
            "pipe:0",
            "-f",
            "lavfi",
            "-i",
            "sine=f=700:sample_rate=48000:d=3",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ])
        .arg(video)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = encoder.stdin.take().unwrap();
    for frame in 0..90i32 {
        let boat = 74 + frame;
        let waterline = 112 + (f64::from(frame) * 0.15).sin().round() as i32;
        let sky = image::RgbImage::from_fn(320, 180, |x, y| {
            let (x, y) = (x as i32, y as i32);
            let h = waterline - y;
            let dx = x - boat;
            let colour = if (-8..=0).contains(&h) && dx.abs() < 28 + h {
                [23, 48, 81]
            } else if (0..55).contains(&h) && dx.abs() < 2 {
                [37, 67, 81]
            } else if (4..55).contains(&h) && dx > 1 && dx * 2 < 55 - h {
                [255, 239, 193]
            } else if (4..46).contains(&h) && dx < -1 && -dx * 2 < 46 - h {
                [255, 120, 49]
            } else if y >= 105 {
                let wave = (x + frame / 2 + 19 * (y / 8)) % 64;
                if y % 8 == 0 && wave < 21 {
                    [58, 153, 176]
                } else {
                    [15, 92, 139]
                }
            } else if (x - 248).pow(2) + (y - 49).pow(2) < 26 * 26 {
                [255, 192, 70]
            } else if (x - 66).pow(2) + (y - 32).pow(2) < 14 * 14
                || ((37..94).contains(&x) && (32..40).contains(&y))
            {
                [214, 245, 249]
            } else {
                [40 + y as u8 / 3, 192 + y as u8 / 3, 214 + y as u8 / 3]
            };
            image::Rgb(colour)
        });
        writer.write_all(sky.as_raw()).unwrap();
    }
    drop(writer);
    assert!(encoder.wait().unwrap().success());
}

fn transfer(root: &Path) -> Blueprint {
    let sample = Blueprint::parse(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/StudioSet.orange-layout"
    )))
    .unwrap();
    let mut deck = Deck::default();
    let names = [
        Some("private-1".into()),
        Some("private-2".into()),
        Some("private-3".into()),
    ];
    let values = [
        Some(Binding::Text("private title".into())),
        Some(Binding::Image("a".repeat(64))),
        Some(Binding::Media(MediaFile {
            digest: "b".repeat(64),
            format: Format::Mp4,
        })),
        Some(Binding::Media(MediaFile {
            digest: "c".repeat(64),
            format: Format::Srt,
        })),
        Some(Binding::Presenter("d".repeat(64))),
        Some(Binding::Text("private closing".into())),
    ];
    sample.append(&mut deck, &names, &values).unwrap();
    let selected = &mut deck.scenes[2..];
    if let Input::Media { clip } = &mut selected[1].layers[1].input {
        clip.audio.muted = false;
        clip.trim.start_ms = 9700;
        clip.subtitles.as_mut().unwrap().shift_ms = 3500;
    }
    let path = root.join("demo.orange-layout");
    Blueprint::from_scenes(selected)
        .unwrap()
        .save(&path)
        .unwrap();
    let data = std::fs::read_to_string(&path).unwrap();
    for word in [
        "private", "digest", "aaaaaaa", "bbbbbbb", "ccccccc", "ddddddd", "9700", "3500",
    ] {
        assert!(!data.contains(word));
    }
    Blueprint::open(&path).unwrap()
}

fn observe(file: &Path, origin: u64, take: u64, closing: u64, portrait: bool) -> Value {
    let (w, h) = if portrait { (360, 640) } else { (640, 360) };
    let video = packets(file, "v");
    let data = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(video.len() * w * h * 3, data.len());
    let mut checks = [0; 3];
    let mut captions = 0;
    let mut min_logo = usize::MAX;
    for (packet, image) in video.iter().zip(data.chunks_exact(w * h * 3)) {
        let sample = ((seconds(packet) * 1000. + origin as f64) * 48.).round() as u64;
        if sample.abs_diff(take) < 4800 || sample.abs_diff(closing) < 4800 {
            continue;
        }
        let index = if sample < take {
            0
        } else if sample < closing {
            1
        } else {
            2
        };
        let pixels = image.as_chunks::<3>().0;
        let logo = pixels
            .iter()
            .filter(|p| p[0] > 195 && p[1] < 100 && p[2] > 105 && p[2] < 200)
            .count();
        assert!(logo > 60, "missing local logo at {sample}, {logo} pixels");
        min_logo = min_logo.min(logo);
        let cyan = pixels
            .iter()
            .filter(|p| p[0] < 90 && p[1] > 180 && p[2] > 180)
            .count();
        if index == 1 {
            assert!(cyan > 10_000, "local video missing at {sample}: {cyan}");
            let white = pixels
                .iter()
                .enumerate()
                .filter(|(i, p)| {
                    let y = i / w;
                    let x = i % w;
                    // Count only inside the subtitle band below the sail.
                    // The portrait picture is fitted inside the taller box.
                    let area = if portrait {
                        y > h * 38 / 100 && y < h * 44 / 100
                    } else {
                        y > h * 69 / 100 && y < h * 81 / 100 && x < w * 7 / 10
                    };
                    area && p.iter().all(|v| *v > 170)
                })
                .count();
            // Use half-resolution frames for the small caption strokes.
            // Compare each reading outside a one-frame timestamp margin.
            let at = (sample - take) / 48;
            if at.abs_diff(400) > 40 && at.abs_diff(1600) > 40 {
                assert_eq!(
                    white > 15,
                    (400..1600).contains(&at),
                    "caption at {at} ms, portrait {portrait}, white pixels {white}"
                );
            }
            if white > 15 {
                captions += 1;
            }
        } else {
            assert!(cyan < 20);
        }
        if checks[index] == [17, 24, 16][index]
            && file.extension().is_some_and(|x| x == "flv")
            && let Some(dir) = std::env::var_os("ORANGE_TEST_LAYOUT_FRAMES")
        {
            let path = PathBuf::from(dir).join(format!(
                "{}-{index}.png",
                if portrait { "portrait" } else { "landscape" }
            ));
            assert!(!path.exists());
            image::save_buffer(path, image, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
        }
        checks[index] += 1;
    }
    assert!(
        checks[0] >= 15
            && checks[1] > 40
            && checks[2] >= 15
            && captions >= 10
            && captions < checks[1],
        "{checks:?} {captions}"
    );
    let sound = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let peak = sound
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b).unsigned_abs())
        .max()
        .unwrap();
    assert!(
        peak < 30,
        "unexpected audio from a replacement clip: {peak}"
    );
    json!({"portrait":portrait,"frames":video.len(),"checked":checks,"min_logo_pixels":min_logo,
        "subtitle_frames":captions,"peak":peak})
}

#[test]
#[ignore = "temporary studio data, packaged native workers, FFmpeg and two loopback receivers"]
fn rebind_a_portable_three_scene_set_and_broadcast_both_layouts() {
    let source = tempfile::tempdir().unwrap();
    let layout = transfer(source.path());
    drop(source);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let image = root.join("local-logo.png");
    let video = root.join("local-video.mp4");
    local_art(&image, &video);
    let tone = decode(&video, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(
        tone.as_chunks::<2>()
            .0
            .iter()
            .any(|v| i16::from_le_bytes(*v).unsigned_abs() > 3000)
    );
    let captions = root.join("local.srt");
    std::fs::write(
        &captions,
        "1\n00:00:00,400 --> 00:00:01,600\n今天的海风刚刚好\n",
    )
    .unwrap();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let values = layout
        .roles()
        .iter()
        .enumerate()
        .map(|(i, role)| {
            Some(match role {
                Role::Image => Binding::Image(store.import_file(&image).unwrap()),
                Role::Video => Binding::Media(store.import_clip(&video).unwrap()),
                Role::Subtitles => Binding::Media(store.import_subtitles(&captions).unwrap()),
                Role::Presenter => Binding::Presenter(asset.content_digest().unwrap().into()),
                Role::Text => Binding::Text(
                    match i {
                        6 => "感谢收看",
                        7 => "明天同一时间再见",
                        _ => "橘子陪你看海",
                    }
                    .into(),
                ),
                _ => panic!("unexpected role"),
            })
        })
        .collect::<Vec<_>>();
    let mut deck = Deck::default();
    let names = [Some("A".into()), Some("B".into()), Some("C".into())];
    assert_eq!(layout.append(&mut deck, &names, &values).unwrap(), 3);
    let scenes = &deck.scenes[2..];
    let clip = scenes[1].clips().next().unwrap().1;
    assert!(clip.audio.muted && clip.trim.full() && clip.subtitles.as_ref().unwrap().shift_ms == 0);
    for s in scenes {
        assert!(s.bindings().is_empty() && !s.tone);
    }
    let spec = Profile {
        rate: Rate::Fps30,
        ..Default::default()
    };
    let mut cfg = config(root, &spec);
    cfg["scene"] = json!(scenes[0]);
    cfg["scene_host"] = json!({"asset":asset,"name":"Local"});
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

    let take = |version: u64, index: usize| {
        let ack = admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":version,"scene":scenes[index]}),
        );
        assert_eq!(ack["accepted"], version + 1, "{ack}");
        wait(&addr, |s| s["scene"]["version"] == version + 1)
    };
    std::thread::sleep(Duration::from_millis(970));
    let demo = take(0, 1);
    assert_eq!(demo["scene"]["host_present"], true);
    assert_eq!(demo["scene"]["media"][0]["audio"]["muted"], true);
    std::thread::sleep(Duration::from_millis(2110));
    let closing = take(1, 2);
    std::thread::sleep(Duration::from_millis(990));
    let end = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(end["scene"]["host_present"], false);
    for i in 0..2 {
        assert_eq!(
            live["destinations"][i]["connection"],
            end["destinations"][i]["connection"]
        );
        assert_eq!(end["destinations"][i]["state"], "sending");
    }
    let start = demo["scene"]["sample_48k"].as_u64().unwrap();
    let stop = closing["scene"]["sample_48k"].as_u64().unwrap();
    let local = finish(&mut process, &addr, root, &spec);
    let mut outputs = vec![];
    for (i, child) in sinks.iter_mut().enumerate() {
        wait_exit(child);
        let dest = live["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == ["wide", "tall"][i])
            .unwrap();
        outputs.push(observe(
            &root.join(format!("net{i}.flv")),
            dest["source_origin_ms"].as_u64().unwrap(),
            start,
            stop,
            i == 1,
        ));
    }
    outputs.push(observe(&local, 0, start, stop, false));
    eprintln!(
        "Layout evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"slots":values.len(),
        "source_discarded":true,"private_markers_absent":true,"muted_replacement":true,
        "original_tone_checked":true,"actor_activated":true,"same_connections":true,
        "takes":[start,stop],"outputs":outputs})
    );
}
