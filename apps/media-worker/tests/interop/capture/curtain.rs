//! Use a single dedicated non-activating test window, never a desktop or user window.
#[path = "curtain/hold.rs"]
mod hold;
use super::*;
use crate::profiles::{ID, config, finish, wait, worker};
use orange_program::{
    scene::{ImageStore, Scene},
    video::{Profile, Rate, Resolution},
};

fn edit(addr: &str, body: Value) -> Value {
    admin(
        addr,
        json!({"command":"capture_cover","session_id":ID,"edit":body}),
    )
}

// An acknowledged paint is not a captured frame. Wait for the raw layers
// on both sides to reflect the requested change before uncovering. Do not
// infer visibility from programme pixels while the curtain is closed.
fn raw_picture(addr: &str, black: bool) -> Value {
    let start = Instant::now();
    let snapshot = wait(addr, |s| {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "test window did not reach black={black}, readings {}",
            s["scene"]["capture_health"]
        );
        s["scene"]["capture_health"].as_array().is_some_and(|rows| {
            rows.len() == 2
                && rows
                    .iter()
                    .all(|r| r["available"] == true && r["content"]["near_black"] == black)
        })
    });
    eprintln!(
        "raw black={black}, waited {} ms",
        start.elapsed().as_millis()
    );
    snapshot
}

fn restore(s: &Value) -> Value {
    let scene = &s["scene"];
    let status = &scene["capture_cover"];
    json!({"action":"release","group":"screens","gate":s["standby"]["revision"],
        "version":scene["version"],"revision":status["revision"],"seen_ms":status["now_ms"]})
}

fn inspect(path: &Path, rate: Rate, origin: u64, start: u64, end: u64) -> Value {
    let buf = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=32:32:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = buf.as_chunks::<3072>().0;
    let mut counts = [0usize; 3];
    for (i, picture) in frames.iter().enumerate() {
        let sample = origin + i as u64 * rate.samples() as u64;
        let stage = if sample < start {
            0
        } else if sample < end {
            1
        } else {
            2
        };
        counts[stage] += 1;
        let pixels = picture.as_chunks::<3>().0;
        // The blue band's picture never disappears, including in the clean file.
        assert!(pixels[32 * 2 + 16][2] > 160);
        for x in [8, 24] {
            let [r, g, b] = pixels[32 * 16 + x];
            let ok = match stage {
                0 => r > 160 && g < 75,
                1 => r.abs_diff(45) < 12 && g.abs_diff(52) < 12 && b.abs_diff(63) < 12,
                _ => g > 150 && r < 80,
            };
            assert!(
                ok,
                "frame {i} sample {sample} x {x}, stage {stage} rgb {r}/{g}/{b}"
            );
        }
    }
    if start == 0 {
        assert_eq!(counts[0], 0);
    } else {
        assert!(counts[0] >= 10);
    }
    assert!(counts[1..].iter().all(|n| *n >= 10));
    assert_eq!(
        counts[1] as u64 * rate.samples() as u64,
        end - start.max(origin)
    );
    let pcm = decode(path, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let begin = (start.saturating_sub(origin) + 4800) as usize;
    let through = (end - origin - 4800) as usize;
    let min_peak = pcm.as_chunks::<2>().0[begin..through]
        .as_chunks::<1920>()
        .0
        .iter()
        .map(|block| {
            block
                .iter()
                .map(|s| i16::from_le_bytes(*s).unsigned_abs())
                .max()
                .unwrap()
        })
        .min()
        .unwrap();
    assert!(min_peak > 500);
    json!({"frames":frames.len(),"before_covered_after":counts,"min_audio_peak":min_peak,"origin_48k":origin})
}

#[test]
#[ignore = "dedicated Windows capture window, local RTMP receivers and packaged worker"]
fn capture_curtain_survives_a_dissolve_and_flushes_only_capture_delays() {
    exercise(Exercise::Cover);
}

#[test]
#[ignore = "dedicated Windows capture window, local RTMP receivers and packaged worker"]
fn opening_inputs_cover_first_encoded_frames_on_all_outputs() {
    exercise(Exercise::Opening);
}

enum Exercise {
    Cover,
    Opening,
    Hold,
}

#[test]
#[ignore = "dedicated Windows capture window, local RTMP receivers and packaged worker"]
fn capture_hold_keeps_one_copy_still_and_restarts_its_delay() {
    exercise(Exercise::Hold);
}

fn exercise(case: Exercise) {
    let start_covered = matches!(case, Exercise::Opening);
    for rate in [Rate::Fps25, Rate::Fps30] {
        let window = TestWindow::open();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let data = root.join(crate::WORKER_PROFILE);
        let mut music = crate::media::generate(&ImageStore::new(&data), root, "wav");
        music.repeat = true;
        let mut scene = Scene::new(1, "private-test-window".into());
        scene.background = [30, 46, 206];
        scene.add(Input::Media { clip: music }).unwrap();
        for i in 0..2 {
            scene
                .add(Input::Capture {
                    source: Kind::Window,
                    target: Some(window.target()),
                    standby_on_loss: true,
                    stretch: true,
                })
                .unwrap();
            let layer = &mut scene.layers[i + 1];
            layer.landscape.bounds = Rect {
                x: i as u16 * 500,
                y: 200,
                w: 500,
                h: 800,
            };
            layer.portrait = layer.landscape;
        }
        scene.layers[2].video_delay_ms = 600;
        // Force a genuinely separate clean recording composition.
        scene
            .add(Input::Solid {
                rgb: [255, 187, 110],
            })
            .unwrap();
        scene.layers[3].landscape.bounds = Rect {
            x: 0,
            y: 0,
            w: 150,
            h: 120,
        };
        scene.layers[3].portrait = scene.layers[3].landscape;
        scene.layers[3].overlay = true;
        let profile = Profile {
            resolution: Resolution::P540,
            rate,
            ..Default::default()
        };
        // Keep the prearmed privacy case cold. For live controls, verify
        // the initial red picture just as the operator would in preview.
        let draft = (!start_covered).then(|| red_preview(&scene, 2));
        let mut cfg = config(root, &profile);
        cfg["scene"] = json!(scene);
        cfg["captures"] = json!(scene.bindings());
        cfg["mix"] = json!({});
        if start_covered {
            cfg["control_listen"] = "127.0.0.1:0".into();
            cfg["opening_inputs"] = json!({"picture":{"screens":true,"cameras":true},
                "audio":{"microphone":true,"system":true}});
        }
        cfg["recording"]["container"] = "mp4".into();
        cfg["recording"]["clean"] = true.into();
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let servers = ports
            .each_ref()
            .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
        drop(ports);
        let mut sinks =
            [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("net{i}")));
        let destinations = json!([{"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}]);
        let (mut process, addr) = start_executable(&worker(), root, destinations, cfg);
        let live = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1400
                && (start_covered || s["scene"]["capture_delays"]["3"]["warming"] == false)
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        drop(draft);
        assert_eq!(live["recording"]["clean"], true);
        if matches!(case, Exercise::Hold) {
            hold::check(
                &window,
                &addr,
                &live,
                &mut process,
                &mut sinks,
                root,
                &profile,
            );
            continue;
        }
        let block = json!({"action":"block","group":"screens"});
        assert_eq!(
            admin(
                &addr,
                json!({"command":"capture_cover","session_id":"old","edit":block})
            )["error"],
            "stale session"
        );
        if !start_covered {
            assert_eq!(edit(&addr, block)["capture_cover_requested"], true);
        }
        let is_closed = |s: &Value| {
            s["scene"]["capture_cover"]["mask"]["screens"] == true
                && s["scene"]["capture_cover"]["pending"] == false
        };
        let closed = wait(&addr, is_closed);
        let start = closed["scene"]["capture_cover"]["sample_48k"]
            .as_u64()
            .unwrap();
        assert_eq!(closed["scene"]["capture_delays"], json!({}));
        if start_covered {
            assert_eq!(start, 0);
            let mute = &closed["mix"]["input_mute"]["last"];
            assert_eq!(mute["sample_48k"], 0);
            assert_eq!(mute["locks"], json!({"microphone":true,"system":true}));
        }
        let stale = restore(&closed);
        window.change(7);
        std::thread::sleep(Duration::from_millis(400));
        raw_picture(&addr, true);
        let mut next = scene.clone();
        next.id = 2;
        assert_eq!(
            admin(
                &addr,
                json!({"command":"take_scene","expected":0,"scene":next,"captures":next.bindings(),
            "transition":{"effect":"dissolve","duration_ms":600},"session_id":ID})
            )["accepted"],
            1
        );
        let during = wait(&addr, |s| {
            s["scene"]["transition"]["elapsed_ms"]
                .as_u64()
                .is_some_and(|ms| ms > 0)
        });
        assert!(is_closed(&during));
        assert!(edit(&addr, restore(&during))["error"].is_string());
        let after = wait(&addr, |s| s["scene"]["version"] == 1);
        assert!(is_closed(&after));
        assert!(edit(&addr, stale)["error"].is_string());
        window.change(5);
        std::thread::sleep(Duration::from_millis(330));
        let latest = raw_picture(&addr, false);
        assert_eq!(latest["scene"]["capture_delays"], json!({}));
        assert_eq!(latest["scene"]["capture_health"][0]["available"], true);
        let open = restore(&latest);
        assert_eq!(edit(&addr, open.clone())["capture_cover_requested"], true);
        let shown = wait(&addr, |s| {
            s["scene"]["capture_cover"]["mask"]["screens"] == false
                && s["scene"]["capture_cover"]["pending"] == false
        });
        assert!(edit(&addr, open)["error"].is_string());
        let end = shown["scene"]["capture_cover"]["sample_48k"]
            .as_u64()
            .unwrap();
        let done = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48 > end + 48000
        });
        assert_eq!(done["standby"]["active"], false);
        assert_eq!(
            done["scene"]["capture_cover"]["mask"]["cameras"],
            start_covered
        );
        assert_eq!(
            done["mix"]["input_mute"]["last"],
            closed["mix"]["input_mute"]["last"]
        );
        for i in 0..2 {
            let dest = &done["destinations"][i];
            assert_eq!(dest["connection"], live["destinations"][i]["connection"]);
            assert_eq!(dest["quality"]["skipped_frames"], 0);
            assert_eq!(dest["quality"]["retries"], 0);
        }
        let file = finish(&mut process, &addr, root, &profile);
        let mut results = vec![inspect(&file, rate, 0, start, end)];
        for (i, sink) in sinks.iter_mut().enumerate() {
            wait_exit(sink);
            let ms = live["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap();
            let frame = (ms * 48 + rate.samples() as u64 / 2) / rate.samples() as u64;
            results.push(inspect(
                &root.join(format!("net{i}.flv")),
                rate,
                frame * rate.samples() as u64,
                start,
                end,
            ));
        }
        let mut export = Vec::new();
        orange_sessions::export(&data, 1, ID, &mut export).unwrap();
        let text = String::from_utf8(export).unwrap();
        assert!(!text.contains(CLASS) && !text.contains("private-test-window"));
        let mut events = text
            .lines()
            .filter_map(|line| {
                serde_json::from_str::<Value>(line)
                    .unwrap()
                    .get("capture_cover")
                    .cloned()
            })
            .collect::<Vec<_>>();
        events.sort_by_key(|e| e["sample_48k"].as_u64());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["sample_48k"], start);
        assert_eq!(events[1]["sample_48k"], end);
        println!(
            "Capture curtain evidence {}",
            json!({"opening":start_covered,"mute":closed["mix"]["input_mute"]["last"],"fps":rate.fps(),"delay_ms":600,"dissolve_ms":600,"events":events,
            "outputs":results,"same_connections":true,"stale_rejected":true,"skips":0,"retries":0})
        );
    }
}
