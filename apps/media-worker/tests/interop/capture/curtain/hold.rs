//! Only the test-owned colour window is captured. The right-hand copy
//! carries a 600 ms delay and the left-hand copy stays live.
use super::*;

fn command(s: &Value, frozen: bool) -> Value {
    let mut body = restore(s);
    body.as_object_mut().unwrap().remove("group");
    body["action"] = "set_frozen".into();
    body["layer"] = 3.into();
    body["frozen"] = frozen.into();
    body
}
fn settled(s: &Value, phase: &str) -> bool {
    let scene = &s["scene"];
    scene["capture_cover"]["pending"] == false
        && scene["capture_holds"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["layer"] == 3 && r["phase"] == phase))
}

fn inspect(path: &Path, rate: Rate, origin: u64, start: u64, end: u64, clean: bool) -> Value {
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
    let (mut green, mut black) = (0, 0);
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
        let px = picture.as_chunks::<3>().0;
        let [left_r, left_g, _] = px[32 * 16 + 8];
        let [r, g, b] = px[32 * 16 + 24];
        let marker = px[32 + 2];
        assert!(
            if clean {
                marker[2] > 150 && marker[0] < 100
            } else {
                marker[0] > 160 && marker[2] < 150
            },
            "marker {marker:?}"
        );
        let good = if sample < end {
            r > 150 && g < 85
        } else {
            g > 150 && r < 85
        };
        assert!(
            good,
            "frame {i}, sample {sample}, right {r}/{g}/{b} end {end}"
        );
        if stage == 1 {
            if left_g > 150 && left_r < 85 {
                green += 1;
            }
            if left_r < 35 && left_g < 35 {
                black += 1;
            }
        }
        counts[stage] += 1;
    }
    assert!(
        green >= 15 && black >= 3,
        "live motion {green} green / {black} black"
    );
    assert!(counts.iter().all(|n| *n >= 10));
    assert_eq!(counts[1] as u64 * rate.samples() as u64, end - start);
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
    json!({"frames":frames.len(),"before_frozen_after":counts,"live_green":green,"live_black":black,
        "min_audio_peak":min_peak,"clean":clean,"origin_48k":origin})
}

pub(super) fn check(
    window: &TestWindow,
    addr: &str,
    live: &Value,
    process: &mut Process,
    sinks: &mut [Process],
    root: &Path,
    profile: &Profile,
) {
    let rate = profile.rate;
    let request = command(live, true);
    assert_eq!(edit(addr, request.clone())["capture_cover_requested"], true);
    let frozen = wait(addr, |s| settled(s, "frozen"));
    assert!(edit(addr, request)["error"].is_string());
    let start = frozen["scene"]["capture_cover"]["sample_48k"]
        .as_u64()
        .unwrap();
    assert!(frozen["scene"]["capture_delays"]["3"].is_null());
    window.change(5);
    std::thread::sleep(Duration::from_millis(1200));
    window.change(7);
    std::thread::sleep(Duration::from_millis(420));
    raw_picture(addr, true);
    window.change(5);
    std::thread::sleep(Duration::from_millis(280));
    let current = raw_picture(addr, false);
    assert!(settled(&current, "frozen"));
    assert_eq!(
        current["scene"]["capture_instances"],
        live["scene"]["capture_instances"]
    );
    assert_eq!(current["standby"]["active"], false);
    let resume = command(&current, false);
    assert_eq!(edit(addr, resume.clone())["capture_cover_requested"], true);
    let released = wait(addr, |s| settled(s, "live"));
    assert!(edit(addr, resume)["error"].is_string());
    let end = released["scene"]["capture_cover"]["sample_48k"]
        .as_u64()
        .unwrap();
    let done = wait(addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48 > end + 57600
    });
    assert_eq!(done["scene"]["capture_delays"]["3"]["warming"], false);
    assert_eq!(done["recording"]["run"], live["recording"]["run"]);
    for i in 0..2 {
        let dest = &done["destinations"][i];
        assert_eq!(dest["connection"], live["destinations"][i]["connection"]);
        assert_eq!(dest["quality"]["skipped_frames"], 0);
        assert_eq!(dest["quality"]["retries"], 0);
    }
    let file = finish(process, addr, root, profile);
    let mut results = vec![inspect(&file, rate, 0, start, end, true)];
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
            false,
        ));
    }
    let data = root.join(crate::WORKER_PROFILE);
    let mut export = Vec::new();
    orange_sessions::export(&data, 1, ID, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    assert!(!text.contains(CLASS) && !text.contains("private-test-window"));
    let mut events = text
        .lines()
        .filter_map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap()
                .get("capture_hold")
                .cloned()
        })
        .collect::<Vec<_>>();
    events.sort_by_key(|e| e["sample_48k"].as_u64());
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["sample_48k"], start);
    assert_eq!(events[1]["sample_48k"], end);
    assert_eq!(events[0]["layers"], json!([{"layer":3,"blank":false}]));
    assert_eq!(events[1]["layers"], json!([]));
    println!(
        "Capture hold evidence {}",
        json!({"fps":rate.fps(),"delay_ms":600,"events":events,
        "outputs":results,"same_connections":true,"stale_rejected":true,"skips":0,"retries":0})
    );
}
