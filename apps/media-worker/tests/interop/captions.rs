//! Measure the edges of the light caption backgrounds independently of
//! the renderer. The avatar is confined to a small central rectangle.
#[path = "captions/live.rs"]
mod live;
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    canvas::Canvas,
    captions::{Alignment, Layout, Style, Theme},
    scene::{
        Input, Rect, Scene,
        card::{Position, Spec},
    },
    video::{Profile, Rate, Resolution},
};

fn show(addr: &str, position: Position, number: u32) -> (String, u64) {
    let state = admin(addr, json!({"command":"snapshot"}));
    let card = &state["card"];
    let id = format!("{number:032x}");
    let spec = Spec {
        position,
        text: "观众来信".into(),
        title: "现场".into(),
        seconds: 10,
        ..Default::default()
    };
    let reply = admin(
        addr,
        json!({"command":"show_card","session_id":ID,"edit":{
            "id":id,"issued_ms":card["now_ms"],"expected":card["revision"],
            "scene":state["scene"]["version"],"gate":state["standby"]["revision"],"spec":spec
        }}),
    );
    assert!(reply["card_revision"].is_u64(), "{reply}");
    let ready = wait(addr, |s| {
        s["card"]["id"] == id && s["card"]["start_sample_48k"].is_u64()
    });
    (id, ready["card"]["start_sample_48k"].as_u64().unwrap())
}

fn handoff(addr: &str, expected: u64, human: bool) -> Value {
    let reply = admin(
        addr,
        json!({"command":"set_handoff","session_id":ID,"expected":expected,"human":human}),
    );
    assert_eq!(reply["revision"], expected + 1, "{reply}");
    wait(addr, |s| {
        s["handoff"]["revision"] == expected + 1
            && s["handoff"]["pending"] == false
            && s["handoff"]["human"] == human
    })
}

fn measure(file: &Path, origin: u64, portrait: bool, profile: &Profile, times: [u64; 4]) -> Value {
    let [lower, upper, hold, resume] = times;
    let canvas = if portrait {
        Canvas::Portrait
    } else {
        Canvas::Landscape
    };
    let (w, h) = profile.resolution.size(canvas);
    let (w, h) = (w as usize / 2, h as usize / 2);
    let frames = packets(file, "v");
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(frames.len() * w * h, raw.len());
    let step = profile.rate.samples() as u64;
    let mut prev = None;
    let mut counts = [0usize; 5];
    let mut max_error = 0usize;
    let mut two_rows = 0;
    let mut minimum_gap = usize::MAX;
    let mut stripes = [0usize; 2];
    let px = |n: usize| (n * profile.resolution.short_edge() as usize + 360) / 720;
    let card_height = px(41) + px(35) + 2 * px(15);
    let lower_y = 2 * h * 74 / 100 - card_height;
    let upper_y = 2 * h * 23 / 100;
    let mut bottom = [0; 5];
    let mut top = [0; 5];
    for (packet, frame) in frames.iter().zip(raw.chunks_exact(w * h)) {
        let at =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = prev {
            assert_eq!(at, last + step);
        }
        prev = Some(at);
        if at + 19200 < lower {
            continue;
        }
        let phase = times.partition_point(|s| *s <= at);
        // During the steady part of each card check the actual accent
        // stripe as well as the movement of the caption panel.
        for (index, start, end, y) in [(0, lower, upper, lower_y), (1, upper, hold, upper_y)] {
            if (start + 12000..end).contains(&at) {
                let col = (2 * w * 8 / 100 + px(6) / 2) / 2;
                let v = frame[(y + card_height / 2) / 2 * w + col];
                assert!((130..=213).contains(&v), "card stripe {v} at {at}");
                stripes[index] += 1;
            }
        }
        let mut speech = None;
        let mut title = None;
        let mut close = 0usize;
        let mut edge = 0usize;
        for (y, row) in frame.chunks_exact(w).enumerate() {
            if y >= h / 4 && y < h * 36 / 100 {
                continue;
            }
            let bright = |v: &&u8| **v >= 215;
            if row.iter().filter(bright).count() < w * 13 / 100 {
                continue;
            }
            if y < h / 4 {
                title.get_or_insert(y);
            } else {
                speech.get_or_insert(y);
                close = y + 1;
                if portrait {
                    edge = edge.max(row.iter().rposition(|&v| v >= 215).unwrap() + 1);
                } else {
                    let left = row.iter().position(|&v| v >= 215).unwrap();
                    edge = if edge == 0 { left } else { edge.min(left) };
                }
            }
        }
        counts[phase] += 1;
        if phase == 3 {
            assert!(
                title.is_none() && speech.is_none(),
                "caption survived handoff {at} {title:?} {speech:?}"
            );
            continue;
        }
        let first =
            speech.unwrap_or_else(|| panic!("missing speech panel {at} {phase} {portrait}"));
        assert_eq!(
            title.is_none(),
            portrait,
            "product visibility at {at} {portrait}"
        );
        let expected_edge = w * if portrait { 91 } else { 8 } / 100;
        let error = edge.abs_diff(expected_edge);
        max_error = max_error.max(error);
        assert!(
            error <= 3,
            "caption edge {edge} expected {expected_edge} at {at}"
        );
        if close - first > if portrait { h * 7 / 100 } else { h * 13 / 100 } {
            two_rows += 1;
        }
        if phase == 1 {
            // One body line, one heading and two insets occupy 106 px at 720p.
            let card_top = lower_y / 2;
            assert!(
                close <= card_top,
                "lower card overlap {close}>{card_top} at {at}"
            );
            minimum_gap = minimum_gap.min(card_top - close);
        } else {
            let target = h * if portrait { 76 } else { 77 } / 100;
            assert!(
                close.abs_diff(target) <= 2,
                "speech bottom {close}, wanted {target} at {at}"
            );
        }
        if let Some(y) = title {
            if phase == 2 {
                assert!(
                    y < h * 14 / 100,
                    "title did not yield to upper card {y} {h}"
                );
            } else {
                assert!(y.abs_diff(h * 16 / 100) <= 2, "title at {y}");
            }
            top[phase] = y;
        }
        bottom[phase] = close;
    }
    assert!(counts.iter().all(|n| *n >= 6), "{counts:?}");
    assert!(two_rows >= 18, "{two_rows}");
    assert!(bottom[1] + h / 18 < bottom[0]);
    assert!(stripes.iter().all(|n| *n >= 6));
    let audio = packets(file, "a");
    assert!(audio.len() > 65);
    let pcm = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let first = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let peak = |start: u64, end: u64| {
        let samples = pcm.as_chunks::<2>().0;
        let a = start.saturating_sub(first) as usize;
        let b = (end.saturating_sub(first) as usize).min(samples.len());
        assert!(b > a + 4800);
        samples[a..b]
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .max()
            .unwrap()
    };
    let peaks = [
        peak(lower, hold),
        peak(hold + 7200, resume - 2400),
        peak(resume + 4800, resume + 43200),
    ];
    assert!(
        peaks[0] > 800 && peaks[1] < 100 && peaks[2] > 800,
        "speech levels {peaks:?}"
    );
    for pair in audio.windows(2) {
        let dt = seconds(&pair[1]) - seconds(&pair[0]);
        assert!((0.019..0.024).contains(&dt), "audio gap {dt}");
    }
    json!({"portrait":portrait,"analysis_size":[w,h],"frames":frames.len(),"audio_packets":audio.len(),"speech_peaks":peaks,"card_frames":stripes,
        "checked_frames":counts,"two_row_frames":two_rows,"max_edge_error_px":max_error,"lower_card_min_gap_px":minimum_gap,
        "speech_bottom_px":bottom,"title_top_px":top})
}

fn trial(id: &str, rate: Rate, resolution: Resolution, change: Option<bool>) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = Profile {
        rate,
        resolution,
        bitrate_kbps: if resolution == Resolution::P540 {
            1500
        } else {
            3200
        },
        encoder: None,
    };
    let asset = orange_avatar::Asset::Builtin { id: id.into() };
    let mut scene = Scene::new(1, "Caption trial".into());
    scene.background = [31, 50, 78];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    scene.layers[0].landscape.bounds = Rect {
        x: 440,
        y: 250,
        w: 120,
        h: 105,
    };
    scene.layers[0].portrait = scene.layers[0].landscape;
    let layout = Layout {
        landscape: Style {
            theme: Theme::Paper,
            lines: 2,
            size: 52,
            left: 8,
            right: 27,
            bottom: 23,
            alignment: Alignment::Left,
            show_title: true,
            title_size: 42,
            title_top: 16,
        },
        portrait: Style {
            theme: Theme::Paper,
            lines: 2,
            size: 50,
            left: 23,
            right: 9,
            bottom: 24,
            alignment: Alignment::Right,
            show_title: false,
            ..Default::default()
        },
    };
    let speech = "欢迎来到直播间，今天我们为大家介绍新款随行水杯的颜色、容量和使用方式。".repeat(3);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":scene,"video":profile,"mix":{},
            "scene_host":{"asset":asset,"name":id,"rundown":{"show_captions":true,"caption_layout":layout,
                "items":[{"title":"春季限定随行保温水杯","kind":"product","text":speech}]}},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Caption positions","actor_key":id},
            "recording":{"directory":root,"canvas":"portrait","container":"mp4","segment_seconds":60,"clean":change.unwrap_or(false)}}),
        true,
    );
    let cursor = |s: &Value| s["rundown"]["cursor_samples"].as_u64().unwrap_or(0);
    let before = wait(&addr, |s| {
        assert_ne!(
            s["rundown"]["state"], "failed",
            "local speech unavailable {:?}",
            s["rundown"]["error"]
        );
        s["recording"]["state"] == "recording"
            && s["rundown"]["state"] == "playing"
            && cursor(s) > 28800
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    if let Some(clean) = change {
        return live::Trial {
            root,
            child,
            addr,
            sinks,
            profile,
            clean,
        }
        .run(id, &before, layout);
    }
    let (_, lower) = show(&addr, Position::Lower, 1);
    std::thread::sleep(Duration::from_millis(620));
    let (key, upper) = show(&addr, Position::Upper, 2);
    std::thread::sleep(Duration::from_millis(620));
    let held = handoff(&addr, 0, true);
    let hold = held["handoff"]["sample_48k"].as_u64().unwrap();
    let hidden = admin(
        &addr,
        json!({"command":"hide_card","session_id":ID,"id":key}),
    );
    assert_eq!(hidden["card_updated"], true);
    std::thread::sleep(Duration::from_millis(460));
    let still = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(cursor(&held), cursor(&still));
    let state = handoff(&addr, 1, false);
    let resume = state["handoff"]["sample_48k"].as_u64().unwrap();
    let after = wait(&addr, |s| cursor(s) > cursor(&held) + 48000);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let times = [lower, upper, hold, resume];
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
        let d = destination(&before);
        assert_eq!(d["connection"], destination(&after)["connection"]);
        receivers.push(measure(
            &root.join(format!("out{i}.flv")),
            d["source_origin_ms"].as_u64().unwrap(),
            i == 1,
            &profile,
            times,
        ));
    }
    let record =
        orange_sessions::record(&root.join(crate::WORKER_PROFILE).join("SceneStudio"), 1, ID)
            .unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let recording = measure(
        Path::new(&record.recordings[0].path),
        0,
        true,
        &profile,
        times,
    );
    json!({"actor":id,"fps":rate.fps(),"resolution":resolution,"samples_48k":times,"same_connections":true,
        "held_cursor":cursor(&held),"cursor_after_return":cursor(&after),"receivers":receivers,"recording":recording})
}

#[test]
#[ignore = "local Mandarin voice, packaged workers, two FFmpeg loopbacks and a recording"]
fn caption_layout_avoids_cards_and_follows_handoff_on_both_canvases() {
    for (id, rate, res) in [
        ("orange-duck", Rate::Fps25, Resolution::P720),
        ("studio-fox", Rate::Fps30, Resolution::P540),
        ("seed-san", Rate::Fps30, Resolution::P720),
    ] {
        let data = trial(id, rate, res, None);
        eprintln!("Caption layout evidence {data}");
    }
}
