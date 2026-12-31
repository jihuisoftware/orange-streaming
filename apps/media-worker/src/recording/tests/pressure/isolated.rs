//! Native Windows codecs, two real loopback receivers, independent clean MP4.
//! Only the test executable can delay or reject an encoding request.
use super::*;
use crate::native::isolated::{CLEAN_FAULT, TALL_FAULT};
use orange_program::scene::{Input, Rect, Scene};

async fn health(role: &str, canvas: &str, gaps: u64, recovering: bool) -> Value {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let status = monitor::snapshot(false, None);
        let items = &status["programme"]["encoder_health"];
        if let Some(lane) = items.as_array().and_then(|items| {
            items.iter().find(|l| {
                l["canvas"] == canvas
                    && l["role"] == role
                    && l["gaps"] == gaps
                    && l["recovering"] == recovering
            })
        }) {
            return lane.clone();
        }
        assert!(
            Instant::now() < end,
            "missing {role}/{canvas} gaps={gaps} recovering={recovering}: {items}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
async fn finish(
    stop: watch::Sender<bool>,
    producer: tokio::task::JoinHandle<bool>,
    rec: &Recorder,
    journal: &mut orange_sessions::Journal,
    sinks: &mut [Sink],
) {
    stop.send_replace(true);
    assert!(producer.await.unwrap());
    rec.finish();
    journal.close("operator_stop").unwrap();
    for sink in sinks {
        let end = Instant::now() + Duration::from_secs(10);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(sink.0.wait().unwrap().success());
    }
}

// Measure the sender's local completion clock as well as media timestamps.
// A burst of backfilled packets must not conceal a stalled healthy feed.
fn healthy_gaps(name: &str) -> [u64; 2] {
    let snapshot = monitor::snapshot(false, None);
    let runs = &snapshot["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["destination"] == name)
        .unwrap()["media_runs"];
    let gaps = ["video", "audio"].map(|track| runs[track]["max_gap_ms"].as_u64().unwrap());
    assert!(gaps.into_iter().all(|v| v < 315), "{name}: {gaps:?}");
    gaps
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "two independent portrait receivers and a delayed landscape MP4"]
async fn file_picture_recovered_without_interrupting_receivers_25() {
    delayed_file(25).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "two independent portrait receivers and a delayed landscape MP4"]
async fn file_picture_recovered_without_interrupting_receivers_30() {
    delayed_file(30).await;
}

async fn delayed_file(fps: u32) {
    use crate::native::isolated::FILE_FAULT;
    use orange_program::video::Rate;
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let db = root.join("history");
    let Fixture {
        mut room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(root, &db, None);
    let mut record = spec(root);
    record.container = Container::Mp4;
    record.segment_seconds = 60;
    record.canvas = Some(Canvas::Landscape);
    let config = &mut Arc::get_mut(&mut room).unwrap().config;
    config.video.resolution = orange_program::video::Resolution::P540;
    config.destinations[0].canvas = Some(Canvas::Portrait);
    config.video.rate = if fps == 25 { Rate::Fps25 } else { Rate::Fps30 };
    config.recording = Some(record.clone());
    config.validate().unwrap();
    rec.start(record).unwrap();
    let (stop, rx) = watch::channel(false);
    let producer = tokio::spawn(crate::native::run(room.clone(), rx));
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() > 1800
    })
    .await;
    FILE_FAULT.store(3, Ordering::SeqCst);
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() > 4300
    })
    .await;
    let file = health("recording", "landscape", 0, false).await;
    assert_eq!(file["file_waits"], 1, "{file}");
    assert_eq!(file["file_completed"], 1);
    assert_eq!(file["skipped"], 0);
    assert_eq!(file["timing"]["late"], 0);
    assert!(file["timing"]["peak"]["encode_us"].as_u64().unwrap() >= 70_000);
    let public = health("programme", "portrait", 0, false).await;
    assert_eq!(public["file_waits"], 0);
    assert_eq!(public["skipped"], 0);
    let gaps = ["wide", "tall"].map(healthy_gaps);
    finish(stop, producer, &rec, &mut journal, &mut sinks).await;
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.recordings.len(), 1);
    assert!(report.recordings[0].complete);
    assert_eq!(report.outputs.len(), 2);
    for output in &report.outputs {
        assert_eq!(output.retries, 0);
        assert!(output.minutes.iter().all(|m| m.skipped_frames == 0));
    }
    let files = [
        PathBuf::from(&report.recordings[0].path),
        root.join("wide.flv"),
        root.join("tall.flv"),
    ];
    let pictures = files.each_ref().map(|path| check_cadence(path, 0, fps).0);
    let audio = files.each_ref().map(|path| check_healthy_audio(path));
    assert!(pictures.into_iter().all(|n| n >= fps as usize * 3));
    assert!(audio.into_iter().all(|n| n > 140));
    eprintln!(
        "File wait evidence {}",
        json!({"fps":fps,"delay_ms":70,"file":file,
        "receiver_gaps_ms":gaps,"pictures":pictures,"audio":audio,"sealed":1,
        "public_skips":0,"retries":0,"lost":report.lost})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated primary encoder at 30 fps, shared recorder and two local receivers"]
async fn primary_codec_loss_resumes_shared_recording_without_interrupting_portrait() {
    use crate::native::isolated::WIDE_FAULT;
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let db = root.join("history");
    let Fixture {
        mut room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(root, &db, None);
    let mut record = spec(root);
    record.container = Container::Mp4;
    record.segment_seconds = 60;
    record.canvas = Some(Canvas::Landscape);
    let config = &mut Arc::get_mut(&mut room).unwrap().config;
    config.video.resolution = orange_program::video::Resolution::P540;
    config.video.rate = orange_program::video::Rate::Fps30;
    config.recording = Some(record.clone());
    config.validate().unwrap();
    rec.start(record).unwrap();
    let (stop, rx) = watch::channel(false);
    let producer = tokio::spawn(crate::native::run(room.clone(), rx));
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() > 1800
    })
    .await;
    for i in 1..=2 {
        WIDE_FAULT.store(i, Ordering::SeqCst);
        let fault = health("programme", "landscape", i.into(), true).await;
        assert_eq!(
            fault["cause"],
            if i == 1 { "timeout" } else { "encoder_error" }
        );
        let recovered = health("programme", "landscape", i.into(), false).await;
        assert!(recovered["skipped"].as_u64().unwrap() >= 12);
        until(&rec, |s| s["parts"] == i + 1 && s["state"] == "recording").await;
        tokio::time::sleep(Duration::from_millis(1450)).await;
    }
    let wide = health("programme", "landscape", 2, false).await;
    let healthy = health("programme", "portrait", 0, false).await;
    assert_eq!(healthy["timing"]["late"], 0);
    assert_eq!(wide["timing"]["late"], 1);
    assert!(wide["timing"]["last_late"]["encode_us"].as_u64().unwrap() >= 600_000);
    let gaps = healthy_gaps("tall");
    finish(stop, producer, &rec, &mut journal, &mut sinks).await;
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.outputs.len(), 2);
    for output in &report.outputs {
        assert_eq!(output.retries, 0);
        let dropped = output.minutes.iter().map(|m| m.skipped_frames).sum::<u64>();
        assert_eq!(
            dropped,
            if output.id == "wide" {
                wide["skipped"].as_u64().unwrap()
            } else {
                0
            }
        );
    }
    let (frames, boundaries) = check_cadence(&root.join("wide.flv"), 2, 30);
    let tall = check_cadence(&root.join("tall.flv"), 0, 30).0;
    let audio = check_healthy_audio(&root.join("tall.flv"));
    let parts = report
        .recordings
        .iter()
        .map(|part| {
            assert!(part.complete);
            check_cadence(Path::new(&part.path), 0, 30).0
        })
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|&n| n > 20));
    eprintln!(
        "Primary isolation evidence {}",
        json!({"fps":30,"resolution":"p540","stall_ms":630,
        "wide_frames":frames,"wide_resume_frames":boundaries,"wide":wide,
        "tall_frames":tall,"tall_audio_packets":audio,"tall_max_write_gap_ms":gaps,
        "shared_part_frames":parts,"retries":0})
    );
}

fn red_frames(file: &Path) -> usize {
    let out = tool("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args([
            "-an",
            "-vf",
            "scale=64:64:flags=neighbor",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    out.stdout
        .as_chunks::<{ 64 * 64 * 3 }>()
        .0
        .iter()
        .filter(|frame| {
            let at = 3 * (25 * 64 + 26);
            frame[at] > 160 && frame[at + 1] < 70 && frame[at + 2] < 70
        })
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated software encoder stall and restart with a clean recording and two receivers"]
async fn late_clean_and_portrait_encoders_do_not_stop_the_other_feeds() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let db = root.join("history");
    let Fixture {
        mut room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(root, &db, None);
    let mut spec = spec(root);
    spec.clean = true;
    spec.canvas = Some(Canvas::Landscape);
    spec.container = Container::Mp4;
    spec.segment_seconds = 60;
    let mut scene = Scene::new(1, "Calibration".into());
    scene.add(Input::Pattern).unwrap();
    scene.tone = true;
    scene.add(Input::Solid { rgb: [215, 18, 18] }).unwrap();
    scene.layers[1].overlay = true;
    scene.layers[1].landscape.bounds = Rect {
        x: 350,
        y: 350,
        w: 120,
        h: 120,
    };
    scene.layers[1].portrait.visible = false;
    let config = &mut Arc::get_mut(&mut room).unwrap().config;
    config.test_pattern = None;
    config.scene = Some(scene);
    config.video.resolution = orange_program::video::Resolution::P540;
    config.recording = Some(spec.clone());
    config.validate().unwrap();
    rec.start(spec).unwrap();
    let (stop, rx) = watch::channel(false);
    let producer = tokio::spawn(crate::native::run(room.clone(), rx));
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() > 1800
    })
    .await;
    CLEAN_FAULT.store(1, Ordering::SeqCst);
    let late = health("clean", "landscape", 1, true).await;
    assert_eq!(late["cause"], "timeout");
    until(&rec, |s| s["state"] == "waiting_keyframe").await;
    let private = health("clean", "landscape", 1, false).await;
    assert!(private["skipped"].as_u64().unwrap() >= 8);
    assert_eq!(private["timing"]["late"], 1);
    assert!(
        private["timing"]["last_late"]["encode_us"]
            .as_u64()
            .unwrap()
            >= 600_000
    );
    until(&rec, |s| s["parts"] == 2 && s["state"] == "recording").await;
    tokio::time::sleep(Duration::from_millis(1150)).await;
    CLEAN_FAULT.store(2, Ordering::SeqCst);
    let reopen = health("clean", "landscape", 2, true).await;
    assert_eq!(reopen["cause"], "encoder_error");
    let clean = health("clean", "landscape", 2, false).await;
    until(&rec, |s| s["parts"] == 3 && s["state"] == "recording").await;
    tokio::time::sleep(Duration::from_millis(1050)).await;
    TALL_FAULT.store(1, Ordering::SeqCst);
    health("programme", "portrait", 1, true).await;
    room.standby.change(0, true, || Ok(())).unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(room.standby.snapshot()["pending"], true);
    health("programme", "portrait", 1, false).await;
    tokio::time::sleep(Duration::from_millis(750)).await;
    assert_eq!(room.standby.snapshot()["pending"], false);
    room.standby.change(1, false, || Ok(())).unwrap();
    tokio::time::sleep(Duration::from_millis(1150)).await;
    TALL_FAULT.store(2, Ordering::SeqCst);
    health("programme", "portrait", 2, false).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    TALL_FAULT.store(1, Ordering::SeqCst);
    let portrait = health("programme", "portrait", 3, false).await;
    let skipped = portrait["skipped"].as_u64().unwrap();
    assert!(skipped >= 20);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    health("programme", "landscape", 0, false).await;
    assert_eq!(rec.status()["parts"], 3);
    let gaps = healthy_gaps("wide");
    finish(stop, producer, &rec, &mut journal, &mut sinks).await;
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.outputs.len(), 2);
    for output in &report.outputs {
        assert_eq!(output.retries, 0);
        let dropped = output.minutes.iter().map(|m| m.skipped_frames).sum::<u64>();
        assert_eq!(dropped, if output.id == "tall" { skipped } else { 0 });
    }
    let mut diag = vec![];
    orange_sessions::export(&db, 1, &id, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert_eq!(text.matches("关键帧恢复").count(), 5);
    assert_eq!(text.matches("等待编码超时").count(), 3);
    assert_eq!(text.matches("重新打开编码器").count(), 2);
    assert!(text.contains("净版录像"));
    assert!(!text.contains("simulated local codec failure"));
    let wide = decode(&root.join("wide.flv"));
    let audio = check_healthy_audio(&root.join("wide.flv"));
    let red = red_frames(&root.join("wide.flv"));
    assert!(red > 100);
    let (tall, boundaries) = check_packets(&root.join("tall.flv"), 3);
    check_recovered_picture(&root.join("tall.flv"), &boundaries);
    let parts = report
        .recordings
        .iter()
        .map(|part| {
            assert!(part.complete);
            let file = Path::new(&part.path);
            assert_eq!(red_frames(file), 0);
            decode(file)
        })
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|&n| n > 10));
    eprintln!(
        "Encoder isolation evidence {}",
        json!({"fps":25,"resolution":"p540","stall_ms":630,
        "wide_frames":wide,"wide_max_write_gap_ms":gaps,"wide_audio_packets":audio,"wide_marker_frames":red,"tall_frames":tall,"tall_resume_frames":boundaries,
        "clean_part_frames":parts,"private_marker_frames":0,"retries":0,"history_pairs":5,"cover_on_first_recovery":true,
        "first_clean_recovery":private,"clean":clean,"portrait":portrait})
    );
}
