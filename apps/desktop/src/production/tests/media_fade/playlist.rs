//! Run a saved version-three playlist, including a transition and a manual
//! override. The two scenes share one generated test tone.
use super::*;
use crate::production::playlist::preset::Preset;

fn verify(samples: &[i16], origin: u64, lane: usize, events: &[Event]) -> Value {
    let rms = |at: u64| {
        let mid = (at - origin) as usize;
        let data = &samples[mid - 1920..mid + 1920];
        (data.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / data.len() as f64).sqrt()
    };
    let reference = rms(events[0].sample_48k - 12000);
    assert!(reference > 1200.);
    let mut points = vec![];
    let mut worst = 0_f64;
    for e in events {
        let offsets: &[u64] = if e.playlist.is_some() {
            &[200, 500, 950]
        } else {
            &[300]
        };
        for &ms in offsets {
            let at = e.sample_48k + ms * 48;
            let a = f64::from(e.from[lane]);
            let b = f64::from(e.to[lane].unwrap_or(e.from[lane]));
            let t = if e.fade_ms == 0 {
                1.
            } else {
                (ms as f64 / f64::from(e.fade_ms)).min(1.)
            };
            let expected = (a + (b - a) * t) / f64::from(FULL);
            let actual = rms(at) / reference;
            let error = (actual - expected).abs();
            worst = worst.max(error);
            assert!(
                error < 0.085,
                "lane {lane} sample {at} expected {expected} measured {actual}"
            );
            points.push([
                at,
                (expected * 10000.).round() as u64,
                (actual * 10000.).round() as u64,
            ]);
        }
    }
    json!({"lane":lane,"origin_48k":origin,"points":points,"max_error":worst,"samples":samples.len()})
}

fn run_list(rate: Rate) -> Value {
    let (dir, _, mut p) = prepare(&format!("playlist-fade-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let storage = dir.join("settings");
    fs::create_dir(&storage).unwrap();
    p.bind_room(1, &storage);
    let deck = source(&dir);
    let spec = Preset::playback(
        &deck.scenes,
        &[
            json!({"id":2,"hold":{"kind":"seconds","seconds":2},"transition":{"effect":"cut","duration_ms":0},
            "media_fade":{"fade_ms":600,"targets":{"stream":50,"recording":25,"monitor":100}}}),
            json!({"id":1,"hold":{"kind":"seconds","seconds":2},"transition":{"effect":"dissolve","duration_ms":400},
            "media_fade":{"fade_ms":800,"targets":{"stream":100,"recording":75,"monitor":0}}}),
        ],
    );
    p.store_playlist(spec.clone(), &deck.scenes).unwrap();
    p.bind_room(1, &storage);
    assert_eq!(p.playlist_copy(&deck.scenes).unwrap(), spec);
    let mut desk = PlacementDesk::with_deck(&background::root(), deck);
    ready(&mut desk);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    p.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    p.profile.rate = rate;
    p.open = true;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut p, &desk.editor);
    let before = wait(active(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    let monitor = subscribe(active(&p), session);
    assert_eq!(before["scene"]["playlist_fade_version"], 1);
    // A valid list reviewed against a different gain revision must never arm.
    let stale = json!({"command":"start_playlist","playlist":{
        "expected":before["scene"]["version"],"prior":0,"automatic":0,"rounds":1,
        "gate":before["standby"]["revision"],"fade_revision":1,
        "items":[{"scene":desk.editor.ready().unwrap(),"captures":{},
            "transition":{"effect":"cut","duration_ms":0},
            "hold":{"kind":"seconds","seconds":2},
            "media_fade":{"fade_ms":100,"targets":{"recording":0}}}]
    }});
    assert_eq!(
        active(&p).fixture_command(stale).unwrap_err(),
        "素材音量或备用状态已变化，请核对后重试"
    );
    thread::sleep(Duration::from_millis(560));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
        preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"])
    };
    for button in ["场景轮播", "核对轮播…", "确认开始轮播"] {
        click(&mut p, &mut desk, button);
    }
    let initial = wait(active(&p), |s| {
        s["scene"]["version"] == 1 && s["scene"]["playlist"]["ready"] == true
    });
    let first = received(&p, 1);
    assert_eq!(first.to, [Some(500000), Some(250000), Some(FULL)]);
    assert_eq!(first.playlist.unwrap().index, 1);
    let id = initial["scene"]["playlist"]["event"]["run"]
        .as_u64()
        .unwrap();
    click(&mut p, &mut desk, "暂停轮播");
    let paused = wait(active(&p), |s| s["scene"]["playlist"]["paused"] == true);
    thread::sleep(Duration::from_millis(1180));
    for button in ["素材淡变", "立即", "推流降至 25%", "应用素材淡变"] {
        click(&mut p, &mut desk, button);
    }
    let manual = received(&p, 2);
    assert!(manual.playlist.is_none());
    assert_eq!(manual.fade_ms, 0);
    assert_eq!(manual.to, [Some(250000), None, None]);
    assert_eq!(manual.from, [500000, 250000, FULL]);
    assert_eq!(
        active(&p).state().snapshot["scene"]["playlist"]["remaining_ms"],
        paused["scene"]["playlist"]["remaining_ms"]
    );
    thread::sleep(Duration::from_millis(520));
    click(&mut p, &mut desk, "素材淡变");
    click(&mut p, &mut desk, "继续轮播");
    wait(active(&p), |s| s["scene"]["playlist"]["paused"] == false);
    let second = received(&p, 3);
    assert_eq!(second.to, [None, Some(750000), Some(0)]);
    assert_eq!(second.from[0], 250000);
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(2820));
    let mut p = background::reopen(&mut desk.editor);
    let final_state = wait(active(&p), |s| {
        s["scene"]["playlist"]["event"]["phase"] == "complete"
    });
    assert_eq!(final_state["session_id"], session);
    assert_eq!(final_state["scene"]["version"], 4);
    thread::sleep(Duration::from_millis(1350));
    let done = active(&p).state().snapshot;
    assert_eq!(done["media_fade"]["revision"], 5);
    assert_eq!(done["media_fade"]["manual"], json!([2, 0, 0]));
    for (i, v) in [250000, 750000, 0].into_iter().enumerate() {
        assert_eq!(done["media_fade"]["lanes"][i]["current"], v);
    }
    for i in 0..2 {
        assert_eq!(
            before["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let (start, pcm) = monitor.join().unwrap();
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
    let rows = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    let events = rows
        .iter()
        .filter_map(|v| v.get("media_fade").cloned())
        .map(|v| serde_json::from_value::<Event>(v).unwrap())
        .collect::<Vec<_>>();
    let times = |phase: &str| {
        rows.iter()
            .filter(|r| r["playlist"]["phase"] == phase)
            .map(|r| r["playlist"]["sample_48k"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    let starts = times("triggered");
    let ends = times("applied");
    assert_eq!(events.len(), 5);
    assert_eq!(&events[..3], &[first, manual, second]);
    assert_eq!((starts.len(), ends.len()), (4, 4));
    for (i, e) in events.iter().filter(|e| e.playlist.is_some()).enumerate() {
        let origin = e.playlist.unwrap();
        assert!(e.valid() && e.outcome == Outcome::Applied);
        assert_eq!(origin.run, id);
        assert_eq!(origin.index, 1 + (i % 2) as u32);
        assert_eq!(origin.round, 1 + (i / 2) as u64);
        assert_eq!(e.sample_48k, starts[i]);
        assert_eq!(ends[i] - starts[i], if i % 2 == 0 { 0 } else { 19200 });
        if i > 0 {
            assert!(e.to[0].is_none());
            assert_eq!(e.from[0], 250000);
        }
    }
    let origin = |i: usize| {
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        measure_file(&dir.join("wide.flv"), |data| {
            verify(data, origin(0), 0, &events)
        }),
        measure_file(&dir.join("tall.flv"), |data| {
            verify(data, origin(1), 0, &events)
        }),
        measure_file(&files[0], |data| verify(data, 0, 1, &events)),
        verify(&pcm, start, 2, &events),
    ];
    json!({"fps":rate.fps(),"starts":starts,"ends":ends,"events":events,"outputs":outputs,
        "stale_launch_rejected":true,"pause_verified":true,"same_connections":true,"reattached":true,"manual_revision":2,"preset_round_trip":true})
}

#[test]
#[ignore = "packaged studio, two loopback receivers, FFmpeg, software monitor and playlist"]
fn playlist_fades_start_on_the_first_frame_and_keep_manual_control() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Playlist fade evidence {}", run_list(rate));
    }
}
