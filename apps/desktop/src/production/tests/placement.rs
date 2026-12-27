//! Commit real pointer edits to a second draft, then use the studio take
//! command. Compare the programme clock with every decoded frame.
use super::*;
use crate::relay::scenes::PlacementDesk;
use orange_program::scene::{Input, Rect, Scene};
use std::path::Path;

pub(super) struct Frames {
    pub size: [usize; 2],
    pub counts: [usize; 2],
    pub gaps: [u64; 2],
    pub rgb: Vec<u8>,
}
pub(super) fn decode(file: &Path, rate: Rate, portrait: bool) -> Frames {
    let tool = |name: &str| {
        Command::new(path("FFMPEG_BIN").join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
    };
    let probe = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=codec_type,pts_time:stream=codec_type,width,height",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let info: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let stream = info["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "video")
        .unwrap();
    assert_eq!(
        stream["width"].as_u64() < stream["height"].as_u64(),
        portrait
    );
    let mut counts = [0; 2];
    let mut gaps = [0; 2];
    for (index, kind, step) in [
        (0, "video", 1. / rate.fps() as f64),
        (1, "audio", 1024. / 48000.),
    ] {
        let times = info["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["codec_type"] == kind)
            .map(|p| p["pts_time"].as_str().unwrap().parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        assert!(times.len() > 40);
        let error = times
            .iter()
            .enumerate()
            .map(|(i, &t)| (t - times[0] - i as f64 * step).abs())
            .fold(0., f64::max);
        assert!(error < 0.002, "{kind} packet error {error}");
        counts[index] = times.len();
        gaps[index] = (error * 1_000_000.).round() as u64;
    }
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let raw = tool("ffmpeg")
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(file)
        .args([
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(raw.status.success());
    let stride = w * h * 3;
    assert_eq!(raw.stdout.len(), counts[0] * stride);
    Frames {
        size: [w, h],
        counts,
        gaps,
        rgb: raw.stdout,
    }
}

fn verify(file: &Path, rate: Rate, origin: u64, cut: u64, portrait: bool, bounds: Rect) -> Value {
    let Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = decode(file, rate, portrait);
    let stride = w * h * 3;
    let edge = |v: u16, len: usize| (v as usize * len + 500) / 1000;
    let expected = [
        edge(bounds.x, w),
        edge(bounds.y, h),
        edge(bounds.x + bounds.w, w),
        edge(bounds.y + bounds.h, h),
    ];
    let mut worst = 0;
    let mut first = None;
    let mut leaked = 0;
    for (i, frame) in rgb.chunks_exact(stride).enumerate() {
        let mut area = [w, h, 0, 0];
        let mut green = 0;
        let mut red = 0;
        for (n, &[r, g, b]) in frame.as_chunks::<3>().0.iter().enumerate() {
            if g > 140 && r < 90 && b < 112 {
                green += 1;
                let (x, y) = (n % w, n / w);
                area[0] = area[0].min(x);
                area[1] = area[1].min(y);
                area[2] = area[2].max(x + 1);
                area[3] = area[3].max(y + 1);
            }
            if r > 155 && g < 95 && b < 95 {
                red += 1;
            }
            if b > 145 || (r > 145 && g > 130) {
                leaked += 1;
            }
        }
        if origin + i as u64 * (rate.samples() as u64) < cut {
            assert!(
                red > w * h * 98 / 100 && green == 0,
                "early change {i}, origin {origin}, cut {cut}"
            );
        } else {
            assert_eq!(red, 0);
            first.get_or_insert(i);
            for (seen, want) in area.into_iter().zip(expected) {
                worst = worst.max(seen.abs_diff(want));
            }
            assert!(worst <= 1, "{area:?} vs {expected:?} frame {i}");
            assert!(green >= (expected[2] - expected[0] - 2) * (expected[3] - expected[1] - 2));
        }
    }
    assert_eq!(leaked, 0, "alignment controls reached the programme");
    let first = first.unwrap();
    assert!(first >= 15 && counts[0] - first > 18);
    json!({"portrait":portrait,"origin_48k":origin,"frames":counts[0],"aac_packets":counts[1],"max_pts_error_us":gaps,
        "first_new_frame":first,"scaled_size":[w,h],"expected_edges":expected,"max_edge_error":worst,"guide_colour_pixels":leaked})
}

fn run(rate: Rate) -> Value {
    let (dir, _, mut p) = prepare(&format!("placement-{}", rate.fps()));
    let mut initial = Scene::new(1, "Red".into());
    initial.add(Input::Solid { rgb: [204, 35, 42] }).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = initial;
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    p.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    p.profile.rate = rate;
    p.open = true;
    p.recording.as_mut().unwrap().clean = true;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut p, &editor);
    let before = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1100
            && s["destinations"]
                .as_array()
                .is_some_and(|a| a.len() == 2 && a.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(before["recording"]["clean"], true);
    let mut desk = PlacementDesk::new(&dir);
    desk.click("参考框");
    desk.click("留白 10%");
    let end = desk.drag([0.6, 0.6], [0.897, 0.497]);
    press(&mut p, &mut desk.editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(440));
    assert_eq!(
        p.active.as_ref().unwrap().state().snapshot["scene"]["id"],
        1
    );
    let landscape = desk.release(end);
    assert_eq!(
        landscape,
        Rect {
            x: 200,
            y: 200,
            w: 700,
            h: 300
        }
    );
    desk.click(Canvas::Portrait.label());
    let end = desk.drag([0.2, 0.2], [0.105, 0.103]);
    let anchored = desk.release(end);
    assert_eq!(
        anchored,
        Rect {
            x: 100,
            y: 100,
            w: 500,
            h: 500
        }
    );
    desk.click("对齐图层");
    desk.click("右对齐");
    let saved = desk.saves.last().unwrap();
    let portrait = saved.current().layers[0].portrait.bounds;
    assert_eq!(
        portrait,
        Rect {
            x: 400,
            y: 100,
            w: 500,
            h: 500
        }
    );
    assert_eq!(saved.current().layers[0].landscape.bounds, landscape);
    let reopened: Deck = serde_json::from_slice(&serde_json::to_vec(saved).unwrap()).unwrap();
    assert_eq!(desk.editor.ready().unwrap(), reopened.current());
    preload::click(&mut p, &mut desk.editor, "预载预览素材");
    let held = preload::ready(p.active.as_ref().unwrap());
    assert_eq!(held["scene"]["id"], 1);
    assert_eq!(held["scene"]["version"], 0);
    press(&mut p, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(p.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(cut["scene"]["version"], 1);
    assert!(cut["scene"]["preload"].is_null());
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(1320));
    let done = p.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            done["destinations"][i]["connection"],
            before["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let movies = movies(&dir);
    assert_eq!(movies.len(), 1);
    let origin = |i: usize| {
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        verify(&dir.join("wide.flv"), rate, origin(0), at, false, landscape),
        verify(&dir.join("tall.flv"), rate, origin(1), at, true, portrait),
        verify(&movies[0], rate, 0, at, false, landscape),
    ];
    json!({"fps":rate.fps(),"landscape":landscape,"portrait":portrait,"cut_48k":at,"preview_held":true,
        "during_drag_take_blocked":true,"preload_consumed":true,"clean_recording":true,"connections_kept":true,"outputs":outputs})
}

#[test]
#[ignore = "packaged media worker, synthetic colours, two local RTMP receivers and FFmpeg"]
fn canvas_placement_stays_private_until_a_preloaded_take() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Placement evidence {}", run(rate));
    }
}
