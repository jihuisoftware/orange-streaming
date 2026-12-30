//! Real desktop controls and synthetic output. Each case has a private
//! studio profile, local FFmpeg receivers and a bounded shutdown wait.
use super::*;

fn completed(panel: &mut Panel) {
    let until = Instant::now() + Duration::from_secs(24);
    loop {
        let view = current(panel).state();
        if let Some(result) = view.result {
            assert_eq!(result, Ok(()));
            assert!(view.playlist_ended && !view.timer_ended);
            break;
        }
        assert!(Instant::now() < until, "no clean playlist end");
        thread::sleep(Duration::from_millis(30));
    }
    drop(panel.active.take());
}

fn ended(session: &str) -> Vec<Value> {
    let root = background::root();
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        if let Some(reason) = orange_sessions::background::clean_reason(&root, 1, session).unwrap()
        {
            assert_eq!(reason, "playlist_stop");
            break;
        }
        assert!(Instant::now() < until, "missing playlist end receipt");
        thread::sleep(Duration::from_millis(45));
    }
    assert!(!orange_sessions::background::ended_cleanly(&root, 2, session).unwrap());
    let trace = events(session);
    assert_eq!(trace.last().unwrap()["phase"], "stopping");
    trace
}

#[test]
#[ignore = "packaged worker, temporary studio and recording only"]
fn operator_reviews_cancels_then_ends_at_the_last_timed_hold() {
    let (dir, mut editor, mut p) = prepare("finish-controls");
    p.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|v| v.animation_time = 0.);
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["studio-check"])
    };
    click(&mut p, &mut editor, "场景轮播");
    click(&mut p, &mut editor, "添加当前预览");
    begin(&mut p, &editor);
    let before = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
    });
    let id = before["session_id"].as_str().unwrap();
    assert_eq!(before["scene"]["playlist_finish"], true);
    for label in [
        "核对轮播…",
        "本次轮播末项播完后自动下播",
        "返回编辑",
        "核对轮播…",
        "确认开始轮播",
    ] {
        click(&mut p, &mut editor, label);
    }
    let default = wait(current(&p), |s| phase(s) == "complete");
    assert!(state(&default)["event"]["finish_after"].is_null());
    for label in [
        "核对轮播…",
        "本次轮播末项播完后自动下播",
        "确认轮播并自动下播",
    ] {
        click(&mut p, &mut editor, label);
    }
    let final_item = wait(current(&p), |s| phase(s) == "final_hold");
    assert_eq!(
        state(&final_item)["remaining_ms"]
            .as_u64()
            .unwrap()
            .div_ceil(1000),
        10
    );
    assert!(playlist::summary(&final_item).unwrap().contains("自动下播"));
    let stale = command(&final_item, "keep_live");
    click(&mut p, &mut editor, "暂停轮播");
    let paused = wait(current(&p), |s| phase(s) == "paused");
    let held = state(&paused)["remaining_ms"].clone();
    thread::sleep(Duration::from_millis(600));
    assert_eq!(state(&current(&p).state().snapshot)["remaining_ms"], held);
    click(&mut p, &mut editor, "取消自动下播");
    let kept = wait(current(&p), |s| phase(s) == "complete");
    assert!(state(&kept)["event"]["finish_after"].is_null());
    let mut last = cut(&slide(9, [80, 80, 190]), 2);
    last["transition"] = json!({"effect":"dissolve","duration_ms":400});
    let mut request = start(&kept, vec![last], 1);
    request["playlist"]["finish_after"] = json!({"kind":"seconds","seconds":2});
    current(&p).fixture_command(request.clone()).unwrap();
    assert!(current(&p).fixture_command(request).is_err());
    let armed = wait(current(&p), |s| phase(s) == "final_hold");
    assert!(current(&p).fixture_command(stale).is_err());
    let entry = state(&armed)["event"]["sample_48k"].as_u64().unwrap();
    completed(&mut p);
    let trace = ended(id);
    assert!(trace.iter().any(|e| e["phase"] == "keep_live"));
    let trigger = trace
        .iter()
        .rev()
        .find(|e| e["phase"] == "triggered")
        .unwrap()["sample_48k"]
        .as_u64()
        .unwrap();
    assert_eq!(entry - trigger, 19200);
    let stop = trace.last().unwrap()["sample_48k"].as_u64().unwrap();
    assert_eq!(stop - entry, 96000);
    assert_eq!(movies(&dir).len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"review_reset":true,"default_kept_live":true,
        "paused":true,"disarmed":true,"stale_rejected":true,"duplicate_rejected":true,
        "transition_samples":entry-trigger,"final_hold_samples":stop-entry,"reason":"playlist_stop","recording_sealed":true});
    eprintln!("Playlist controls evidence {report}");
}

#[test]
#[ignore = "packaged media worker and isolated local recording"]
fn session_timer_still_ends_a_paused_final_hold() {
    let (_dir, editor, mut p) = prepare("finish-timer");
    p.open = true;
    begin(&mut p, &editor);
    let run = current(&p);
    let before = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
    });
    let id = before["session_id"].as_str().unwrap();
    let mut request = start(&before, vec![cut(&slide(8, [40, 180, 15]), 30)], 1);
    request["playlist"]["finish_after"] = json!({"kind":"seconds","seconds":30});
    run.fixture_command(request).unwrap();
    let held = wait(run, |s| phase(s) == "final_hold");
    run.fixture_command(command(&held, "pause")).unwrap();
    wait(run, |s| state(s)["paused"] == true);
    run.fixture_command(json!({"command":"set_end_timer","edit":{"expected":0,"change":{"operation":"arm","seconds":3}}})).unwrap();
    let timeout = Instant::now() + Duration::from_secs(20);
    loop {
        let final_state = run.state();
        if let Some(result) = final_state.result {
            result.unwrap();
            assert!(final_state.timer_ended && !final_state.playlist_ended);
            break;
        }
        assert!(Instant::now() < timeout);
        thread::sleep(Duration::from_millis(50));
    }
    drop(p.active.take());
    assert_eq!(
        orange_sessions::background::clean_reason(&background::root(), 1, id)
            .unwrap()
            .as_deref(),
        Some("timer_stop")
    );
    let trace = events(id);
    assert_eq!(trace.last().unwrap()["phase"], "ended");
    assert!(trace.iter().all(|e| e["phase"] != "stopping"));
    eprintln!(
        "Timer priority evidence {{\"reason\":\"timer_stop\",\"paused\":true,\"recording_sealed\":true}}"
    );
}

fn inspect(file: &Path, rate: Rate, first: u64, second: u64, stop: u64, silent: bool) -> Value {
    let decode = |args: &[&str]| {
        let out = Command::new(
            path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)),
        )
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(args)
        .arg("-")
        .output()
        .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    let step = rate.samples() as u64;
    let video = decode(&[
        "-an",
        "-vf",
        "scale=8:8:flags=area",
        "-pix_fmt",
        "rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
    ]);
    let frames = video.as_chunks::<192>().0;
    assert_eq!(
        frames.len() as u64,
        stop / step,
        "frame count in {}",
        file.display()
    );
    for (i, pixels) in frames.iter().enumerate() {
        let t = i as u64 * step;
        let c = if t < first {
            0
        } else if t < second {
            2
        } else {
            1
        };
        assert!(
            pixels
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[c] > 180 && p[(c + 1) % 3] < 65 && p[(c + 2) % 3] < 65),
            "unexpected frame {i}"
        );
    }
    let audio = decode(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let samples = audio.as_chunks::<2>().0;
    assert_eq!(
        samples.len() as u64,
        stop.div_ceil(1024) * 1024,
        "AAC coverage in {}",
        file.display()
    );
    let level = |sample: &[u8; 2]| i16::from_le_bytes(*sample).unsigned_abs();
    if silent {
        let peak = samples.iter().map(level).max().unwrap();
        assert!(
            peak < 4,
            "recording-only audio reached the live final packet: {peak}"
        );
        return json!({"frames":frames.len(),"audio_samples":samples.len(),"silent_peak":peak});
    }
    let onset = samples.iter().position(|p| level(p) > 100).unwrap() as u64;
    let tail = samples.iter().rposition(|p| level(p) > 100).unwrap() as u64;
    let start_error = onset as i64 - second as i64;
    let end_error = tail as i64 - (second as i64 + 1923 * 48);
    if start_error.unsigned_abs() > 4800 || end_error.unsigned_abs() > 1024 {
        eprintln!(
            "Receiver audio boundary {} {start_error} {end_error}",
            rate.fps()
        );
    }
    assert!(
        onset.abs_diff(second) <= 4800 && tail.abs_diff(second + 1923 * 48) <= 1024,
        "audio {onset}..{tail}, expected {second}..{stop}"
    );
    assert!(
        samples[..second as usize - 4800]
            .iter()
            .all(|p| level(p) < 4)
    );
    json!({"frames":frames.len(),"audio_samples":samples.len(),"tone_start":onset,"tone_last":tail})
}

#[test]
#[ignore = "packaged workers, FFmpeg and two independent loopback receivers"]
fn trimmed_last_item_ends_both_senders_and_seals_the_recording() {
    for (rate, private) in [
        (Rate::Fps25, false),
        (Rate::Fps30, false),
        (Rate::Fps30, true),
    ] {
        let fps = rate.fps();
        let (dir, _, mut p) = prepare(&format!("finish-media-{fps}-{private}"));
        let mut deck = Deck::default();
        deck.scenes[0] = slide(1, [215, 30, 15]);
        let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
        let mut playlist = items(&dir, &background::root());
        playlist.truncate(2);
        playlist[0]["hold"]["seconds"] = 3.into();
        let mut last: Scene = serde_json::from_value(playlist[1]["scene"].clone()).unwrap();
        if let Input::Media { clip } = &mut last.layers[0].input {
            clip.sends.stream = !private;
            clip.trim = orange_program::scene::media::Trim {
                start_ms: 220,
                end_ms: Some(2143),
            };
        }
        playlist[1]["scene"] = json!(last);
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = ports
            .each_ref()
            .map(|p| p.local_addr().unwrap().to_string());
        drop(ports);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        p.profile.rate = rate;
        p.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        begin(&mut p, &editor);
        let original = wait(current(&p), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        let id = original["session_id"].as_str().unwrap();
        let mut request = start(&original, playlist, 1);
        request["playlist"]["finish_after"] = json!({"kind":"media_end","layer":1});
        current(&p).fixture_command(request).unwrap();
        let before = wait(current(&p), |s| {
            phase(s) == "ready" && s["scene"]["version"] == 1
        });
        assert_eq!(state(&before)["event"]["finish_after"]["layer"], 1);
        let _cleanup = background::Cleanup;
        background::detach(&mut p);
        drop(p);
        let rejoined = rate == Rate::Fps30;
        if rejoined {
            let mut p = background::reopen(&mut editor);
            let restored = wait(current(&p), |s| phase(s) == "final_hold");
            assert_eq!(restored["session_id"], id);
            assert!(playlist::summary(&restored).unwrap().contains("自动下播"));
            for i in 0..2 {
                assert_eq!(
                    original["destinations"][i]["connection"],
                    restored["destinations"][i]["connection"]
                );
            }
            completed(&mut p);
        }
        let trace = ended(id);
        finish(&mut wide);
        finish(&mut tall);
        assert_eq!(trace.len(), 10, "{trace:?}");
        let phases = trace
            .iter()
            .map(|e| e["phase"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            phases,
            [
                "loading",
                "ready",
                "triggered",
                "applied",
                "loading",
                "ready",
                "triggered",
                "applied",
                "final_hold",
                "stopping"
            ]
        );
        let first = trace[2]["sample_48k"].as_u64().unwrap();
        let second = trace[6]["sample_48k"].as_u64().unwrap();
        let stop = trace[9]["sample_48k"].as_u64().unwrap();
        let step = rate.samples() as u64;
        assert_eq!(second - first, 3 * 48000);
        assert_eq!(stop - second, (1923u64 * 48).div_ceil(step) * step);
        let files = movies(&dir);
        assert_eq!(files.len(), 1);
        let outputs = [dir.join("wide.flv"), dir.join("tall.flv"), files[0].clone()]
            .map(|p| inspect(&p, rate, first, second, stop, private && p != files[0]));
        let report = json!({"version":env!("CARGO_PKG_VERSION"),"fps":fps,"background":true,"rejoined":rejoined,"recording_only_audio":private,"trim_ms":[220,2143],
            "first":first,"second":second,"stop":stop,"events":phases,"outputs":outputs,"reason":"playlist_stop","recording_sealed":true});
        eprintln!("Playlist end evidence {report}");
    }
}
