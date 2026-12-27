//! Isolated native programme. Read the progress bar and glyph colour in
//! decoded frames without using the compositor as a reference.
#[path = "timers_live.rs"]
mod live;
use super::{
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    scene::{ImageStore, Input, Scene, playlist::Event, timer::Timer},
    video::{Profile, Rate},
};

fn countdown(id: u32, seconds: u32) -> Scene {
    let mut scene = Scene::new(id, format!("Countdown {id}"));
    scene.background = [0; 3];
    scene
        .add(Input::Timer {
            timer: Timer {
                countdown: Some(seconds),
                size: 156,
                warning_seconds: 2,
                warning_rgb: [255, 30, 30],
                ..Default::default()
            },
        })
        .unwrap();
    scene
}

fn check(
    path: &Path,
    origin: u64,
    portrait: bool,
    rate: Rate,
    starts: [u64; 3],
    stop: u64,
) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let packets = packets(path, "v");
    let pixels = decode(
        path,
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
    assert_eq!(pixels.len(), packets.len() * w * h * 3);
    let step = rate.samples() as u64;
    let mut counts = [0usize; 9];
    let mut reference = None;
    let mut max_error = 0f64;
    let mut blank = 0;
    let mut previous = None;
    for (p, image) in packets.iter().zip(pixels.chunks_exact(w * h * 3)) {
        let t = (((seconds(p) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(t, last + step);
        }
        previous = Some(t);
        assert!(t < stop);
        let frame = image.as_chunks::<3>().0;
        let Some((index, begin)) = starts
            .iter()
            .enumerate()
            .rev()
            .find(|(_, start)| t >= **start)
        else {
            continue;
        };
        let elapsed = t - begin;
        let duration = [4, 3, 2][index];
        let passed = elapsed / 48000;
        if passed >= duration {
            assert_eq!(index, 0);
            assert!(frame.iter().all(|p| p[0] < 32));
            blank += 1;
            continue;
        }
        if elapsed < 19200 {
            continue;
        }
        let remaining = duration - passed;
        let n = [0, 4, 7][index] + passed as usize;
        counts[n] += 1;
        let lit = frame.iter().filter(|v| v[0] > 170).count();
        let white = frame
            .iter()
            .filter(|v| v[0] > 170 && v[1] > 150 && v[2] > 150)
            .count();
        assert!(lit > 150, "no clock at sample {t}: {lit}");
        if remaining <= 2 {
            assert_eq!(white, 0, "warning at {t}");
        } else {
            assert!(white * 10 > lit * 8, "normal at {t}");
        }
        let filled = frame
            .chunks_exact(w)
            .rev()
            .map(|row| row.iter().filter(|c| c[0] > 155).count())
            .find(|width| *width >= 4)
            .unwrap();
        let total = *reference.get_or_insert(filled);
        assert!(total > 40, "bar width {total}");
        let error = (filled as f64 / total as f64 - remaining as f64 / duration as f64).abs();
        assert!(
            error < 0.055,
            "at {t} width {filled}/{total} remaining {remaining}/{duration}"
        );
        max_error = max_error.max(error);
    }
    assert_eq!(previous, Some(stop - step));
    assert!(blank >= 4 && counts.iter().all(|n| *n >= 14));
    json!({"portrait":portrait,"frames":packets.len(),"samples_per_reading":counts,
        "bar_width_px":reference,"max_bar_fraction_error":max_error,"blank_after_automatic_take":blank,"last_sample":previous})
}

fn exercise(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let store = ImageStore::new(&profile);
    let file = root.join("timer.orange-scene");
    store.export_scene(&countdown(2, 4), &file).unwrap();
    let first = store.import_scene(&file).unwrap();
    assert_eq!(first, countdown(2, 4));
    let mut blank = Scene::new(1, "Before".into());
    blank.background = [0; 3];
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
        json!([
        {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
        {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Timers","actor_key":""},
            "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}}),
        true,
    );
    let initial = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|items| items.len() == 2 && items.iter().all(|t| t["state"] == "sending"))
    });
    let dissolve = json!({"effect":"dissolve","duration_ms":400});
    let take = json!({"command":"take_scene","session_id":ID,"scene":first,"expected":0,"transition":dissolve});
    assert_eq!(admin(&addr, take)["accepted"], 1);
    let active = wait(&addr, |s| s["scene"]["version"] == 1);
    let begin = active["scene"]["sample_48k"].as_u64().unwrap() - 19200;
    let slot = "c".repeat(32);
    let preload = json!({"command":"preload_scene","session_id":ID,"expected":1,"gate":0,"scene":blank,"slot":slot,"captures":{}});
    assert_eq!(admin(&addr, preload)["preloaded"], slot);
    wait(&addr, |s| {
        s["scene"]["countdowns"][0]["remaining_ms"]
            .as_u64()
            .is_some_and(|n| n < 2700)
    });
    let arm = json!({"command":"arm_scene","session_id":ID,"slot":slot,"scene":blank,"captures":{},
        "plan":{"expected":1,"prior":0,"gate":0,"trigger":{"kind":"countdown","layer":1,"seconds":4},
            "transition":{"effect":"cut","duration_ms":0}}});
    let mut wrong = arm.clone();
    wrong["plan"]["trigger"]["seconds"] = 3.into();
    assert!(admin(&addr, wrong)["error"].is_string());
    let ack = admin(&addr, arm);
    assert_eq!(ack["armed"], 1, "{ack}");
    let done = wait(&addr, |s| s["scene"]["version"] == 2);
    let event = &done["scene"]["automatic"]["event"];
    assert_eq!(event["phase"], "applied");
    let armed = event["armed_48k"].as_u64().unwrap();
    assert!(armed > begin + 48_000);
    assert_eq!(event["triggered_48k"], begin + 4 * 48000);
    assert_eq!(done["scene"]["sample_48k"], begin + 4 * 48000);
    std::thread::sleep(Duration::from_millis(240));
    let step = |id, seconds| {
        json!({"scene":countdown(id,seconds),"captures":{},"transition":dissolve,
        "hold":{"kind":"countdown","layer":1,"seconds":seconds}})
    };
    let request = json!({"command":"start_playlist","session_id":ID,"playlist":{"expected":2,"gate":0,
        "prior":0,"automatic":1,"rounds":1,"items":[step(3,3),step(4,2)],
        "finish_after":{"kind":"countdown","layer":1,"seconds":2}}});
    let mut stale = request.clone();
    stale["playlist"]["items"][0]["hold"]["seconds"] = 2.into();
    assert!(admin(&addr, stale)["error"].is_string());
    let ack = admin(&addr, request);
    assert_eq!(ack["playlist_run"], 1, "{ack}");
    let last = wait(&addr, |s| {
        s["scene"]["playlist"]["event"]["phase"] == "final_hold"
    });
    for (a, b) in initial["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .zip(last["destinations"].as_array().unwrap())
    {
        assert_eq!(a["connection"], b["connection"]);
        assert_eq!(b["state"], "sending");
    }
    wait_exit(&mut child);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    assert_eq!(
        orange_sessions::end_reason(&profile, ID).unwrap().unwrap(),
        "playlist_stop"
    );
    let mut journal = vec![];
    orange_sessions::export(&profile, 1, ID, &mut journal).unwrap();
    let trace: Vec<Event> = std::str::from_utf8(&journal)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let item: Value = serde_json::from_str(line).unwrap();
            (item["kind"] == "playlist")
                .then(|| serde_json::from_value(item["playlist"].clone()).unwrap())
        })
        .collect();
    assert!(
        trace
            .iter()
            .enumerate()
            .all(|(i, e)| e.valid() && e.revision == i as u64 + 1)
    );
    assert!(
        trace
            .windows(2)
            .all(|pair| pair[0].sample_48k <= pair[1].sample_48k)
    );
    assert_eq!(
        trace.last().unwrap().phase,
        orange_program::scene::playlist::Phase::Stopping
    );
    let triggers: Vec<_> = trace
        .iter()
        .filter(|e| e.phase == orange_program::scene::playlist::Phase::Triggered)
        .map(|e| e.sample_48k)
        .collect();
    assert_eq!(triggers.len(), 2, "{trace:?}");
    let stop = trace.last().unwrap().sample_48k;
    assert_eq!(triggers[1] - triggers[0], 3 * 48000);
    assert_eq!(stop - triggers[1], 2 * 48000);
    let starts = [begin, triggers[0], triggers[1]];
    let mut receivers = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let dest = initial["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == ["wide", "tall"][i])
            .unwrap();
        receivers.push(check(
            &root.join(format!("out{i}.flv")),
            dest["source_origin_ms"].as_u64().unwrap(),
            i == 1,
            rate,
            starts,
            stop,
        ));
    }
    let recording = check(
        Path::new(&record.recordings[0].path),
        0,
        false,
        rate,
        starts,
        stop,
    );
    json!({"fps":rate.fps(),"round_trip":true,"starts_48k":starts,"armed_48k":armed,"automatic_trigger_48k":event["triggered_48k"],
        "stale_countdowns_rejected":true,"same_connections":true,"stop_48k":stop,"reason":"playlist_stop","receivers":receivers,"recording":recording})
}

#[test]
#[ignore = "packaged worker, native encoding, FFmpeg and local loopback receivers"]
fn programme_clocks_trigger_exact_takes_and_confirmed_playlist_end() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = exercise(rate);
        eprintln!("Scene timer evidence {report}");
    }
}
