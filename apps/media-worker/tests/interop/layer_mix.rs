//! Check each encoded frame against the authored colours and the worker's
//! accepted sample times, independently of the production compositor.
use super::{
    clean::{compare, raw_video},
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    canvas::Canvas,
    scene::{ImageStore, Input, Rect, Scene, live_layers::Event},
    video::{Profile, Rate, Resolution},
};

#[path = "layer_mix/placement.rs"]
mod placement;
#[path = "presenter_levels.rs"]
mod presenter_levels;

const BLUE: [u8; 3] = [18, 37, 108];
const RED: [u8; 3] = [216, 45, 38];
const GREEN: [u8; 3] = [39, 198, 84];
const GOLD: [u8; 3] = [210, 160, 18];
const NEXT: [u8; 3] = [62, 32, 59];

fn scenes(store: &ImageStore, root: &Path) -> [Scene; 2] {
    let mut first = Scene::new(1, "Private".into());
    first.background = BLUE;
    let path = root.join("private-mix-image.png");
    let [r, g, b] = RED;
    image::RgbaImage::from_pixel(96, 96, image::Rgba([r, g, b, 255]))
        .save(&path)
        .unwrap();
    first
        .add(Input::Image {
            digest: store.import_file(&path).unwrap(),
            stretch: true,
        })
        .unwrap();
    first.add(Input::Solid { rgb: GREEN }).unwrap();
    first.add(Input::Solid { rgb: GOLD }).unwrap();
    let mut clip = super::media::generate(store, root, "wav");
    clip.repeat = true;
    first.add(Input::Media { clip: clip.clone() }).unwrap();
    for (l, (x, y, w, h)) in
        first
            .layers
            .iter_mut()
            .zip([(0, 0, 500, 1000), (500, 0, 500, 1000), (420, 20, 160, 140)])
    {
        l.landscape.bounds = Rect { x, y, w, h };
        l.portrait = l.landscape;
    }
    first.layers[0].masks.push(Rect {
        x: 0,
        y: 0,
        w: 250,
        h: 1000,
    });
    first.layers[0].portrait.opacity = 80;
    first.layers[1].overlay = true;
    first.layers[2].locked = true;
    let mut next = Scene::new(2, "Other".into());
    next.background = NEXT;
    next.add(Input::Media { clip }).unwrap();
    [first, next]
}

fn command(revision: u64, fade_ms: u16, changes: Value) -> Value {
    json!({"command":"layer_mix","session_id":ID,"edit":{
        "version":0,"gate":0,"revision":revision,"fade_ms":fade_ms,"changes":changes}})
}
fn send(addr: &str, rev: u64, ms: u16, changes: Value) -> Event {
    let cmd = command(rev, ms, changes.clone());
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["layer_mix_revision"], rev + 1, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "layer mix changed");
    let s = wait(addr, |s| {
        s["scene"]["layer_mix"]["revision"] == rev + 1
            && s["scene"]["layer_mix"]["pending"] == false
    });
    let event: Event = serde_json::from_value(s["scene"]["layer_mix"]["last"].clone()).unwrap();
    assert!(event.valid() && event.applied);
    assert_eq!(event.revision, rev + 1);
    assert_eq!(event.fade_ms, ms);
    assert_eq!(json!(event.changes), changes);
    assert_eq!(s["scene"]["media_revision"], 0);
    event
}

fn ramp(a: f64, b: f64, start: u64, duration: u64, t: u64) -> f64 {
    a + (b - a) * (t.saturating_sub(start) as f64 / duration as f64).min(1.)
}

fn blend(a: [u8; 3], b: [u8; 3], amount: f64) -> [u8; 3] {
    std::array::from_fn(|i| {
        (f64::from(a[i]) * (1. - amount) + f64::from(b[i]) * amount).round() as u8
    })
}

fn check(path: &Path, origin: u64, rate: Rate, tall: bool, clean: bool, times: [u64; 7]) -> Value {
    let [first, second, cut, restore, transition, _, again] = times;
    let (video, raw) = raw_video(path);
    let step = rate.samples() as u64;
    let mut last = None;
    let mut counts = [0; 8];
    let mut worst = 0;
    for (packet, frame) in video.iter().zip(raw.as_chunks::<48000>().0) {
        let t =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(prev) = last {
            assert_eq!(t, prev + step);
        }
        last = Some(t);
        counts[times.partition_point(|at| *at <= t)] += 1;
        let (left, right) = if t >= again {
            (1., 1.)
        } else if t >= cut {
            let (a, b) = if tall { (1., 0.8) } else { (0., 1.) };
            (
                ramp(a, 1., restore, 28800, t),
                ramp(b, 1., restore, 28800, t),
            )
        } else {
            let a = ramp(1., if tall { 0.5 } else { 0. }, first, 38400, t.min(second));
            (
                ramp(a, if tall { 0. } else { 1. }, second, 24960, t),
                ramp(1., if tall { 0. } else { 0.5 }, first, 38400, t),
            )
        };
        let left = left * if tall { 0.8 } else { 1. };
        let fade = if t >= again {
            0.
        } else {
            ramp(0., 1., transition, 19200, t)
        };
        for (point, colour) in [
            ((40, 50), blend(BLUE, RED, left)),
            (
                (120, 50),
                blend(BLUE, GREEN, if clean { 0. } else { right }),
            ),
            ((8, 50), blend(BLUE, [0; 3], left)),
            ((80, 8), GOLD),
        ] {
            worst = worst.max(compare(frame, point, blend(colour, NEXT, fade), t));
        }
    }
    assert!(counts.iter().all(|n| *n >= 3), "{counts:?}");
    let audio = packets(path, "a");
    for w in audio.windows(2) {
        assert!((0.019..0.024).contains(&(seconds(&w[1]) - seconds(&w[0]))));
    }
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let start = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let minimum = pcm.as_chunks::<2>().0[(first - start) as usize..(transition - start) as usize]
        .as_chunks::<4800>()
        .0
        .iter()
        .map(|block| {
            block
                .iter()
                .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                .max()
                .unwrap()
        })
        .min()
        .unwrap();
    assert!(minimum > 600, "silent audio {minimum}");
    json!({"portrait":tall,"clean":clean,"frames":video.len(),"phases":counts,"max_rgb_error":worst,"audio_packets":audio.len(),"min_audio_peak":minimum})
}

struct Setup {
    child: Process,
    sinks: [Process; 2],
    dir: tempfile::TempDir,
    addr: String,
    profile: PathBuf,
    first: Scene,
    next: Scene,
    initial: Value,
}
fn setup(rate: Rate, studio: bool) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut profile = root.join(crate::WORKER_PROFILE);
    if studio {
        profile.push("SceneStudio");
    }
    let [first, next] = scenes(&ImageStore::new(&profile), root);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let sinks = [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let canvas = if studio {
        Canvas::Portrait
    } else {
        Canvas::Landscape
    };
    let (child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":first,"video":Profile{rate,resolution:Resolution::P540,bitrate_kbps:2000,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Mix","actor_key":""},
            "recording":{"canvas":canvas,"clean":true,"container":"mp4","directory":root,"segment_seconds":60}}),
        studio,
    );
    let initial = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 450
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(
        initial["scene"]["layer_mix"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(initial["programme"]["video_encoders"], 3);
    Setup {
        child,
        sinks,
        dir,
        addr,
        profile,
        first,
        next,
        initial,
    }
}

fn trial(rate: Rate, studio: bool) -> Value {
    let Setup {
        mut child,
        mut sinks,
        dir,
        addr,
        profile,
        first,
        next,
        initial,
    } = setup(rate, studio);
    let root = dir.path();
    let base = command(0, 0, json!([{"layer":1,"landscape":0}]));
    let mut bad = base.clone();
    bad["session_id"] = "previous".into();
    assert_eq!(admin(&addr, bad)["error"], "stale session");
    let mut bad = base.clone();
    bad["edit"]["gate"] = 1.into();
    assert!(admin(&addr, bad)["error"].is_string());
    for layer in [3, 4] {
        let bad = command(
            0,
            0,
            json!([{"layer":1,"landscape":0},{"layer":layer,"portrait":0}]),
        );
        assert_eq!(admin(&addr, bad)["error"], "layer mix changed");
    }
    let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
    let a = send(
        &addr,
        0,
        800,
        json!([{"layer":1,"landscape":0,"portrait":50},{"layer":2,"landscape":50,"portrait":0}]),
    );
    hold(240);
    let b = send(
        &addr,
        1,
        520,
        json!([{"layer":1,"landscape":100,"portrait":0}]),
    );
    assert!(b.sample_48k - a.sample_48k < 38400);
    hold(920);
    let c = send(
        &addr,
        2,
        0,
        json!([{"layer":1,"landscape":0,"portrait":100},{"layer":2,"landscape":100,"portrait":80}]),
    );
    hold(380);
    let s = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(
        s["scene"]["layer_mix"]["previous"],
        json!([{"layer":1,"landscape":100,"portrait":0},{"layer":2,"landscape":50,"portrait":0}])
    );
    let d = send(
        &addr,
        3,
        600,
        json!([{"layer":1,"landscape":100},{"layer":2,"portrait":100}]),
    );
    hold(200);
    let take = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":next,"captures":{},"transition":{"effect":"dissolve","duration_ms":400}});
    assert_eq!(admin(&addr, take)["accepted"], 1);
    let published = |n: u64| {
        let state = wait(&addr, |s| s["scene"]["version"] == n);
        assert_eq!(state["scene"]["layer_mix"]["revision"], 0);
        state["scene"]["sample_48k"].as_u64().unwrap()
    };
    let finish = published(1);
    assert!(finish - 19200 < d.sample_48k + 28800);
    hold(300);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":1,"scene":first,"captures":{}})
        )["accepted"],
        2
    );
    let again = published(2);
    assert_eq!(admin(&addr, base)["error"], "layer mix changed");
    hold(410);
    let done = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(
        done["scene"]["layer_mix"]["rows"][0]["portrait"]["current"],
        10000
    );
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let times = [
        a.sample_48k,
        b.sample_48k,
        c.sample_48k,
        d.sample_48k,
        finish - 19200,
        finish,
        again,
    ];
    let mut bytes = vec![];
    orange_sessions::export(&profile, 1, ID, &mut bytes).unwrap();
    let export = std::str::from_utf8(&bytes).unwrap();
    assert!(!export.contains("private-mix-image"));
    for digest in first.layers[0].image_digests() {
        assert!(!export.contains(digest) && !initial.to_string().contains(digest));
    }
    let events: Vec<Event> = export
        .lines()
        .filter_map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            row.get("layer_mix")
                .map(|e| serde_json::from_value(e.clone()).unwrap())
        })
        .collect();
    assert_eq!(events, [a, b, c, d]);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    assert!(record.recording_runs[0].clean && record.recording_runs[0].closed);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let dest = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let before = dest(&initial);
        assert_eq!(before["connection"], dest(&done)["connection"]);
        outputs.push(check(
            &root.join(format!("out{i}.flv")),
            before["source_origin_ms"].as_u64().unwrap(),
            rate,
            i == 1,
            false,
            times,
        ));
    }
    outputs.push(check(
        Path::new(&record.recordings[0].path),
        0,
        rate,
        studio,
        true,
        times,
    ));
    json!({"fps":rate.fps(),"studio":studio,"samples_48k":times,"events":events,"same_connections":true,"history_redacted":true,"outputs":outputs})
}

#[test]
#[ignore = "packaged worker, FFmpeg, local RTMP sinks and clean MP4"]
fn layer_mix_batches_preserve_recording_audio_and_dissolve_boundaries() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        let report = trial(rate, studio);
        eprintln!("Layer mix evidence {report}");
    }
}
