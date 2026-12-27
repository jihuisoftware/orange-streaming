//! Recovery of the private colour from a single decoded frame fails the test.
//! Only generated colour patches are used. The original is also checked to
//! ensure that the exclusion was actually necessary.
use super::*;
use orange_program::{
    preflight::Status,
    scene::{
        effects::Rotation,
        transition::{Effect, Transition},
    },
};

fn red(p: &[u8; 3]) -> bool {
    p[0] > 160 && p[1] < 90 && p[2] < 90
}
fn original(root: &Path) -> Scene {
    let path = root.join("private-marker.mp4");
    let signal = "color=c=0x00ff00:s=320x180:r=30:d=1.2,drawbox=x=50:y=36:w=60:h=48:color=red:t=fill,drawbox=x=194:y=98:w=80:h=48:color=cyan:t=fill,drawbox=x=194:y=98:w=80:h=48:color=white:t=fill:enable='lt(t,0.5)'";
    assert!(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                signal,
                "-an",
                "-c:v",
                "libx264",
                "-crf",
                "12",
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
    let first = decode(
        &path,
        &["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo"],
    );
    assert!(first.as_chunks::<3>().0.iter().filter(|p| red(p)).count() > 2500);
    let store = ImageStore::new(root);
    let mut clip = Clip::new(store.import_clip(&path).unwrap());
    clip.repeat = true;
    clip.stretch = true;
    let mut source = Scene::new(1, "private-folder".into());
    source.background = [20, 45, 126];
    for i in 0..2 {
        source.add(Input::Media { clip: clip.clone() }).unwrap();
        let layer = source.layers.last_mut().unwrap();
        layer.landscape.visible = i == 0;
        layer.portrait.visible = i == 1;
        for layout in [&mut layer.landscape, &mut layer.portrait] {
            layout.effects = Effects {
                key: Some(Key::default()),
                brightness: 18,
                ..Default::default()
            };
        }
        layer.portrait.effects.rotation = Rotation::Right;
        layer.portrait.effects.mirror = true;
        layer.portrait.effects.flip = true;
        layer.portrait.crop = rect(100, 100, 850, 850);
    }
    // Only the landscape copy owns the rectangle. The portrait copy has
    // to protect the same original even after rotation, flip and crop.
    source.layers[0].masks.push(rect(130, 160, 250, 340));
    source
}

fn measure(file: &Path, portrait: bool, rate: Rate) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let packets = packets(file, "v");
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
    assert_eq!(data.len(), packets.len() * w * h * 3);
    let mut positions = [0usize; 2];
    let mut white = 0;
    let mut cyan = 0;
    let mut peak_red = 0;
    for frame in data.chunks_exact(w * h * 3) {
        let image = frame.as_chunks::<3>().0;
        peak_red = peak_red.max(image.iter().filter(|p| red(p)).count());
        let count = |test: fn(&[u8; 3]) -> bool| image.iter().filter(|p| test(p)).count();
        if count(|p| p.iter().all(|v| *v > 210)) > 800 {
            white += 1;
        }
        if count(|p| p[0] < 120 && p[1] > 185 && p[2] > 185) > 800 {
            cyan += 1;
        }
        let centres = if portrait {
            [(48, 261), (48, 59)]
        } else {
            [(80, 59), (240, 59)]
        };
        for (i, (x, y)) in centres.into_iter().enumerate() {
            if (y - 5..y + 5)
                .all(|row| (x - 5..x + 5).all(|col| image[row * w + col].iter().all(|v| *v < 24)))
            {
                positions[i] += 1;
            }
        }
    }
    assert_eq!(peak_red, 0, "a frame exposed the excluded patch");
    assert!(
        positions.iter().all(|n| *n >= rate.fps() as usize),
        "{positions:?}"
    );
    assert!(white >= 15 && cyan >= 15, "{white} {cyan}");
    assert!(packets.windows(2).all(|w| {
        ((seconds(&w[1]) - seconds(&w[0])) * 1000. - 1000. / rate.fps() as f64).abs() <= 1.1
    }));
    json!({"portrait":portrait,"frames":packets.len(),"max_red_pixels":peak_red,
        "verified_black_before_after":positions,"public_white_frames":white,"public_cyan_frames":cyan})
}

fn exercise(rate: Rate) -> Value {
    let source = tempfile::tempdir().unwrap();
    let scene = original(source.path());
    let path = source.path().join("marker.orange-scene");
    ImageStore::new(source.path())
        .export_scene(&scene, &path)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let restored = store.import_scene(&path).unwrap();
    assert_eq!(restored, scene);
    drop(source);
    let spec = Profile {
        rate,
        ..Default::default()
    };
    let mut cfg = config(root, &spec);
    cfg["scene"] = json!(restored);
    cfg["recording"]["container"] = "mp4".into();
    let mut check = cfg.clone();
    check.as_object_mut().unwrap().extend(
        json!({"listen":"127.0.0.1:0","control_listen":"127.0.0.1:0",
        "control_token":CONTROL_KEY,"app":"live","stream_key":"private-ingest","destinations":[]})
        .as_object()
        .unwrap()
        .clone(),
    );
    let report = crate::preflight::probe(root, &check);
    assert!(
        report.ready()
            && report
                .checks
                .iter()
                .any(|c| c.label == "局部遮挡" && c.status == Status::Warning),
        "{report:?}"
    );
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
    let mut next = scene.clone();
    next.id = 2;
    next.layers[0].landscape.effects.mirror = true;
    next.layers[1].portrait.effects.flip = false;
    let request = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":next,
        "transition":Transition{effect:Effect::Dissolve,duration_ms:400}});
    let mut bad = request.clone();
    bad["scene"]["layers"][0]["masks"][0]["w"] = 999.into();
    assert!(admin(&addr, bad)["error"].is_string());
    let before = wait(&addr, |s| {
        s["scene"]["media_sample"].as_u64().unwrap_or_default() > at + 80_000
    });
    assert_eq!(before["scene"]["version"], 0);
    assert_eq!(admin(&addr, request)["accepted"], 1);
    let done = wait(&addr, |s| s["scene"]["version"] == 1);
    let switched = done["scene"]["sample_48k"].as_u64().unwrap();
    let end = wait(&addr, |s| {
        s["scene"]["media_sample"].as_u64().unwrap_or_default() > switched + 80_000
    });
    for i in 0..2 {
        assert_eq!(
            live["destinations"][i]["connection"],
            end["destinations"][i]["connection"]
        );
        assert_eq!(end["destinations"][i]["state"], "sending");
    }
    let local = finish(&mut process, &addr, root, &spec);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        outputs.push(measure(&root.join(format!("net{i}.flv")), i == 1, rate));
    }
    outputs.push(measure(&local, false, rate));
    json!({"fps":rate.fps(),"original_marker_present":true,"round_trip":true,"preflight_warning":true,
        "invalid_take_rejected":true,"same_connections":true,"outputs":outputs})
}

#[test]
#[ignore = "local synthetic H.264 source, encoders, two FFmpeg receivers and recording"]
fn shared_exclusions_survive_crop_rotation_and_a_live_dissolve() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = exercise(rate);
        eprintln!("Mask evidence {report}");
    }
}
