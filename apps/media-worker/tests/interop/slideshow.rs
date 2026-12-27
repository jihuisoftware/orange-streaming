//! The oracle uses the three authored colours, independent packet times
//! and accepted command samples. It never calls the player's clock code.
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    scene::{
        ImageStore, Input, Rect, Scene,
        slideshow::{Action, End, Event, Show, Slide},
    },
    video::{Profile, Rate},
};

#[path = "slide_end.rs"]
mod automation;

const COLOURS: [[u8; 3]; 3] = [[212, 45, 38], [29, 210, 64], [33, 55, 226]];

fn gallery(store: &ImageStore, root: &Path) -> Scene {
    let originals = COLOURS
        .iter()
        .enumerate()
        .map(|(i, &[r, g, b])| {
            let file = root.join(format!("private-image-{i}.png"));
            image::RgbaImage::from_pixel(48 + i as u32 * 10, 32, image::Rgba([r, g, b, 255]))
                .save(&file)
                .unwrap();
            file
        })
        .collect::<Vec<_>>();
    let mut s = Scene::new(2, "Slides".into());
    s.background = [0; 3];
    let keys = store.import_images(&originals).unwrap();
    let slides = keys
        .iter()
        .zip([1600, 650, 900])
        .map(|(key, duration_ms)| Slide {
            digest: key.clone(),
            duration_ms,
        })
        .collect();
    s.add(Input::Slideshow {
        show: Show {
            slides,
            end: End::Hide,
            stretch: true,
            start_paused: false,
        },
    })
    .unwrap();
    s.layers[0].landscape.bounds = Rect {
        x: 100,
        y: 180,
        w: 600,
        h: 600,
    };
    s.layers[0].portrait.bounds = Rect {
        x: 300,
        y: 200,
        w: 600,
        h: 600,
    };
    // A hidden layer protects the left fifth of its matching original.
    s.add(Input::Image {
        digest: keys[1].clone(),
        stretch: false,
    })
    .unwrap();
    s.layers[1].landscape.visible = false;
    s.layers[1].portrait.visible = false;
    s.layers[1].masks.push(Rect {
        x: 0,
        y: 0,
        w: 200,
        h: 1000,
    });
    let mut clip = super::media::generate(store, root, "wav");
    clip.repeat = true;
    s.add(Input::Media { clip }).unwrap();
    let file = root.join("gallery.orange-scene");
    store.export_scene(&s, &file).unwrap();
    let restored = store.import_scene(&file).unwrap();
    assert_eq!(restored, s);
    restored
}

fn command(revision: u64, action: Action) -> Value {
    json!({"command":"slideshow","session_id":ID,"edit":{"layer":1,"version":1,"gate":0,"revision":revision,"action":action}})
}
fn edit(addr: &str, rev: u64, action: Action, page: u8, paused: bool) -> u64 {
    let cmd = command(rev, action);
    let reply = admin(addr, cmd.clone());
    assert_eq!(reply["slides_revision"], rev + 1, "{reply}");
    assert_eq!(admin(addr, cmd)["error"], "slideshow changed");
    let view = wait(addr, |s| {
        s["scene"]["slideshows"]["revision"] == rev + 1
            && s["scene"]["slideshows"]["pending"] == false
    });
    let receipt = &view["scene"]["slideshows"]["last"];
    assert_eq!(receipt["page"], page);
    assert_eq!(receipt["paused"], paused);
    assert_eq!(receipt["applied"], true);
    assert_eq!(receipt["action"], json!(action));
    receipt["sample_48k"].as_u64().unwrap()
}

fn measure(file: &Path, portrait: bool, rate: Rate, origin: u64, times: [u64; 8]) -> Value {
    let [start, pause, jump, resume, restart, blue, exit, again] = times;
    let (w, h) = if portrait { (90, 160) } else { (160, 90) };
    let video = packets(file, "v");
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(raw.len(), video.len() * w * h * 3);
    let step = rate.samples() as u64;
    let mut previous = None;
    let mut counts = [0usize; 11];
    let mut worst = 0u8;
    for (packet, frame) in video.iter().zip(raw.chunks_exact(w * h * 3)) {
        let t =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(t, last + step);
        }
        previous = Some(t);
        let (index, phase) = if t < start {
            (None, 0)
        } else if t < start + 19200 {
            (Some(0), 1)
        } else if t < pause {
            (Some(0), 2)
        } else if t < jump {
            (Some(0), 3)
        } else if t < resume {
            (Some(1), 4)
        } else if t < resume + 650 * 48 {
            (Some(1), 5)
        } else if t < resume + 1550 * 48 {
            (Some(2), 6)
        } else if t < restart {
            (None, 7)
        } else if t < blue {
            (Some(0), 8)
        } else if t < exit {
            (Some(2), 9)
        } else if t < again {
            (None, 0)
        } else {
            (Some(0), 10)
        };
        counts[phase] += 1;
        let mut expected = index.map_or([0; 3], |i| COLOURS[i]);
        if phase == 1 {
            expected = expected.map(|v| ((u64::from(v) * (t - start) + 9600) / 19200) as u8);
        }
        let left = if portrait { 35 } else { 15 };
        for (x, colour) in [
            (50, expected),
            (left, if index == Some(1) { [0; 3] } else { expected }),
            (if portrait { 10 } else { 86 }, [0; 3]),
        ] {
            let at = (h / 2 * w + x * w / 100) * 3;
            let rgb = &frame[at..at + 3];
            for (&actual, want) in rgb.iter().zip(colour) {
                let error = actual.abs_diff(want);
                assert!(
                    error < 18,
                    "{t} stage {phase} x{x} portrait={portrait} decoded {rgb:?}, expected {colour:?}"
                );
                worst = worst.max(error);
            }
        }
    }
    assert!(counts.iter().all(|n| *n >= 5), "{counts:?}");
    let audio = packets(file, "a");
    for pair in audio.windows(2) {
        assert!((0.019..0.024).contains(&(seconds(&pair[1]) - seconds(&pair[0]))));
    }
    let pcm = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let first = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let samples = pcm.as_chunks::<2>().0;
    let mut minimum = u16::MAX;
    for block in samples[(pause - first) as usize..(blue - first) as usize]
        .as_chunks::<4800>()
        .0
    {
        let peak = block
            .iter()
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap();
        minimum = minimum.min(peak);
    }
    assert!(
        (600..u16::MAX).contains(&minimum),
        "silent audio while stepping {minimum}"
    );
    json!({"portrait":portrait,"frames":video.len(),"checked":counts,"max_rgb_error":worst,"audio_packets":audio.len(),"min_audio_peak":minimum})
}

fn trial(rate: Rate, studio: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut profile = root.join(crate::WORKER_PROFILE);
    if studio {
        profile.push("SceneStudio");
    }
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let gallery = gallery(&ImageStore::new(&profile), root);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Gallery","actor_key":""},
            "recording":{"directory":root,"canvas":"portrait","container":"mp4","segment_seconds":60}}),
        studio,
    );
    let initial = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
    let mut take = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":gallery,"captures":{},
        "transition":{"effect":"dissolve","duration_ms":400}});
    if studio {
        let slot = "7".repeat(32);
        let preload = json!({"command":"preload_scene","session_id":ID,"expected":0,"scene":gallery,"slot":slot,"gate":0,"captures":{}});
        assert_eq!(admin(&addr, preload)["preloaded"], slot);
        take["preload"] = slot.into();
        hold(1800);
    }
    let reply = admin(&addr, take.clone());
    assert_eq!(reply["accepted"], 1, "{reply}");
    let at = |n: u64| {
        wait(&addr, |s| s["scene"]["version"] == n)["scene"]["sample_48k"]
            .as_u64()
            .unwrap()
    };
    let start = at(1) - 19200;
    let mut stale = command(0, Action::Pause);
    stale["edit"]["gate"] = 1.into();
    assert!(admin(&addr, stale)["error"].is_string());
    assert!(admin(&addr, command(0, Action::Jump { page: 4 }))["error"].is_string());
    hold(300);
    let pause = edit(&addr, 0, Action::Pause, 1, true);
    hold(1100);
    let jump = edit(&addr, 1, Action::Jump { page: 2 }, 2, true);
    assert_eq!(admin(&addr, take)["accepted"], 1);
    hold(780);
    let resume = edit(&addr, 2, Action::Resume, 2, false);
    let finished = wait(&addr, |s| {
        s["scene"]["slideshows"]["items"][0]["hidden"] == true
    });
    assert_eq!(finished["scene"]["media_revision"], 0);
    assert!(finished["scene"]["media"][0]["loops"].as_u64().unwrap() >= 2);
    hold(310);
    let restart = edit(&addr, 3, Action::Restart, 1, false);
    hold(270);
    let blue = edit(&addr, 4, Action::Jump { page: 3 }, 3, false);
    hold(280);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":1,"scene":blank})
        )["accepted"],
        2
    );
    let exit = at(2);
    hold(280);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":2,"scene":gallery})
        )["accepted"],
        3
    );
    let again = at(3);
    assert_eq!(
        admin(&addr, command(0, Action::Pause))["error"],
        "slideshow changed"
    );
    hold(380);
    let done = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(done["scene"]["slideshows"]["revision"], 0);
    assert_eq!(done["scene"]["slideshows"]["items"][0]["page"], 1);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let times = [start, pause, jump, resume, restart, blue, exit, again];
    let mut log = vec![];
    orange_sessions::export(&profile, 1, ID, &mut log).unwrap();
    let export = std::str::from_utf8(&log).unwrap();
    let snapshot = done.to_string();
    assert!(!export.contains("private-image-"));
    for digest in gallery.layers[0].image_digests() {
        assert!(!export.contains(digest) && !snapshot.contains(digest));
    }
    let edits: Vec<_> = export
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .unwrap()
                .get("slideshow")
                .cloned()
        })
        .map(|v| serde_json::from_value::<Event>(v).unwrap())
        .collect();
    assert_eq!(edits.len(), 5);
    for (i, e) in edits.iter().enumerate() {
        assert!(e.applied && e.valid() && e.revision == i as u64 + 1);
        assert_eq!(e.sample_48k, times[i + 1]);
    }
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut receivers = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let destination = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let d = destination(&initial);
        assert_eq!(d["connection"], destination(&done)["connection"]);
        receivers.push(measure(
            &root.join(format!("out{i}.flv")),
            i == 1,
            rate,
            d["source_origin_ms"].as_u64().unwrap(),
            times,
        ));
    }
    let recording = measure(Path::new(&record.recordings[0].path), true, rate, 0, times);
    json!({"fps":rate.fps(),"studio":studio,"samples_48k":times,"same_connections":true,"history_redacted":true,
        "events":edits.len(),"audio_loops":finished["scene"]["media"][0]["loops"],"receivers":receivers,"recording":recording})
}
#[test]
#[ignore = "packaged worker and FFmpeg with two loopback receivers and local MP4"]
fn slideshow_transport_and_automatic_pages_follow_the_scene_clock() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        let report = trial(rate, studio);
        eprintln!("Slideshow evidence {report}");
    }
}
