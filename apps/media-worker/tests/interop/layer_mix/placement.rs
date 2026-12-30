//! Independently evaluate the moving rectangles on every decoded video
//! frame of both network outputs and the clean recording.
use super::*;
use orange_program::scene::live_layers::placement::Event as Placement;

fn command(revision: u64, ms: u16, restore: bool) -> Value {
    let mut changes = vec![];
    for layer in [1, 2] {
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let goal = if restore {
                json!({"mode":"authored"})
            } else {
                let x = if layer == 1 { 20 } else { 660 };
                let y = if (canvas == Canvas::Landscape) == (layer == 1) {
                    580
                } else {
                    60
                };
                json!({"mode":"fixed","bounds":{"x":x,"y":y,"w":320,"h":360}})
            };
            changes.push(json!({"layer":layer,"canvas":canvas,"goal":goal}));
        }
    }
    json!({"command":"place_layers","session_id":ID,"edit":{"version":0,"gate":0,"revision":revision,"mix_revision":0,"duration_ms":ms,"changes":changes}})
}
fn send(addr: &str, rev: u64, ms: u16, restore: bool, linked: bool) -> Placement {
    let mut cmd = command(rev, ms, restore);
    if linked {
        cmd["edit"]["mix_revision"] = rev.into();
        cmd["edit"]["levels"] = if restore {
            json!([{"layer":1,"landscape":100,"portrait":100},{"layer":2,"landscape":100,"portrait":100}])
        } else {
            json!([{"layer":1,"landscape":0,"portrait":50},{"layer":2,"landscape":50,"portrait":0}])
        };
    }
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["placement_revision"], rev + 1, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "placement changed");
    read_placement(addr, rev, ms, linked)
}

fn read_placement(addr: &str, rev: u64, ms: u16, linked: bool) -> Placement {
    let s = wait(addr, |s| {
        s["scene"]["placement"]["last"]["revision"] == rev + 1
    });
    let event: Placement = serde_json::from_value(s["scene"]["placement"]["last"].clone()).unwrap();
    assert!(event.valid() && event.applied);
    assert_eq!(event.changes.len(), 4);
    assert_eq!(s["scene"]["placement_levels"]["undo_levels"], linked);
    if linked {
        let level = &s["scene"]["layer_mix"]["last"];
        assert_eq!(level["applied"], true);
        assert_eq!(level["sample_48k"], event.sample_48k);
        assert_eq!(level["fade_ms"], ms);
        assert_eq!(level["revision"], rev + 1);
    }
    assert_eq!(s["scene"]["media_revision"], 0);
    event
}

fn smooth(at: u64, start: u64, duration: u64) -> f64 {
    let t = (at.saturating_sub(start) as f64 / duration as f64).min(1.);
    t * t * (3. - 2. * t)
}

fn check(
    path: &Path,
    origin: u64,
    rate: Rate,
    tall: bool,
    clean: bool,
    times: [u64; 5],
    linked: bool,
) -> Value {
    let [start, reverse, instant, cut, again] = times;
    let (video, raw) = raw_video(path);
    let step = rate.samples() as u64;
    let mut phases = [0; 6];
    let mut last = None;
    let mut worst = 0;
    let mut sampled = 0;
    for (packet, frame) in video.iter().zip(raw.as_chunks::<48000>().0) {
        let t =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(previous) = last {
            assert_eq!(t, previous + step);
        }
        last = Some(t);
        phases[times.partition_point(|at| *at <= t)] += 1;
        if (cut..again).contains(&t) {
            for p in [(10, 32), (36, 80), (80, 8), (120, 63)] {
                worst = worst.max(compare(frame, p, NEXT, t));
            }
            continue;
        }
        let weight = if t >= again {
            0.
        } else if t >= instant {
            1.
        } else {
            smooth(t.min(reverse), start, 48000) * (1. - smooth(t, reverse, 28800))
        };
        // Independent linear envelopes use the same programme samples as
        // the smoothstep geometry, including the interrupted first move.
        let level = |target: f64| {
            if !linked || t >= again {
                1.
            } else if t >= instant {
                target
            } else {
                let from = ramp(1., target, start, 48000, t.min(reverse));
                ramp(from, 1., reverse, 28800, t)
            }
        };
        let alpha = level(if tall { 0.5 } else { 0. }) * if tall { 0.8 } else { 1. };
        let overlay = blend(BLUE, GREEN, level(if tall { 0. } else { 0.5 }));
        // The first channel has a black source mask over its left quarter.
        // Ignore only pixels within a resampling footprint of a moving edge.
        for (x, graphic, color) in [
            (10, false, blend(BLUE, [0; 3], alpha)),
            (36, false, blend(BLUE, RED, alpha)),
            (66, false, blend(BLUE, RED, alpha)),
            (94, true, overlay),
            (120, true, overlay),
        ] {
            let top = if tall == graphic { 0.58 } else { 0.06 } * weight;
            let bottom = top + 1. - 0.64 * weight;
            let right = 0.5 - 0.16 * weight;
            let u = (x as f64 + 0.5) / 160.;
            let u = if graphic { 1. - u } else { u };
            for y in [24, 32, 44, 55, 66, 78, 86] {
                let v = (y as f64 + 0.5) / 100.;
                if (v - top).abs() < 0.028
                    || (v - bottom).abs() < 0.028
                    || (u - right).abs() < 0.022
                {
                    continue;
                }
                let inside = u < right && v > top && v < bottom && !(clean && graphic);
                worst = worst.max(compare(frame, (x, y), if inside { color } else { BLUE }, t));
                sampled += 1;
            }
        }
        worst = worst.max(compare(frame, (80, 8), GOLD, t));
    }
    assert!(phases.iter().all(|n| *n >= 3), "{phases:?}");
    assert!(sampled > video.len() * 15);
    let packets = packets(path, "a");
    assert!(
        packets
            .windows(2)
            .all(|p| (0.019..0.024).contains(&(seconds(&p[1]) - seconds(&p[0]))))
    );
    let audio = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let origin = origin * 48 + (seconds(&packets[0]) * 48000.).round() as u64;
    let minimum = audio.as_chunks::<2>().0[(start - origin) as usize..(cut - origin) as usize]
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
    assert!(minimum > 600);
    json!({"frames":video.len(),"phases":phases,"checks":sampled,"max_rgb_error":worst,
        "audio_packets":packets.len(),"min_audio_peak":minimum,"portrait":tall,"clean":clean})
}

fn save_shot(addr: &str, slot: u64) {
    let save = json!({"command":"layout_memory","session_id":ID,"edit":{
        "slot":slot,"version":0,"gate":0,"revision":slot,"mix_revision":slot,
        "memory_revision":slot,"operation":{"action":"save"}}});
    let mut stale = save.clone();
    stale["session_id"] = "wrong-session".into();
    assert_eq!(admin(addr, stale)["error"], "stale session");
    assert_eq!(
        admin(addr, save.clone())["layout_memory_revision"],
        slot + 1
    );
    assert_eq!(admin(addr, save)["error"], "placement changed");
}

fn recall_shot(addr: &str, rev: u64, ms: u16) -> Placement {
    let recall = json!({"command":"layout_memory","session_id":ID,"edit":{
        "slot":rev-1,"version":0,"gate":0,"revision":rev,"mix_revision":rev,
        "memory_revision":2,"operation":{"action":"recall","duration_ms":ms}}});
    let mut stale = recall.clone();
    stale["edit"]["memory_revision"] = 1.into();
    assert_eq!(admin(addr, stale)["error"], "placement changed");
    let ack = admin(addr, recall.clone());
    assert_eq!(ack["layout_memory_revision"], 2, "{ack}");
    assert_eq!(admin(addr, recall)["error"], "placement changed");
    read_placement(addr, rev, ms, true)
}

fn trial(rate: Rate, studio: bool, linked: bool, memory: bool) -> Value {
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
    assert_eq!(
        initial["scene"]["placement"]["views"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let fresh = command(0, 1000, false);
    let mut bad = fresh.clone();
    bad["session_id"] = "old-session".into();
    assert_eq!(admin(&addr, bad)["error"], "stale session");
    let mut bad = fresh.clone();
    bad["edit"]["changes"][2]["layer"] = 3.into();
    assert_eq!(admin(&addr, bad)["error"], "placement changed");
    let mut bad = fresh.clone();
    bad["edit"]["changes"][3]["goal"]["bounds"]["x"] = 999.into();
    assert_eq!(admin(&addr, bad)["error"], "invalid placement");
    let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
    if linked {
        let mut bad = fresh.clone();
        bad["edit"]["levels"] = json!([{"layer":1,"landscape":50},{"layer":3,"portrait":0}]);
        assert_eq!(admin(&addr, bad)["error"], "layer mix changed");
        let mut bad = fresh.clone();
        bad["edit"]["levels"] = json!([{"layer":1,"portrait":101}]);
        assert_eq!(admin(&addr, bad)["error"], "invalid placement");
        let snapshot = admin(&addr, json!({"command":"snapshot"}));
        for bank in ["placement", "layer_mix"] {
            assert_eq!(snapshot["scene"][bank]["revision"], 0);
            assert_eq!(snapshot["scene"][bank]["pending"], false);
        }
    }
    if memory {
        save_shot(&addr, 0);
    }
    let a = send(&addr, 0, 1000, false, linked);
    // Capture B before the first move finishes. It must later come back
    // at its destination, not at a sampled point along the trajectory.
    if memory {
        save_shot(&addr, 1);
    }
    hold(350);
    let b = if memory {
        recall_shot(&addr, 1, 600)
    } else {
        send(&addr, 1, 600, true, linked)
    };
    assert!(b.sample_48k - a.sample_48k < 48000);
    hold(1000);
    let c = if memory {
        recall_shot(&addr, 2, 0)
    } else {
        send(&addr, 2, 0, false, linked)
    };
    hold(580);
    let take = |expected: u64, scene: &Scene| {
        let r = admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":expected,"scene":scene,"captures":{}}),
        );
        assert_eq!(r["accepted"], expected + 1);
        let s = wait(&addr, |s| s["scene"]["version"] == expected + 1);
        assert_eq!(s["scene"]["placement"]["revision"], 0);
        assert_eq!(s["scene"]["layer_mix"]["revision"], 0);
        assert_eq!(s["scene"]["placement_levels"]["undo_levels"], false);
        if memory {
            let bank = &s["scene"]["layout_memory"];
            assert_eq!(bank["revision"], 0);
            assert_eq!(bank["slots"], json!([null, null, null, null]));
        }
        s["scene"]["sample_48k"].as_u64().unwrap()
    };
    let cut = take(0, &next);
    hold(500);
    let again = take(1, &first);
    assert_eq!(admin(&addr, fresh)["error"], "placement changed");
    hold(510);
    let done = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let times = [a.sample_48k, b.sample_48k, c.sample_48k, cut, again];
    let mut bytes = vec![];
    orange_sessions::export(&profile, 1, ID, &mut bytes).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("private-mix-image"));
    assert!(!text.contains("layout_memory"));
    for digest in first.layers[0].image_digests() {
        assert!(!text.contains(digest) && !initial.to_string().contains(digest));
    }
    let events = text
        .lines()
        .filter_map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            v.get("placement")
                .map(|v| serde_json::from_value::<Placement>(v.clone()).unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(events, [a, b, c]);
    let fades = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|v| v.get("layer_mix").cloned())
        .map(|v| serde_json::from_value::<Event>(v).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(fades.len(), if linked { 3 } else { 0 });
    for (position, fade) in events.iter().zip(&fades) {
        assert!(fade.applied && fade.valid());
        assert_eq!(
            (position.sample_48k, position.duration_ms),
            (fade.sample_48k, fade.fade_ms)
        );
    }
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(
        record.lost == 0
            && record.recordings.len() == 1
            && record.recordings[0].complete
            && record.recording_runs[0].clean
    );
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
            linked,
        ));
    }
    outputs.push(check(
        Path::new(&record.recordings[0].path),
        0,
        rate,
        studio,
        true,
        times,
        linked,
    ));
    json!({"memory":memory,"fps":rate.fps(),"studio":studio,"samples_48k":times,"events":events.len(),"fade_events":fades.len(),"same_connections":true,"history_redacted":true,"outputs":outputs})
}

#[test]
#[ignore = "packaged worker, two FFmpeg receivers and clean MP4"]
fn live_placement_batch_matches_masked_frames_and_clean_audio() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        eprintln!(
            "Placement output evidence {}",
            trial(rate, studio, false, false)
        );
    }
}

#[test]
#[ignore = "packaged worker, two local RTMP receivers and clean MP4"]
fn linked_placement_matches_opacity_and_bounds_on_every_decoded_frame() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        eprintln!(
            "Linked placement evidence {}",
            trial(rate, studio, true, false)
        );
    }
}

#[test]
#[ignore = "packaged worker, two local RTMP receivers and clean MP4"]
fn layout_memory_reverses_a_move_and_recalls_its_destination_on_every_output() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        eprintln!("Layout memory evidence {}", trial(rate, studio, true, true));
    }
}
