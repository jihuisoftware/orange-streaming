//! Compare three independently routed tones and two distinct live views.
//! The only sink here is a test socket, with no physical audio device.
use super::*;
use base64::Engine;
use orange_program::{
    canvas::Canvas,
    monitor_feed::Tap,
    video::{Profile, Rate},
};

const FULL: [u8; 3] = [220, 44, 32];
const CLEAN: [u8; 3] = [25, 142, 91];

fn command(tap: Tap, canvas: Canvas) -> Value {
    json!({"command":"monitor_feed","token":CONTROL_KEY,"session_id":ID,"canvas":canvas,"tap":tap})
}
fn subscribe(addr: &str, tap: Tap) -> BufReader<TcpStream> {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    writeln!(stream, "{}", command(tap, Canvas::Landscape)).unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let header: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(header["monitor"], VERSION, "{header}");
    assert_eq!(header["tap"], json!(tap));
    assert_eq!(header["session_id"], ID);
    assert_eq!(header["canvas"], "landscape");
    assert!(header["loopback"].is_null());
    reader
}
fn pixel(bytes: &[u8], rgb: [u8; 3]) {
    let image = image::load_from_memory(bytes).unwrap().to_rgb8();
    assert_eq!(image.dimensions(), (320, 180));
    let seen = image.get_pixel(160, 90).0;
    for (a, b) in seen.into_iter().zip(rgb) {
        assert!(a.abs_diff(b) < 9, "{seen:?} expected {rgb:?}");
    }
}

fn listen_window(reader: &mut BufReader<TcpStream>, mask: u8, colour: [u8; 3]) -> Value {
    let mut samples = vec![];
    let mut start = 0;
    let mut pictures = 0;
    for i in 0..15 {
        let frame = Block::read(reader).unwrap();
        if i == 0 {
            start = frame.sample;
        }
        assert_eq!(frame.sample, start + i * 1920);
        samples.extend_from_slice(&frame.pcm);
        if !frame.jpeg.is_empty() {
            pixel(&frame.jpeg, colour);
            pictures += 1;
        }
    }
    assert!(pictures >= 7);
    let levels = spectrum(&samples, 4800);
    verify(levels, mask);
    json!({"first":start,"blocks":15,"pictures":pictures,"bands":levels})
}

fn compare(tap: Tap, canvas: Canvas) -> Value {
    json!({"command":"snapshot","session_id":ID,"canvas":canvas,"preview":true,"compare":tap})
}
fn pair(addr: &str, tap: Tap) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snap = admin(addr, compare(tap, Canvas::Landscape));
        let a = &snap["preview"];
        let b = &snap["recording_preview"];
        if b.is_object() {
            assert_eq!(a["canvas"], b["canvas"]);
            assert_eq!(a["sample_48k"], b["sample_48k"]);
            assert_eq!(a["captured_ms"], b["captured_ms"]);
            assert_eq!(b["tap"], json!(tap));
            for (image, rgb) in [(a, FULL), (b, CLEAN)] {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(image["jpeg"].as_str().unwrap())
                    .unwrap();
                pixel(&bytes, rgb);
            }
            return a["sample_48k"].as_u64().unwrap();
        }
        assert!(Instant::now() < deadline, "no paired picture");
        std::thread::sleep(Duration::from_millis(30));
    }
}
fn ticket(s: &Value) -> Tap {
    assert_eq!(s["monitor_routes"], 1);
    Tap::recording(&s["recording"], Canvas::Landscape).unwrap()
}
fn private_closed(reader: &mut BufReader<TcpStream>) {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Block::read(reader).is_ok() {
        assert!(Instant::now() < deadline);
    }
    assert!(Instant::now() < deadline, "private listener did not close");
}

fn verify_output(path: &Path, mask: u8, colour: [u8; 3], rate: Rate) -> Value {
    let video = packets(path, "v");
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=8:8:flags=area",
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(raw.len(), video.len() * 192);
    for frame in raw.as_chunks::<192>().0 {
        for p in frame.as_chunks::<3>().0 {
            for (&a, b) in p.iter().zip(colour) {
                assert!(a.abs_diff(b) < 8);
            }
        }
    }
    for pair in video.windows(2) {
        assert!(
            ((seconds(&pair[1]) - seconds(&pair[0])) * f64::from(rate.fps()) - 1.).abs() < 0.05
        );
    }
    let samples = audio(path);
    assert!(samples.len() > 14400);
    let levels = spectrum(&samples, 4800);
    verify(levels, mask);
    json!({"frames":video.len(),"bands":levels})
}

#[test]
#[ignore = "local studio and portrait receiver, no physical devices"]
fn monitor_routes_pair_portrait_frames_across_a_cut_and_standby() {
    const BACKUP: [u8; 3] = [33, 71, 205];
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let create = |id, surface, base| {
        let mut scene = Scene::new(id, "Pair".into());
        scene.background = base;
        scene.add(Input::Solid { rgb: surface }).unwrap();
        scene.layers[0].overlay = true;
        scene
    };
    let first = create(1, FULL, CLEAN);
    let second = create(2, CLEAN, FULL);
    let mut backup = Scene::new(3, "Backup".into());
    backup.background = BACKUP;
    let url = format!(
        "rtmp://{}/live",
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    );
    let mut sink = receiver(&format!("{url}/test"), root, "tall");
    let (mut child, addr) = super::super::pattern::start_local(
        &exe(),
        root,
        json!([{"id":"tall","server":url,"stream_key":"test","canvas":"portrait"}]),
        json!({"session":{"id":ID,"room_id":1,"revision":1,"title":"Portrait","actor_key":""},
            "scene":first,"local_backup":backup,"video":{"rate":"fps30","resolution":"p540"},
            "recording":{"canvas":"portrait","clean":true,"directory":root,"segment_seconds":60}}),
        true,
    );
    let started = wait(&addr, |s| {
        s["recording"]["state"] == "recording" && s["destinations"][0]["state"] == "sending"
    });
    let tap = Tap::recording(&started["recording"], Canvas::Portrait).unwrap();
    let inspect = |not_before: u64, public: [u8; 3], private: [u8; 3]| {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let s = admin(&addr, compare(tap, Canvas::Portrait));
            let a = &s["preview"];
            let b = &s["recording_preview"];
            if b.is_object() {
                assert_eq!(a["sample_48k"], b["sample_48k"]);
                assert_eq!(a["captured_ms"], b["captured_ms"]);
                let at = a["sample_48k"].as_u64().unwrap();
                assert!(at >= not_before);
                for (frame, colour) in [(a, public), (b, private)] {
                    let jpeg = base64::engine::general_purpose::STANDARD
                        .decode(frame["jpeg"].as_str().unwrap())
                        .unwrap();
                    let picture = image::load_from_memory(&jpeg).unwrap().to_rgb8();
                    assert_eq!(picture.dimensions(), (180, 320));
                    let seen = picture.get_pixel(90, 160).0;
                    assert!(
                        seen.into_iter()
                            .zip(colour)
                            .all(|(v, w)| v.abs_diff(w) < 10),
                        "{at} {seen:?} {colour:?}"
                    );
                }
                return at;
            }
            assert!(Instant::now() < deadline, "no fresh comparison");
            std::thread::sleep(Duration::from_millis(18));
        }
    };
    let first = inspect(0, FULL, CLEAN);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":0,"scene":second})
        )["accepted"],
        1
    );
    let cut = wait(&addr, |s| s["scene"]["version"] == 1)["scene"]["sample_48k"]
        .as_u64()
        .unwrap();
    let next = inspect(cut, CLEAN, FULL);
    let set = |expected: u64, active: bool| {
        let reply = admin(
            &addr,
            json!({"command":"set_standby","session_id":ID,"expected":expected,"active":active,"scene_version":1}),
        );
        assert_eq!(reply["revision"], expected + 1);
        let state = wait(&addr, |s| {
            s["standby"]["revision"] == expected + 1 && s["standby"]["pending"] == false
        });
        state["standby"]["sample_48k"].as_u64().unwrap()
    };
    let cover = set(0, true);
    let slate = inspect(cover, BACKUP, BACKUP);
    let resume = set(1, false);
    let returned = inspect(resume, CLEAN, FULL);
    assert!(first < next && next < slate && slate < returned);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    wait_exit(&mut sink);
    eprintln!(
        "Monitor portrait evidence {}",
        json!({"fps":30,"pairs":[first,next,slate,returned],"receipts":[cut,cover,resume],"standby_both":true})
    );
}

fn exercise(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (mut scene, _) = setup(root);
    for (i, l) in scene.layers.iter_mut().enumerate() {
        let Input::Media { clip } = &mut l.input else {
            unreachable!()
        };
        clip.sends = Sends {
            stream: i == 0,
            recording: i == 1,
            monitor: i == 2,
        };
    }
    scene.background = CLEAN;
    scene.add(Input::Solid { rgb: FULL }).unwrap();
    scene.layers.last_mut().unwrap().overlay = true;
    let mut cfg = config(root, &scene, Levels::default());
    cfg["recording"]["clean"] = true.into();
    cfg["recording"]["container"] = "mp4".into();
    cfg["video"] = json!(Profile {
        rate,
        ..Default::default()
    });
    let spec = cfg["recording"].clone();
    let server = format!(
        "rtmp://{}/live",
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    );
    let mut sink = receiver(&format!("{server}/test"), root, "stream");
    let (mut child, addr) = start_executable(
        &exe(),
        root,
        json!([{"id":"wide","server":server,"stream_key":"test","canvas":"landscape"}]),
        cfg,
    );
    let initial = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 390
    });
    let record = ticket(&initial);
    assert_eq!(initial["compare_canvas"], "landscape");
    let mut old = compare(record, Canvas::Landscape);
    old["session_id"] = "stale".into();
    assert_eq!(admin(&addr, old)["error"], "stale session");
    let mut old = command(record, Canvas::Landscape);
    old["session_id"] = "stale".into();
    assert_eq!(admin(&addr, old)["error"], "stale session");
    assert!(admin(&addr, command(record, Canvas::Portrait))["error"].is_string());
    let first = pair(&addr, record);
    let default = admin(
        &addr,
        json!({"command":"snapshot","canvas":"landscape","preview":true}),
    );
    assert!(default.get("recording_preview").is_none());
    assert!(
        admin(&addr, compare(record, Canvas::Portrait))
            .get("recording_preview")
            .is_none()
    );
    let (header, mut monitor) = super::super::listening::subscribe(&addr, CONTROL_KEY, ID);
    assert!(header.get("tap").is_none());
    let legacy = listen_window(&mut monitor, 4, FULL);
    let mut public = subscribe(&addr, Tap::Stream);
    assert_eq!(
        admin(&addr, command(record, Canvas::Landscape))["error"],
        "monitor busy"
    );
    drop(monitor);
    let stream = listen_window(&mut public, 1, FULL);
    let mut private = subscribe(&addr, record);
    let local = listen_window(&mut private, 2, CLEAN);
    drop(public);
    let pause = |paused| {
        admin(
            &addr,
            json!({"command":"pause_recording","expected_run":1,"paused":paused,"session_id":ID}),
        )
    };
    assert_eq!(pause(true)["paused"], true);
    private_closed(&mut private);
    wait(&addr, |s| s["recording"]["state"] == "paused");
    assert_eq!(
        admin(&addr, command(record, Canvas::Landscape))["error"],
        "monitor route unavailable"
    );
    assert!(
        admin(&addr, compare(record, Canvas::Landscape))
            .get("recording_preview")
            .is_none()
    );
    assert_eq!(pause(false)["paused"], false);
    let resumed = wait(&addr, |s| s["recording"]["state"] == "recording");
    let replacement = ticket(&resumed);
    assert_ne!(replacement, record);
    assert_eq!(
        admin(&addr, command(record, Canvas::Landscape))["error"],
        "monitor route unavailable"
    );
    let second = pair(&addr, replacement);
    assert!(second > first);
    let mut private = subscribe(&addr, replacement);
    let resumed_window = listen_window(&mut private, 2, CLEAN);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"stop_recording","session_id":ID,"expected_run":1})
        )["stopping_recording"],
        true
    );
    private_closed(&mut private);
    wait(&addr, |s| s["recording"]["can_restart"] == true);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"start_recording","session_id":ID,"expected_run":1,"recording":spec})
        )["started"],
        true
    );
    let current = wait(&addr, |s| {
        s["recording"]["state"] == "recording" && s["recording"]["run"] == 2
    });
    let new = ticket(&current);
    assert_ne!(new, record);
    assert!(
        admin(&addr, compare(record, Canvas::Landscape))
            .get("recording_preview")
            .is_none()
    );
    assert_eq!(
        admin(&addr, command(replacement, Canvas::Landscape))["error"],
        "monitor route unavailable"
    );
    let third = pair(&addr, new);
    let mut restarted = subscribe(&addr, new);
    let again = listen_window(&mut restarted, 2, CLEAN);
    drop(restarted);
    let after = wait(&addr, |s| s["mix"]["monitor_attached"] == false);
    assert_eq!(
        initial["destinations"][0]["connection"],
        after["destinations"][0]["connection"]
    );
    finish(&mut child, &addr, root);
    wait_exit(&mut sink);
    let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 3);
    let recordings = record
        .recordings
        .iter()
        .map(|part| {
            assert!(part.complete);
            verify_output(Path::new(&part.path), 2, CLEAN, rate)
        })
        .collect::<Vec<_>>();
    let network = verify_output(&root.join("stream.flv"), 1, FULL, rate);
    let mut archive = vec![];
    orange_sessions::export(&root.join(crate::WORKER_PROFILE), 1, ID, &mut archive).unwrap();
    let archive = std::str::from_utf8(&archive).unwrap();
    assert!(
        !archive.contains("recording_preview")
            && !archive.contains("monitor_epoch")
            && !archive.contains("jpeg")
    );
    json!({"fps":rate.fps(),"paired_samples":[first,second,third],"legacy":legacy,"stream":stream,"recording":local,
        "resumed":resumed_window,"restarted":again,"network":network,"files":recordings,
        "same_connection":true,"stale_rejected":true,"bounded":true,"private_closed":true,"redacted":true})
}

#[test]
#[ignore = "packaged local worker, FFmpeg, synthetic tones and no audio device"]
fn monitor_taps_follow_the_selected_picture_and_mix_across_recording_boundaries() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let data = exercise(rate);
        eprintln!("Monitor taps evidence {data}");
    }
}
