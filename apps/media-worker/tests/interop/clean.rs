//! Decode both sides of a shared canvas. The public and clean feeds
//! deliberately disagree in both their graphics and their audio.
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    canvas::Canvas,
    scene::{
        ImageStore, Input, Rect, Scene,
        card::{Position, Spec},
    },
    video::{Profile, Rate, Resolution},
};

const BACK: [[u8; 3]; 2] = [[37, 64, 180], [34, 158, 77]];
const OVER: [[u8; 3]; 2] = [[217, 47, 29], [186, 49, 177]];
const COVER: [u8; 3] = [221, 149, 43];

fn scenes(root: &Path) -> [Scene; 2] {
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE).join("SceneStudio"));
    let mut clip = super::media::generate(&store, root, "wav");
    clip.repeat = true;
    clip.sends.stream = false;
    clip.sends.recording = true;
    [0, 1].map(|i| {
        let mut s = Scene::new(i as u32 + 1, format!("Programme {i}"));
        let path = root.join(format!("source-{i}.png"));
        let [r, g, b] = BACK[i];
        image::RgbaImage::from_pixel(100, 100, image::Rgba([r, g, b, 255]))
            .save(&path)
            .unwrap();
        let digest = store.import_file(&path).unwrap();
        s.add(Input::Image {
            digest,
            stretch: true,
        })
        .unwrap();
        s.layers[0].masks.push(Rect {
            x: 0,
            y: 0,
            w: 200,
            h: 1000,
        });
        s.add(Input::Solid { rgb: OVER[i] }).unwrap();
        let panel = &mut s.layers[1];
        panel.overlay = true;
        panel.landscape.bounds = Rect {
            x: 250,
            y: 180,
            w: 600,
            h: 200,
        };
        panel.portrait.bounds = Rect {
            x: 300,
            y: 120,
            w: 600,
            h: 240,
        };
        s.add(Input::Media { clip: clip.clone() }).unwrap();
        s
    })
}

#[derive(Clone, Copy, serde::Serialize)]
struct Trace {
    card: u64,
    transition: u64,
    cover: u64,
    resume: u64,
}

pub(super) fn raw_video(path: &Path) -> (Vec<Value>, Vec<u8>) {
    let video = packets(path, "v");
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=160:100:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(video.len() * 48000, raw.len());
    (video, raw)
}
fn peak(path: &Path) -> u16 {
    decode(path, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"])
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b).unsigned_abs())
        .max()
        .unwrap_or_default()
}
pub(super) fn compare(frame: &[u8], point: (usize, usize), expected: [u8; 3], t: u64) -> u8 {
    let i = (point.1 * 160 + point.0) * 3;
    let rgb = &frame[i..i + 3];
    let error = rgb
        .iter()
        .zip(expected)
        .map(|(&a, b)| a.abs_diff(b))
        .max()
        .unwrap();
    assert!(
        error < 19,
        "at {t} xy={point:?} {rgb:?} expected {expected:?}"
    );
    error
}

fn check(path: &Path, origin: u64, rate: Rate, clean: bool, trace: Trace) -> Value {
    let (video, data) = raw_video(path);
    let step = rate.samples() as u64;
    let mut previous = None;
    let mut counts = [0; 4];
    let mut cards = 0;
    let mut worst = 0;
    for (packet, frame) in video.iter().zip(data.as_chunks::<48000>().0) {
        let at =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(prev) = previous {
            assert_eq!(at, prev + step);
        }
        previous = Some(at);
        let covered = (trace.cover..trace.resume).contains(&at);
        let elapsed = at.saturating_sub(trace.transition).min(19200);
        let colour = |list: [[u8; 3]; 2]| {
            if covered {
                return COVER;
            }
            std::array::from_fn(|i| {
                ((u64::from(list[0][i]) * (19200 - elapsed)
                    + u64::from(list[1][i]) * elapsed
                    + 9600)
                    / 19200) as u8
            })
        };
        let stage = if covered {
            2
        } else if at >= trace.resume {
            3
        } else if (trace.transition..trace.transition + 19200).contains(&at) {
            1
        } else {
            0
        };
        counts[stage] += 1;
        worst = worst.max(compare(
            frame,
            (81, 26),
            colour(if clean { BACK } else { OVER }),
            at,
        ));
        worst = worst.max(compare(
            frame,
            (8, 48),
            if covered { COVER } else { [0; 3] },
            at,
        ));
        worst = worst.max(compare(frame, (105, 48), colour(BACK), at));
        if (trace.card + 12000..trace.transition).contains(&at) {
            // A point inside the blank right-hand area of a lower card.
            worst = worst.max(compare(
                frame,
                (107, 71),
                if clean { BACK[0] } else { [19, 27, 43] },
                at,
            ));
            cards += 1;
        }
    }
    assert!(
        counts.iter().all(|n| *n >= 8) && cards >= 10,
        "{counts:?} {cards}"
    );
    let audio = packets(path, "a");
    assert!(audio.len() > 80);
    for p in audio.windows(2) {
        assert!((0.019..0.024).contains(&(seconds(&p[1]) - seconds(&p[0]))));
    }
    let volume = peak(path);
    if clean {
        assert!(volume > 1000)
    } else {
        assert!(volume < 100, "private tone leaked {volume}")
    }
    json!({"clean":clean,"video":video.len(),"audio":audio.len(),"counts":counts,"card_frames":cards,"max_rgb_error":worst,"peak":volume})
}

fn replay(addr: &str, state: &Value, op: Value) {
    let r = &state["recording"];
    let cmd = json!({"command":"instant_replay","session_id":ID,"edit":{
        "run":r["run"],"revision":r["replay"]["revision"],"seen_ms":r["replay"]["seen_ms"],"operation":op}});
    let ack = admin(addr, cmd);
    assert!(ack["replay_revision"].is_u64(), "{ack}");
}

fn trial(rate: Rate, canvas: Canvas) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let [initial, next] = scenes(root);
    let mut backup = Scene::new(8, "Covered".into());
    backup.add(Input::Solid { rgb: COVER }).unwrap();
    backup.layers[0].overlay = true;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let spec = json!({"canvas":canvas,"clean":true,"container":if canvas==Canvas::Landscape{"mp4"}else{"flv"},"directory":root,"segment_seconds":60});
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":initial,"video":Profile{rate,resolution:Resolution::P540,..Default::default()},"local_backup":backup,
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Clean","actor_key":""},
            "recording":spec}),
        true,
    );
    let before = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(before["recording"]["clean"], true);
    assert_eq!(before["programme"]["video_encoders"], 3);
    let id = "7".repeat(32);
    let show = json!({"command":"show_card","session_id":ID,"edit":{"id":id,"expected":before["card"]["revision"],
        "issued_ms":before["card"]["now_ms"],"scene":0,"gate":0,"origin":null,
        "spec":Spec{position:Position::Lower,title:"公开".into(),text:"信息卡".into(),seconds:30,..Default::default()}}});
    assert_eq!(admin(&addr, show)["card_revision"], 1);
    let ready = wait(&addr, |s| s["card"]["start_sample_48k"].is_u64());
    let card = ready["card"]["start_sample_48k"].as_u64().unwrap();
    replay(&addr, &ready, json!({"op":"enable","seconds":10}));
    let buffered = wait(&addr, |s| {
        s["recording"]["replay"]["ready"] == true
            && s["recording"]["replay"]["available_ms"]
                .as_u64()
                .is_some_and(|v| v > 1200)
    });
    replay(&addr, &buffered, json!({"op":"save"}));
    wait(&addr, |s| {
        s["recording"]["replay"]["count"] == 1 && s["recording"]["replay"]["saving"] == false
    });
    let take = json!({"command":"take_scene","session_id":ID,"expected":0,"scene":next,"transition":{"effect":"dissolve","duration_ms":400}});
    assert_eq!(admin(&addr, take)["accepted"], 1);
    let done = wait(&addr, |s| s["scene"]["version"] == 1);
    let transition = done["scene"]["sample_48k"].as_u64().unwrap() - 19200;
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    sleep(350);
    let covered = super::standby::switch(&addr, 0, true, None);
    let cover = covered["standby"]["sample_48k"].as_u64().unwrap();
    sleep(480);
    let resumed = super::standby::switch(&addr, 1, false, Some(1));
    let resume = resumed["standby"]["sample_48k"].as_u64().unwrap();
    sleep(570);
    let trace = Trace {
        card,
        transition,
        cover,
        resume,
    };
    let stop = json!({"command":"stop_recording","session_id":ID,"expected_run":1});
    assert_eq!(admin(&addr, stop)["stopping_recording"], true);
    wait(&addr, |s| s["recording"]["can_restart"] == true);
    for (enabled, c) in [
        (false, canvas),
        (
            true,
            if canvas == Canvas::Landscape {
                Canvas::Portrait
            } else {
                Canvas::Landscape
            },
        ),
    ] {
        let mut wrong = spec.clone();
        wrong["clean"] = enabled.into();
        wrong["canvas"] = json!(c);
        let reply = admin(
            &addr,
            json!({"command":"start_recording","session_id":ID,"expected_run":1,"recording":wrong}),
        );
        assert_eq!(reply["error"], "recording view changed");
    }
    let restart =
        json!({"command":"start_recording","session_id":ID,"expected_run":1,"recording":spec});
    assert_eq!(admin(&addr, restart)["started"], true);
    let after = wait(&addr, |s| {
        s["recording"]["run"] == 2 && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 480
    });
    assert_eq!(after["recording"]["clean"], true);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let mut receivers = vec![];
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
        let d = dest(&before);
        assert_eq!(d["connection"], dest(&after)["connection"]);
        receivers.push(check(
            &root.join(format!("out{i}.flv")),
            d["source_origin_ms"].as_u64().unwrap(),
            rate,
            false,
            trace,
        ));
    }
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let history = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(history.recording_runs.len(), 2);
    assert!(
        history
            .recording_runs
            .iter()
            .all(|r| r.clean && r.fault.is_none() && r.closed)
    );
    assert_eq!(history.saved_clips.len(), 1);
    let clip = Path::new(&history.saved_clips[0].path);
    let (replay_frames, replay_data) = raw_video(clip);
    assert!(replay_frames.len() > 20);
    for frame in replay_data.as_chunks::<48000>().0 {
        compare(frame, (81, 26), BACK[0], 0);
        compare(frame, (107, 71), BACK[0], 0);
    }
    assert!(peak(clip) > 1000);
    assert_eq!(history.recordings.len(), 2);
    let mut primary = None;
    let mut resumed_frames = 0;
    for part in history.recordings {
        assert!(part.complete);
        let file = Path::new(&part.path);
        let (video, pixels) = raw_video(file);
        if video.len() > rate.fps() as usize * 2 {
            primary = Some(check(file, 0, rate, true, trace));
        } else {
            for frame in pixels.as_chunks::<48000>().0 {
                compare(frame, (81, 26), BACK[1], 0);
            }
            resumed_frames = video.len();
        }
    }
    assert!(resumed_frames > 8);
    json!({"fps":rate.fps(),"recording_canvas":canvas,"container":spec["container"],"timeline":trace,
        "video_encoders":3,"same_connections":true,"wrong_view_rejected":true,"replay_frames":replay_frames.len(),
        "receivers":receivers,"recording":primary.unwrap(),"restart_frames":resumed_frames})
}
#[cfg(windows)]
#[test]
#[ignore = "local Mandarin synthesis, VRM presenter, native workers, FFmpeg and one receiver"]
fn clean_view_excludes_caption_panels_while_retaining_the_presenter_and_required_credit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let asset = orange_avatar::Asset::Builtin {
        id: "seed-san".into(),
    };
    let mut scene = Scene::new(1, "Presenter".into());
    scene.background = [23, 38, 60];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    scene.layers[0].portrait.bounds = Rect {
        x: 200,
        y: 260,
        w: 600,
        h: 420,
    };
    let url = format!(
        "rtmp://{}/live",
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    );
    let mut sink = receiver(&format!("{url}/test"), root, "public");
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"public","server":url,"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":scene,"mix":{},"video":{"resolution":"p540"},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Speaker","actor_key":"seed-san"},
            "recording":{"directory":root,"canvas":"portrait","clean":true,"container":"mp4","segment_seconds":60},
            "scene_host":{"asset":asset,"name":"主持人","rundown":{"show_captions":true,"caption_layout":{"portrait":{"theme":"paper"}},
                "items":[{"kind":"product","title":"直播商品介绍","text":"欢迎来到直播间。接下来为大家介绍今天的商品，稍后一起回答提问。"}]}}}),
        true,
    );
    let active = wait(&addr, |s| {
        assert_ne!(
            s["rundown"]["state"], "failed",
            "local Mandarin voice unavailable"
        );
        s["destinations"][0]["state"] == "sending"
            && s["rundown"]["cursor_samples"].as_u64().unwrap_or_default() > 76800
    });
    assert_eq!(active["programme"]["video_encoders"], 2);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    wait_exit(&mut sink);
    let record =
        orange_sessions::record(&root.join(crate::WORKER_PROFILE).join("SceneStudio"), 1, ID)
            .unwrap();
    assert!(record.recordings[0].complete);
    let scan = |file: &Path, clean: bool| {
        let video = packets(file, "v");
        let data = decode(
            file,
            &[
                "-an",
                "-vf",
                "scale=270:480:flags=area",
                "-pix_fmt",
                "gray",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
            ],
        );
        assert_eq!(data.len(), video.len() * 270 * 480);
        let (mut captions, mut titles, mut credits, mut presenters) = (0, 0, 0, 0);
        for frame in data.as_chunks::<{ 270 * 480 }>().0 {
            let count = |a: usize, b: usize, threshold: u8| {
                frame[270 * a..270 * b]
                    .iter()
                    .filter(|v| **v > threshold)
                    .count()
            };
            if count(330, 418, 212) > 150 {
                captions += 1;
            }
            if count(35, 116, 212) > 150 {
                titles += 1;
            }
            if count(425, 454, 115) > 10 {
                credits += 1;
            }
            if count(130, 325, 90) > 320 {
                presenters += 1;
            }
        }
        assert!(
            credits >= 20 && presenters >= 20,
            "credit {credits} actor {presenters}"
        );
        if clean {
            assert_eq!((captions, titles), (0, 0));
        } else {
            assert!(captions >= 20 && titles >= 20);
        }
        let audio = peak(file);
        assert!(audio > 800);
        json!({"frames":video.len(),"credit_frames":credits,"avatar_frames":presenters,"speech_frames":captions,"title_frames":titles,"audio_peak":audio})
    };
    let network = scan(&root.join("public.flv"), false);
    let local = scan(Path::new(&record.recordings[0].path), true);
    eprintln!(
        "Clean presenter evidence {}",
        json!({"network":network,"recording":local})
    );
}

#[test]
#[ignore = "packaged native workers, two local receivers, clean MP4, FLV and replays"]
fn clean_view_isolates_same_canvas_graphics_audio_and_replay() {
    for (rate, canvas) in [
        (Rate::Fps25, Canvas::Landscape),
        (Rate::Fps30, Canvas::Portrait),
    ] {
        let data = trial(rate, canvas);
        eprintln!("Clean picture evidence {data}");
    }
}
