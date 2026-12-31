//! Two independent deadlines. The desktop can exit between the two, and
//! neither stream may need a new connection when the recorder closes.
use super::*;

pub(super) fn edit(run: u64, expected: u64, change: Change) -> Value {
    json!({"command":"set_recording_timer","edit":{"run":run,"timer":Edit{expected,change}}})
}
pub(super) fn media(file: &std::path::Path) -> Value {
    let bin =
        |tool: &str| path("FFMPEG_BIN").join(format!("{tool}{}", std::env::consts::EXE_SUFFIX));
    let probe = Command::new(bin("ffprobe"))
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=codec_type,dts_time",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let data: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let times = |kind: &str| {
        data["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["codec_type"] == kind)
            .map(|p| p["dts_time"].as_str().unwrap().parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    };
    let video = times("video");
    let audio = times("audio");
    // Keep the last media measurement even if the cadence assertion fails.
    // Only fixed labels and numbers are suitable for public CI annotations.
    let track = match file.file_stem().and_then(|s| s.to_str()) {
        Some("wide") => "wide",
        Some("tall") => "tall",
        Some("late") => "relay",
        _ => "local",
    };
    let stats = |t: &[f64], step: f64| {
        let end = t.last().map_or(0., |last| last + step);
        let error = t
            .windows(2)
            .map(|p| (p[1] - p[0] - step).abs())
            .fold(0., f64::max);
        (end, error)
    };
    let (v, video_error) = stats(&video, 1. / 25.);
    let (a, audio_error) = stats(&audio, 1024. / 48000.);
    println!(
        "Timer track {track} {} {} {:.0} {:.0} {:.0}",
        video.len(),
        audio.len(),
        video_error * 1e6,
        audio_error * 1e6,
        (v - a) * 1e6
    );
    assert!(video.len() > 40 && audio.len() > 40);
    assert!(video.iter().chain(&audio).all(|t| t.is_finite()));
    assert!(video_error < 0.0011 && audio_error < 0.0011);
    assert!((v - a).abs() < 0.055, "video {v} audio {a}");
    let decoded = Command::new(bin("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    json!({"frames":video.len(),"audio_packets":audio.len(),"video_end_ms":(v*1000.).round() as i64,"audio_end_ms":(a*1000.).round() as i64})
}

#[test]
#[ignore = "packaged worker, disposable studio and two FFmpeg receivers"]
fn detached_recording_timer_closes_only_the_file_and_preserves_both_publishers() {
    let (dir, mut editor, mut p) = prepare("timed-recording");
    let listeners = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let addrs = listeners
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(listeners);
    let mut wide = listen(&dir, &addrs[0], "wide");
    let mut tall = listen(&dir, &addrs[1], "tall");
    p.destinations = vec![
        destination(&addrs[0], Canvas::Landscape),
        destination(&addrs[1], Canvas::Portrait),
    ];
    p.open = true;
    p.timer.arm(60);
    begin(&mut p, &editor);
    let before = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1750
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    assert_eq!(ticket(&before).revision, 1);
    assert_eq!(before["recording"]["stop_timer"]["revision"], 0);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let press = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["studio-check"])
    };
    press(&mut p, &mut editor, "定时停录");
    p.record_timer.arm(30);
    press(&mut p, &mut editor, "设置停录倒计时");
    assert_eq!(
        current(&p).state().snapshot["recording"]["stop_timer"]["revision"],
        0
    );
    press(&mut p, &mut editor, "确认定时停录");
    wait(current(&p), |s| {
        s["recording"]["stop_timer"]["revision"] == 1
    });
    press(&mut p, &mut editor, "取消停录定时");
    press(&mut p, &mut editor, "确认取消停录定时");
    let cleared = wait(current(&p), |s| {
        s["recording"]["stop_timer"]["revision"] == 2
    });
    assert!(cleared["recording"]["stop_timer"]["remaining_ms"].is_null());
    let run = current(&p);
    let arm = edit(1, 2, Change::Arm { seconds: 20 });
    assert_eq!(
        run.fixture_command(arm.clone()).unwrap()["recording_timer_revision"],
        3
    );
    assert!(run.fixture_command(arm).is_err());
    assert!(run.fixture_command(edit(2, 3, Change::Cancel)).is_err());
    wait(run, |s| s["recording"]["stop_timer"]["revision"] == 3);
    p.record_timer.arm(4);
    press(&mut p, &mut editor, "重设停录时间");
    press(&mut p, &mut editor, "确认定时停录");
    let armed = wait(current(&p), |s| {
        s["recording"]["stop_timer"]["revision"] == 4
    });
    assert!(
        armed["recording"]["stop_timer"]["remaining_ms"]
            .as_u64()
            .unwrap()
            > 2500
    );
    let cleanup = background::Cleanup;
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(5200));
    let mut live = background::reopen(&mut editor);
    let ended = wait(current(&live), |s| s["recording"]["state"] == "stopped");
    assert_eq!(ended["recording"]["timer_elapsed"], true);
    assert_eq!(ended["session_id"], session);
    assert_eq!(ticket(&ended).revision, 1);
    assert!(ticket(&ended).remaining_ms.unwrap() < ticket(&before).remaining_ms.unwrap());
    for i in 0..2 {
        let d = &ended["destinations"][i];
        assert_eq!(d["connection"], before["destinations"][i]["connection"]);
        assert_eq!(d["state"], "sending");
    }
    assert!(
        current(&live)
            .fixture_command(edit(1, 4, Change::Cancel))
            .is_err()
    );
    stop(&mut live);
    drop(cleanup);
    finish(&mut wide);
    finish(&mut tall);
    let r = orange_sessions::record(&root(), 1, session).unwrap();
    assert_eq!(r.lost, 0);
    assert_eq!(r.recordings.len(), 1);
    assert!(r.recordings[0].complete);
    assert_eq!(r.outputs.len(), 2);
    assert!(
        r.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0 && o.interruptions.is_empty())
    );
    let mut raw = Vec::new();
    orange_sessions::export(&root(), 1, session, &mut raw).unwrap();
    let text = String::from_utf8(raw).unwrap();
    for private in [
        "studio-check",
        "stream_key",
        "127.0.0.1",
        "control_token",
        "timed-recording",
    ] {
        assert!(!text.contains(private));
    }
    let events = text
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter(|r| r["kind"] == "recording_timer")
        .map(|r| r["recording_timer"].clone())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 5);
    for (i, kind) in ["armed", "cancelled", "armed", "armed", "elapsed"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(events[i]["run"], 1);
        assert_eq!(events[i]["timer"]["action"]["kind"], kind);
        assert_eq!(events[i]["timer"]["revision"], (i + 1).min(4));
    }
    let ms = events[4]["timer"]["elapsed_ms"].as_i64().unwrap()
        - events[3]["timer"]["elapsed_ms"].as_i64().unwrap();
    assert!((3998..=4500).contains(&ms));
    let local = media(&movies(&dir)[0]);
    let streams = ["wide.flv", "tall.flv"].map(|file| media(&dir.join(file)));
    for s in &streams {
        assert!(
            s["video_end_ms"].as_i64().unwrap() > local["video_end_ms"].as_i64().unwrap() + 800
        );
    }
    println!(
        "Recording deadline evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"elapsed_ms":ms,"timer_events":events,"detached":true,"local":local,"streams":streams,"connections_preserved":true,"end_timer_preserved":true})
    );
}

#[test]
#[ignore = "packaged external relay and a late local publisher"]
fn recording_deadline_while_waiting_does_not_close_the_relay_or_record_a_late_input() {
    let (dir, editor, mut p) = prepare("timer-before-ingest");
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let mut receiver = listen(&dir, &addr, "late");
    p.external = true;
    p.destinations.push(destination(&addr, Canvas::Landscape));
    begin(&mut p, &editor);
    let run = current(&p);
    let before = wait(run, |s| {
        s["source"] == "idle" && s["recording"]["state"] == "waiting_keyframe"
    });
    let (input, key) = run.input().unwrap();
    assert!(input.ip().is_loopback());
    // Relays use the normal control queue, including while there is no
    // upstream. They never hold the local scene operator connection.
    run.send(edit(1, 0, Change::Arm { seconds: 2 }));
    wait(run, |s| s["recording"]["stop_timer"]["revision"] == 1);
    let stopped = wait(run, |s| s["recording"]["state"] == "stopped");
    assert_eq!(stopped["recording"]["timer_elapsed"], true);
    assert_eq!(stopped["source"], "idle");
    assert_eq!(stopped["recording"]["parts"], 0);
    let mut target = destination(&input.to_string(), Canvas::Landscape);
    target.key = key.into();
    let (_, sender_editor, mut sender) = prepare("late-publisher");
    sender.room_id = 2;
    sender.destinations.push(target);
    begin(&mut sender, &sender_editor);
    let after = wait(run, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["ingest"]["video_packets"].as_u64().unwrap_or(0) > 75
    });
    assert_eq!(after["recording"]["state"], "stopped");
    assert_eq!(after["session_id"], before["session_id"]);
    stop(&mut sender);
    stop(&mut p);
    finish(&mut receiver);
    assert!(movies(&dir).is_empty());
    let r = orange_sessions::record(&root(), 1, before["session_id"].as_str().unwrap()).unwrap();
    assert!(r.recordings.is_empty());
    assert_eq!(r.outputs[0].connections.total, 1);
    println!(
        "Idle recording deadline {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"files":0,"published_after_expiry":true,"receiver":media(&dir.join("late.flv"))})
    );
}
