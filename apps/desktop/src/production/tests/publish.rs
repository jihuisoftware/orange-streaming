use super::*;
use crate::publish_target::{endpoint, ready, split_publish_url};
use orange_credentials::rtmps::TrustAnchor;
use std::sync::{Arc, atomic::Ordering};
#[path = "../../../../../tools/test-support/rtmps.rs"]
mod gateway;

#[test]
fn signed_addresses_preserve_private_bytes_and_reject_ambiguous_keys() {
    let url = "rtmps://[::1]:9443/studio/live/secret%2Fname?sig=a/b+z%2B&next=x?y";
    let (server, key) = split_publish_url(url).unwrap();
    assert_eq!(server, "rtmps://[::1]:9443/studio/live");
    assert_eq!(key, "secret%2Fname?sig=a/b+z%2B&next=x?y");
    assert_eq!(endpoint(&server).as_deref(), Some("RTMPS · [::1]:9443"));
    assert_eq!(
        endpoint("rtmp://example.test/live/private").as_deref(),
        Some("RTMP · example.test:1935")
    );
    assert!(ready("", "  RTMPS://example.test/private").is_err());
    assert!(ready("", "key?target=https://example.test").is_ok());
    for raw in [
        "https://private.test/live/key",
        "rtmp://private.test/secret",
        "rtmps://x:pwd@private.test/live/key",
        "rtmp://private.test/live/key#fragment",
        "rtmps://private.test/live/?secret",
        "rtmp://private.test/live/..",
        "rtmp://private.test/live/secret\nkey",
        "rtmp://private.test/live/secret\\key",
    ] {
        let issue = split_publish_url(raw).unwrap_err();
        assert!(!issue.contains("private") && !issue.contains("secret"));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "Windows rolling retention and packaged studio worker"]
fn studio_keep_button_excludes_the_active_file_from_rolling_expiry() {
    let (dir, mut editor, mut panel) = prepare("keep-current");
    panel.open = true;
    let recording = panel.recording.as_mut().unwrap();
    recording.keep_recent = Some(1);
    recording.segment_seconds = 2;
    begin(&mut panel, &editor);
    let before = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["parts"] == 1
            && s["recording"]["duration_ms"]
                .as_u64()
                .is_some_and(|v| v >= 380)
    });
    let first = std::path::PathBuf::from(before["recording"]["path"].as_str().unwrap());
    click(
        &egui::Context::default(),
        &mut panel,
        &mut editor,
        "保留本段 · 第 1 段",
    );
    let s = wait(panel.active.as_ref().unwrap(), |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed");
        r["parts"] == 4 && r["segment_video_ms"].as_u64().is_some_and(|ms| ms >= 470)
    });
    assert_eq!(s["recording"]["expired"], 1);
    let kept = &s["recording"]["protection"];
    assert_eq!(kept["count"], 1);
    assert_eq!(kept["pending"], 0);
    assert_eq!(kept["unconfirmed"], 0);
    assert_eq!(kept["last"], 1);
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 2);
    assert!(first.is_file());
    let h = orange_sessions::record(
        &background::root(),
        1,
        before["session_id"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(h.recordings.len(), 4);
    assert_eq!(h.recordings[0].path, first.to_string_lossy());
    assert!(h.recordings[0].kept && h.recordings[0].complete && !h.recordings[0].expired);
    assert!(h.recordings[1].expired && h.recordings[2].expired && !h.recordings[3].expired);
    println!(
        "Studio retention evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"pointer":true,"parts":4,"kept":[1],"expired":[2,3],"remaining":[1,4]})
    );
}

#[test]
#[ignore = "packaged worker and disposable recording-only studio"]
fn operator_splits_the_current_recording_without_stopping_the_programme() {
    exercise_split(false)
}

#[test]
#[ignore = "packaged worker, disposable recording-only studio and a second directory"]
fn studio_changes_directory_during_recording_only() {
    exercise_split(true)
}

#[test]
#[ignore = "packaged recording-only worker and two temporary directories"]
fn studio_arms_and_cancels_low_space_then_moves_while_detached() {
    let (dir, mut editor, mut panel) = prepare("move-background");
    let _cleanup = background::Cleanup;
    panel.open = true;
    panel.recording.as_mut().unwrap().segment_seconds = 3;
    begin(&mut panel, &editor);
    let before = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["ready"] == true
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 450
    });
    let session = before["session_id"].as_str().unwrap();
    let target = dir.join("private-auto-target");
    std::fs::create_dir(&target).unwrap();
    assert_eq!(before["recording"]["relocation"]["plans"], true);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let choose = |panel: &mut Panel, editor: &mut Editor, state: &Value, steps: &[&str]| {
        panel
            .record_move
            .select(Some(session), &state["recording"], target.clone());
        for label in steps {
            preload::click_in(&ctx, panel, editor, label, &[]);
        }
    };
    choose(
        &mut panel,
        &mut editor,
        &before,
        &["按剩余空间", "确认自动换目录"],
    );
    let armed = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["phase"] == "waiting"
    });
    let limit = armed["recording"]["relocation"]["plan"]["threshold_bytes"]
        .as_u64()
        .unwrap();
    assert_eq!(
        limit,
        (armed["recording"]["reserve_mib"].as_u64().unwrap() + 1024) * 1024 * 1024
    );
    assert_eq!(armed["recording"]["relocation"]["plan"]["due"], false);
    preload::click_in(&ctx, &mut panel, &mut editor, "取消自动换目录", &[]);
    let cancelled = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["phase"] == "cancelled" && s["recording"]["split"]["ready"] == true
    });
    assert!(movies(&target).is_empty());
    choose(
        &mut panel,
        &mut editor,
        &cancelled,
        &["按已录时长", "5 秒后换目录", "确认自动换目录"],
    );
    let timed = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["relocation"]["plan"]["trigger"]["seconds"] == 5
    });
    let part = timed["recording"]["parts"].as_u64().unwrap();
    let started = timed["recording"]["duration_ms"].as_u64().unwrap();
    background::detach(&mut panel);
    drop(panel);
    let start = Instant::now();
    while movies(&target).is_empty() {
        assert!(start.elapsed() < Duration::from_secs(18));
        thread::sleep(Duration::from_millis(100));
    }
    let mut panel = background::reopen(&mut editor);
    let done = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["phase"] == "complete"
            && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) > 540
    });
    assert_eq!(done["session_id"], session);
    let r = &done["recording"];
    assert_eq!(r["run"], timed["recording"]["run"]);
    assert_eq!(r["monitor_epoch"], timed["recording"]["monitor_epoch"]);
    assert!(r["duration_ms"].as_u64().unwrap() > started + 4800);
    assert!(r["split"]["from_part"].as_u64().unwrap() > part);
    assert!(r["relocation"]["plan"].is_null());
    assert_eq!(
        std::path::Path::new(r["path"].as_str().unwrap()).parent(),
        Some(target.as_path())
    );
    stop(&mut panel);
    let log = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert_eq!(log.recording_runs.len(), 1);
    assert!(log.recordings.iter().all(|r| r.complete));
    let count = |event: &str| {
        log.events
            .iter()
            .filter(|v| v.2 == "recording" && v.3 == event)
            .count()
    };
    for event in [
        "recording_move_space",
        "recording_split_cancelled",
        "recording_move_timed",
        "recording_move_complete",
    ] {
        assert_eq!(count(event), 1, "{event}");
    }
    let mut bytes = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut bytes).unwrap();
    assert!(
        !String::from_utf8(bytes)
            .unwrap()
            .contains("private-auto-target")
    );
    eprintln!(
        "Studio planned move evidence {}",
        json!({"limit_mib":limit/1024/1024,"time_armed_ms":started,"observed_after_ms":r["duration_ms"],"first_part":part,"switched_from":r["split"]["from_part"],"complete":log.recordings.len(),"detached":true,"one_run":true,"low_cancelled":true,"export_clean":true})
    );
}

#[cfg(windows)]
#[path = "../../../../../tools/test-support/lock-recording.rs"]
mod recording_lock;

#[cfg(windows)]
#[test]
#[ignore = "packaged studio, disposable MP4 recording and Windows file lock"]
fn studio_recovers_a_recording_in_the_background_after_storage_fault() {
    let (dir, mut editor, mut panel) = prepare("studio-storage-fault");
    let _cleanup = background::Cleanup;
    panel.open = true;
    panel.recording.as_mut().unwrap().segment_seconds = 5;
    begin(&mut panel, &editor);
    let initial = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["ready"] == true
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
    });
    let session = initial["session_id"].as_str().unwrap();
    let backup = dir.join("private-spare");
    std::fs::create_dir(&backup).unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let arm = |p: &mut Panel, e: &mut Editor, s: &Value| {
        p.record_move
            .select(Some(session), &s["recording"], backup.clone());
        for label in ["写盘故障时", "确认启用备用目录"] {
            preload::click_in(&ctx, p, e, label, &[]);
        }
        wait(p.active.as_ref().unwrap(), |s| {
            s["recording"]["relocation"]["plan"]["trigger"]["kind"] == "storage_fault"
        })
    };
    let first = arm(&mut panel, &mut editor, &initial);
    assert_eq!(first["recording"]["relocation"]["plan"]["due"], false);
    preload::click_in(&ctx, &mut panel, &mut editor, "取消备用目录", &[]);
    let cancelled = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["phase"] == "cancelled" && s["recording"]["split"]["ready"] == true
    });
    assert!(movies(&backup).is_empty());
    let confirmed = arm(&mut panel, &mut editor, &cancelled);
    let lock = recording_lock::lock_patch(&dir, &confirmed, 1);
    background::detach(&mut panel);
    drop(panel);
    let limit = Instant::now() + Duration::from_secs(14);
    while movies(&backup).is_empty() {
        assert!(Instant::now() < limit);
        thread::sleep(Duration::from_millis(75));
    }
    drop(lock);
    let mut reopened = background::reopen(&mut editor);
    let state = wait(reopened.active.as_ref().unwrap(), |s| {
        s["recording"]["relocation"]["recovery"]["resumed_part"] == 3
            && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) > 1100
    });
    assert_eq!(state["session_id"], session);
    assert_eq!(state["recording"]["run"], 1);
    assert_eq!(
        state["recording"]["relocation"]["recovery"]["cause"],
        "sync"
    );
    assert_eq!(state["recording"]["split"]["phase"], "complete");
    assert_eq!(state["recording"]["split"]["revision"], 3);
    assert_eq!(state["recording"]["state"], "recording");
    assert!(state["destinations"].as_array().unwrap().is_empty());
    stop(&mut reopened);
    let log = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.recordings.len(), 3);
    assert_eq!(log.recordings.iter().filter(|r| r.complete).count(), 2);
    assert_eq!(log.recording_runs.len(), 1);
    assert!(log.recording_runs[0].closed);
    let file = movies(&backup).pop().unwrap();
    let saved = orange_program::recording::recovery::inspect(&file).unwrap();
    assert!(saved.indexed && saved.frames >= 25 && saved.audio_packets > 35);
    let mut bytes = Vec::new();
    orange_sessions::export(&background::root(), 1, session, &mut bytes).unwrap();
    let output = String::from_utf8(bytes).unwrap();
    assert!(!output.contains("private-spare"));
    let reports: Vec<_> = output
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter_map(|row| row.get("recording_recovery").cloned())
        .collect();
    assert_eq!(
        reports,
        [state["recording"]["relocation"]["recovery"].clone()]
    );
    assert_eq!(reports[0]["requested_idr"], true);
    println!(
        "Studio storage backup {}",
        json!({"cancelled_then_armed":true,"detached":true,"one_run":true,"fault":"sync","resumed_part":3,"timing":reports[0],"backup_frames":saved.frames,"audio_packets":saved.audio_packets,"redacted":true})
    );
}

fn exercise_split(relocate: bool) {
    let (dir, mut editor, mut panel) = prepare(if relocate {
        "move-recording"
    } else {
        "split-recording"
    });
    panel.open = true;
    panel.recording.as_mut().unwrap().segment_seconds = 60;
    begin(&mut panel, &editor);
    let before = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["ready"] == true
            && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) >= 400
    });
    let ctx = egui::Context::default();
    let target = dir.join("new-location");
    if relocate {
        std::fs::create_dir(&target).unwrap();
        panel.record_move.select(
            before["session_id"].as_str(),
            &before["recording"],
            target.clone(),
        );
        preload::click_in(&ctx, &mut panel, &mut editor, "确认换目录续录", &[]);
    } else {
        click(&ctx, &mut panel, &mut editor, "新建录像分段");
    }
    let after = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["split"]["phase"] == "complete"
            && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) > 500
    });
    assert_eq!(after["recording"]["state"], "recording");
    assert_eq!(after["recording"]["parts"], 2);
    assert_eq!(after["recording"]["run"], before["recording"]["run"]);
    assert_eq!(after["session_id"], before["session_id"]);
    assert_eq!(
        after["recording"]["monitor_epoch"],
        before["recording"]["monitor_epoch"]
    );
    assert_ne!(after["recording"]["path"], before["recording"]["path"]);
    assert_eq!(after["scene"]["version"], before["scene"]["version"]);
    stop(&mut panel);
    if relocate {
        assert_eq!(movies(&dir).len(), 1);
        assert_eq!(movies(&target).len(), 1);
        assert_eq!(
            std::path::Path::new(after["recording"]["path"].as_str().unwrap()).parent(),
            Some(target.as_path())
        );
    } else {
        assert_eq!(movies(&dir).len(), 2);
    }
    let log = orange_sessions::record(
        &background::root(),
        1,
        before["session_id"].as_str().unwrap(),
    )
    .unwrap();
    assert!(log.recordings.len() == 2 && log.recordings.iter().all(|r| r.complete));
    println!(
        "{} {}",
        if relocate {
            "Studio move evidence"
        } else {
            "Split button evidence"
        },
        json!({"version":env!("CARGO_PKG_VERSION"),"recording_only":true,"pointer":true,
        "same_session":true,"same_run":true,"files":2,"durations_ms":log.recordings.iter().map(|r|r.duration_ms).collect::<Vec<_>>()})
    );
}

#[test]
#[ignore = "packaged worker and local FFmpeg receiver, no platform"]
fn button_skips_one_backoff_without_changing_recording() {
    let (dir, mut editor, mut panel) = prepare("manual-retry");
    panel.open = true;
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    panel
        .destinations
        .push(destination(&endpoint, Canvas::Landscape));
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let before = wait(run, |s| {
        s["destinations"][0]["retry_in_ms"]
            .as_u64()
            .is_some_and(|n| n > 3200)
    });
    assert_eq!(before["recording"]["state"], "recording");
    let mut receiver = listen(&dir, &endpoint, "retry");
    thread::sleep(Duration::from_millis(400));
    let prior = run.state().snapshot;
    let left = prior["destinations"][0]["retry_in_ms"].as_u64().unwrap();
    let start = Instant::now();
    preload::click_in(
        &egui::Context::default(),
        &mut panel,
        &mut editor,
        "立即重试",
        &["studio-check"],
    );
    let run = panel.active.as_ref().unwrap();
    let online = wait(run, |s| watch::connection(&s["destinations"][0]).is_some());
    let sent = start.elapsed().as_millis() as u64;
    assert!(sent < left, "{sent} ms versus {left} ms");
    let dest = &online["destinations"][0];
    assert!(dest["retry_ticket"].is_null());
    assert_eq!(
        dest["quality"]["retries"],
        prior["destinations"][0]["quality"]["retries"]
    );
    assert_eq!(watch::routes(&online)[0].status, watch::Status::Pending);
    let later = wait(run, |s| {
        s["destinations"][0]["quality"]["media_kbps"]
            .as_u64()
            .is_some_and(|r| r > 0)
    });
    assert_eq!(before["recording"]["run"], later["recording"]["run"]);
    assert_eq!(later["recording"]["state"], "recording");
    assert_eq!(later["destinations"][0]["connection"], dest["connection"]);
    stop(&mut panel);
    finish(&mut receiver);
    assert_eq!(movies(&dir).len(), 1);
    assert!(dir.join("retry.flv").metadata().unwrap().len() > 4096);
    println!(
        "Retry button {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"remaining_ms":left,"send_ms":sent,
        "recording_run":later["recording"]["run"],"platform_pending":true})
    );
}

#[test]
fn editing_server_drops_previous_key_before_the_next_review() {
    let ctx = egui::Context::default();
    let mut server = String::from("rtmps://first.test/live");
    let mut key = String::from("private-key");
    let mut note = String::new();
    for events in [vec![], vec![egui::Event::Text("x".into())]] {
        let _ = ctx.run(
            egui::RawInput {
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::publish_target::server_input(ui, &mut server, &mut key, &mut note)
                        .request_focus();
                });
            },
        );
        if note.is_empty() {
            assert!(key == "private-key");
        }
    }
    assert!(key.is_empty() && note.contains("重新填写"));
    assert!(orange_program::output::server_url(&server, &key).is_err());
}

fn click(ctx: &egui::Context, panel: &mut Panel, editor: &mut Editor, label: &str) {
    preload::click_in(
        ctx,
        panel,
        editor,
        label,
        &["private-value", "old-key", "sig=a/b", "private-key"],
    );
}

#[test]
fn a_pending_link_cannot_send_the_old_key_and_invalid_input_is_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = editor(dir.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.open = true;
    panel.destinations.push(Destination {
        server: "rtmps://old.test/live".into(),
        key: "old-key".into(),
        platform: Platform::Twitch,
        canvas: Canvas::Portrait,
        ..Default::default()
    });
    let frozen = panel.config(&editor, &nonce().unwrap()).unwrap();
    let mut report = Report::default();
    report.add("检查", Status::Pass, "测试");
    panel.review = Some(Review {
        frozen,
        rx: mpsc::channel().1,
        report: Some(report),
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    click(&ctx, &mut panel, &mut editor, "从完整推流地址填写目标 1");
    panel.destinations[0].combined = "https://bad.test/live/private-key".into();
    assert!(panel.config(&editor, &nonce().unwrap()).is_err());
    click(&ctx, &mut panel, &mut editor, "拆分并替换地址和推流码");
    assert!(panel.review.is_none());
    assert_eq!(panel.destinations[0].server, "rtmps://old.test/live");
    assert_eq!(panel.destinations[0].key, "old-key");
    assert!(!panel.destinations[0].combined.is_empty());
    click(&ctx, &mut panel, &mut editor, "取消填写");
    assert!(panel.destinations[0].combined.is_empty());
    assert_eq!(panel.destinations[0].key, "old-key");
    panel.destinations[0].combined = "rtmps://example.test:443/live/private-value?sig=a/b".into();
    click(&ctx, &mut panel, &mut editor, "拆分并替换地址和推流码");
    let cfg = panel.config(&editor, &nonce().unwrap()).unwrap();
    let dest = &cfg["destinations"][0];
    assert_eq!(dest["server"], "rtmps://example.test/live");
    assert_eq!(dest["stream_key"], "private-value?sig=a/b");
    assert_eq!(dest["canvas"], "portrait");
    assert_eq!(dest["platform"], "twitch");
    assert!(panel.destinations[0].combined.is_empty());
    assert!(panel.confirm(&editor, &ctx).is_err());
    click(&ctx, &mut panel, &mut editor, "仅录不推，保留目标");
}

#[test]
#[ignore = "temporary local CA, signed stream name, native RTMPS receiver, no platform or user device"]
fn signed_link_and_private_ca_work_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    gateway::authority(root, "fixture");
    gateway::authority(root, "unrelated");
    let id = gateway::identity(root, "server", "localhost", "fixture", "71");
    let wrong = gateway::identity(root, "wrong", "localhost", "unrelated", "72");
    let certs = Arc::new([id.clone(), wrong, id]);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let (inbox, receiver_editor, mut receiver) = prepare("signed-receiver");
    receiver.external = true;
    receiver.room_id = 2;
    let mut config = receiver
        .config(&receiver_editor, &nonce().unwrap())
        .unwrap();
    let signed = format!("{}?sig=a/b+z%2B&next=x?y", nonce().unwrap());
    config["stream_key"] = json!(signed);
    receiver.active =
        Some(worker::Run::start(receiver.exe.clone(), config, egui::Context::default()).unwrap());
    let input = receiver.active.as_ref().unwrap();
    wait(input, |s| s["source"] == "idle");
    let (addr, _) = input.input().unwrap();
    let gate = rt.block_on(gateway::Listener::open(&certs, addr));
    gate.mode.send(1).unwrap();
    let (dir, mut editor, mut panel) = prepare("signed-sender");
    panel.open = true;
    panel.destinations.push(Destination {
        canvas: Canvas::Portrait,
        ..Default::default()
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    click(&ctx, &mut panel, &mut editor, "从完整推流地址填写目标 1");
    panel.destinations[0].combined = format!("{}/{}", gate.server, signed);
    click(&ctx, &mut panel, &mut editor, "拆分并替换地址和推流码");
    assert!(panel.destinations[0].key == signed);
    let url = orange_program::output::server_url(&gate.server, &signed).unwrap();
    let ca = TrustAnchor::import(&url, &root.join("fixture.pem")).unwrap();
    let fingerprint = ca.fingerprint().unwrap();
    panel.destinations[0].trust_anchor = Some(ca);
    for invalid in [
        "rtmps://other.test/live",
        "rtmps://localhost:1/live",
        "rtmp://localhost/live",
    ] {
        panel.destinations[0].server = invalid.into();
        assert!(panel.config(&editor, &nonce().unwrap()).is_err());
    }
    panel.destinations[0].server = gate.server.clone();
    #[cfg(windows)]
    {
        (editor, panel) = saved::reopen(&dir, editor, panel, &[&signed, "sig=a/b"]);
    }
    panel.check(&editor, &ctx).unwrap();
    let r = panel.review.as_mut().unwrap();
    let report = r.rx.recv_timeout(Duration::from_secs(45)).unwrap().unwrap();
    assert!(report.ready() && !serde_json::to_string(&report).unwrap().contains(&signed));
    r.report = Some(report);
    assert!(gate.attempts.iter().all(|n| n.load(Ordering::SeqCst) == 0));
    click(&ctx, &mut panel, &mut editor, "确认开始录像与推流");
    let rejected = wait(panel.active.as_ref().unwrap(), |s| {
        s["destinations"][0]["error_kind"] == "tls_handshake"
            && s["recording"]["state"] == "recording"
    });
    assert!(!rejected.to_string().contains(&signed));
    assert!(gate.attempts[1].load(Ordering::SeqCst) > 0);
    assert_eq!(gate.media[1].load(Ordering::SeqCst), 0);
    gate.mode.send(0).unwrap();
    let live = wait(panel.active.as_ref().unwrap(), |s| {
        s["destinations"][0]["state"] == "sending"
    });
    assert!(!live.to_string().contains(&signed));
    let active = wait(input, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 7400
    });
    assert_eq!(active["ingest"]["connections"], 1);
    stop(&mut panel);
    wait(input, |s| s["source"] == "idle");
    stop(&mut receiver);
    assert_eq!(gate.attempts[0].load(Ordering::SeqCst), 1);
    assert_eq!(gate.media[0].load(Ordering::SeqCst), 1);
    let session = live["session_id"].as_str().unwrap();
    let log = orange_sessions::record(&background::root(), 1, session).unwrap();
    let target = &log.outputs[0];
    assert_eq!(target.ca_sha256.as_ref(), Some(&fingerprint));
    assert_eq!(target.canvas, "portrait");
    assert!(target.retries > 0);
    assert_eq!(target.connections.total, 1);
    let network = target.connections.recent[0].network.unwrap();
    assert!(!network.ipv6 && network.valid());
    assert_eq!(
        live["destinations"][0]["quality"]["network"],
        json!(network)
    );
    assert_eq!(gate.media[1].load(Ordering::SeqCst), 0);
    let mut diagnostic = Vec::new();
    orange_sessions::export(&background::root(), 1, session, &mut diagnostic).unwrap();
    let text = String::from_utf8(diagnostic).unwrap();
    for secret in [
        &signed[..],
        "sig=a/b",
        "localhost",
        "-----BEGIN",
        "fixture.pem",
    ] {
        assert!(!text.contains(secret));
    }
    let mut files = movies(&inbox);
    assert_eq!(files.len(), 1);
    let file = files.remove(0);
    let info = orange_program::recording::recovery::inspect(&file).unwrap();
    let sync = orange_capture::player::measure_sync(&file, |_| true).unwrap();
    assert!(info.indexed && info.frames > 125 && info.audio_packets > 200);
    assert!(sync.pairs.len() >= 5 && sync.missing == 0 && sync.abs_p95_ms <= 100.);
    let result = json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,"os":std::env::consts::OS,
        "saved_targets_reopened":cfg!(windows),
        "connections_before_confirm":0,"connections":1,"retries":target.retries,"frames":info.frames,
        "untrusted_application_sessions":gate.media[1].load(Ordering::SeqCst),
        "audio":info.audio_packets,"pairs":sync.pairs.len(),"abs_p95_ms":sync.abs_p95_ms,
        "canvas":target.canvas,"network":network,"signed_name_verified":true,"scoped_ca_verified":true,"redacted":true});
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    println!("Private RTMPS {result}");
}

// Render a full studio setup so the test also exercises the per-row
// controls, pending link guard and the normal key masking.
fn connection_labels(ctx: &egui::Context, panel: &mut Panel, editor: &mut Editor) -> String {
    let output = ctx.run(
        egui::RawInput {
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 1850.),
            )),
            ..Default::default()
        },
        |ctx| {
            assert!(panel.dock(ctx, editor, true));
            egui::CentralPanel::default().show(ctx, |_| {});
        },
    );
    let text = output
        .shapes
        .into_iter()
        .filter_map(|it| match it.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    for private in [
        "private-key",
        "private-value",
        "sig=a/b",
        "BEGIN CERTIFICATE",
    ] {
        assert!(!text.contains(private));
    }
    text
}
fn await_label(ctx: &egui::Context, panel: &mut Panel, editor: &mut Editor, label: &str) -> String {
    let end = std::time::Instant::now() + Duration::from_secs(16);
    loop {
        let text = connection_labels(ctx, panel, editor);
        if text.contains(label) {
            return text;
        }
        assert!(std::time::Instant::now() < end, "missing {label}");
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn route_test_requires_confirmation_and_cancels_on_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = editor(tmp.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = format!("rtmp://{}/live", listener.local_addr().unwrap());
    panel.open = true;
    panel.destinations.push(Destination {
        server: server.clone(),
        ..Default::default()
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let review = "测试目标 1 连接…";
    let confirm = "确认仅测试握手";
    click(&ctx, &mut panel, &mut editor, review);
    assert!(listener.accept().is_err());
    panel.destinations[0].combined = "rtmp://private-value/live/private-key".into();
    let editing = connection_labels(&ctx, &mut panel, &mut editor);
    assert!(!editing.contains(confirm) && !editing.contains(review));
    panel.destinations[0].combined.clear();
    click(&ctx, &mut panel, &mut editor, review);
    click(&ctx, &mut panel, &mut editor, "取消测试");
    assert!(listener.accept().is_err());
    for manual in [false, true] {
        click(&ctx, &mut panel, &mut editor, review);
        click(&ctx, &mut panel, &mut editor, confirm);
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        let mut socket = loop {
            if let Ok((socket, _)) = listener.accept() {
                break socket;
            }
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        use std::io::Read;
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut hello = [0; 1537];
        socket.read_exact(&mut hello).unwrap();
        assert_eq!(hello[0], 3);
        if manual {
            click(&ctx, &mut panel, &mut editor, "取消测试");
        } else {
            panel.destinations[0].server.push_str("-changed");
        }
        let idle = connection_labels(&ctx, &mut panel, &mut editor);
        assert!(!idle.contains("正在测试目标") && !idle.contains("握手成功"));
        assert_eq!(socket.read(&mut [0; 1]).unwrap(), 0);
    }
    assert!(panel.active.is_none() && panel.review.is_none());
    assert!(panel.destinations[0].key.is_empty());
    assert!(panel.config(&editor, &nonce().unwrap()).is_err());
}

#[test]
#[ignore = "local temporary certificates and isolated TLS receiver"]
fn route_test_verifies_private_ca_before_any_publish_command() {
    use orange_rtmp::{PeerType, handshake};
    use tokio::io::AsyncReadExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    gateway::authority(root, "route");
    let valid = gateway::identity(root, "server", "localhost", "route", "21");
    let wrong = gateway::identity(root, "mismatch", "another.invalid", "route", "22");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let address = listener.local_addr().unwrap();
    let server = format!("rtmps://localhost:{}/live", address.port());
    let mut editor = editor(root);
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.open = true;
    panel.destinations.push(Destination {
        server: server.clone(),
        key: "private-key?sig=a/b".into(),
        ..Default::default()
    });
    let url = orange_program::output::server_url(&server, "check").unwrap();
    let ca = TrustAnchor::import(&url, &root.join("route.pem")).unwrap();
    let listener = Arc::new(listener);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut observations = vec![];
    for (index, cert) in [valid.clone(), wrong, valid].into_iter().enumerate() {
        let trusted = index == 2;
        if index == 1 {
            panel.destinations[0].trust_anchor = Some(ca.clone());
            assert!(!connection_labels(&ctx, &mut panel, &mut editor).contains("TLS 握手失败"));
        }
        let listener = listener.clone();
        let peer = runtime.spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut stream = match cert.accept(socket).await {
                Ok(stream) => stream,
                Err(_) if !trusted => return,
                Err(e) => panic!("fixture TLS failed: {e}"),
            };
            if trusted {
                let extra = handshake(&mut stream, PeerType::Server).await.unwrap();
                assert!(extra.is_empty());
            }
            // Untrusted peers must never receive an RTMP byte. Trusted
            // peers must see EOF without connect, publish or media.
            match stream.read(&mut [0; 1]).await {
                Ok(0) => (),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::UnexpectedEof
                            | std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::InvalidData
                            | std::io::ErrorKind::Other
                    ) => {}
                result => panic!("unexpected application data: {result:?}"),
            }
        });
        let id = nonce().unwrap();
        let frozen = panel.config(&editor, &id).unwrap();
        click(&ctx, &mut panel, &mut editor, "测试目标 1 连接…");
        assert!(!peer.is_finished());
        click(&ctx, &mut panel, &mut editor, "确认仅测试握手");
        let expected = if trusted {
            "握手成功"
        } else {
            "TLS 握手失败"
        };
        let labels = await_label(&ctx, &mut panel, &mut editor, expected);
        assert!(labels.contains("总计") && labels.contains("连接 "));
        if trusted {
            assert!(labels.contains("未验证推流码") && labels.contains(" · RTMP "));
        }
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), peer)
                .await
                .unwrap()
                .unwrap();
        });
        assert!(panel.active.is_none() && panel.review.is_none());
        let after = panel.config(&editor, &id).unwrap();
        assert!(frozen["destinations"] == after["destinations"]);
        let result = panel.connection_checks.last(1).unwrap();
        let path = result.network.unwrap();
        assert!(path.valid() && !path.ipv6 && labels.contains("IPv4"));
        observations.push(json!({"network":path,"tcp_ms":result.connect_ms,"tls_ms":result.tls_ms,"rtmp_ms":result.rtmp_ms,"total_ms":result.total_ms,"succeeded":result.failed.is_none()}));
    }
    panel.destinations[0].server = "rtmps://localhost:1/live".into();
    let changed = connection_labels(&ctx, &mut panel, &mut editor);
    assert!(!changed.contains("握手成功") && !changed.contains("测试目标 1 连接…"));
    println!(
        "Transport check evidence {}",
        json!({"attempts":observations,"untrusted_rejected":true,"name_mismatch_rejected":true,"stale_removed":true,"published":false,"application_bytes_after_handshake":0})
    );
}
