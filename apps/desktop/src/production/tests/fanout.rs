//! Sixteen local receivers. Only synthetic media is sent, including for
//! entries carrying a platform label.
use super::*;

#[test]
#[ignore = "packaged media worker and sixteen independent local FFmpeg receivers"]
fn all_targets_report_fresh_rates_and_decode_in_their_requested_orientation() {
    let (dir, editor, mut panel) = prepare("fanout");
    let listeners: Vec<_> = (0..16)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let mut receivers = Vec::new();
    for (i, socket) in listeners.into_iter().enumerate() {
        let endpoint = socket.local_addr().unwrap().to_string();
        let canvas = if i % 2 == 0 {
            Canvas::Landscape
        } else {
            Canvas::Portrait
        };
        let mut dest = destination(&endpoint, canvas);
        dest.platform = Platform::ALL[i % Platform::ALL.len()];
        panel.destinations.push(dest);
        drop(socket);
        receivers.push(listen(&dir, &endpoint, &format!("out-{i}")));
    }
    #[cfg(windows)]
    let (editor, mut panel) = saved::reopen(&dir, editor, panel, &["studio-check"]);
    let frozen = panel.config(&editor, &nonce().unwrap()).unwrap();
    let report = worker::inspect(&panel.exe, &frozen).unwrap();
    assert!(report.ready(), "{report:?}");
    let capacity = report.capacity.unwrap();
    assert_eq!((capacity.loopback, capacity.destinations), (16, 16));
    let planned = capacity.estimate(60, 0).unwrap();
    assert_eq!((planned.total_kbps, planned.network_kbps), (41536, 0));
    assert_eq!(planned.recording_bytes, Some(1_168_200_000));
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let all = wait(run, |s| {
        let rates = capacity::Rates::snapshot(s);
        rates.measured == 16
            && s["recording"]["duration_ms"]
                .as_u64()
                .is_some_and(|n| n > 7000)
    });
    let before = capacity::Rates::snapshot(&all);
    let rows = watch::routes(&all);
    assert_eq!(rows.len(), 16);
    let live_pairs = watch::continuity::overlaps(&rows);
    assert_eq!(live_pairs.len(), 120);
    let mut per_target = vec![];
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.number, i + 1);
        assert_eq!(row.status, watch::Status::Pending);
        assert_eq!(row.data["loopback"], true);
        assert_eq!(row.data["quality"]["retries"], 0);
        assert_eq!(row.data["quality"]["skipped_frames"], 0);
        let kbps = row.data["quality"]["media_kbps"].as_u64().unwrap();
        assert!(kbps > 0);
        per_target.push(kbps);
    }
    assert_eq!(before.total, per_target.iter().sum::<u64>());
    assert_eq!(before.network, 0);
    run.send(json!({"command":"set_enabled","id":"target-10","enabled":false}));
    let fewer = wait(run, |s| capacity::Rates::snapshot(s).enabled == 15);
    let after = capacity::Rates::snapshot(&fewer);
    assert_eq!((after.measured, after.network), (15, 0));
    let active = watch::routes(&fewer);
    assert_eq!(active[9].status, watch::Status::Disabled);
    assert_eq!(
        after.total,
        active
            .iter()
            .filter(|r| r.number != 10)
            .map(|r| r.data["quality"]["media_kbps"].as_u64().unwrap())
            .sum::<u64>()
    );
    for (current, old) in active.iter().zip(&rows) {
        if current.number != 10 {
            assert_eq!(current.connection, old.connection);
        }
    }
    stop(&mut panel);
    for receiver in &mut receivers {
        finish(receiver);
    }
    let mut decoded = vec![];
    for i in 0..16 {
        let file = dir.join(format!("out-{i}.flv"));
        let tool = |name: &str| {
            Command::new(path("FFMPEG_BIN").join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        };
        let streams = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-show_streams",
                "-of",
                "json",
            ])
            .arg(&file)
            .output()
            .unwrap();
        assert!(streams.status.success());
        let data: Value = serde_json::from_slice(&streams.stdout).unwrap();
        let list = data["streams"].as_array().unwrap();
        let video = list.iter().find(|s| s["codec_name"] == "h264").unwrap();
        let audio = list.iter().find(|s| s["codec_name"] == "aac").unwrap();
        let (w, h) = if i % 2 == 0 { (1280, 720) } else { (720, 1280) };
        assert_eq!(video["width"], w);
        assert_eq!(video["height"], h);
        let frames = video["nb_read_frames"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let blocks = audio["nb_read_frames"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        assert!(frames >= 100 && blocks >= 180);
        let pcm = tool("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-f", "s16le", "-"])
            .output()
            .unwrap();
        assert!(pcm.status.success());
        let peak = pcm
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|n| i16::from_le_bytes(*n).unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 500);
        decoded.push(json!({"width":w,"height":h,"video":frames,"audio":blocks,"peak":peak}));
    }
    let history =
        orange_sessions::record(&background::root(), 1, all["session_id"].as_str().unwrap())
            .unwrap();
    assert_eq!(history.lost, 0);
    assert_eq!(history.outputs.len(), 16);
    let review = history.trial.as_ref().unwrap();
    assert_eq!(review.pairs.len(), 120);
    assert!(review.lanes.iter().all(|l| l.unchecked == 1));
    assert!(
        review
            .pairs
            .iter()
            .all(|p| p.loopback && p.overlap.periods == 1)
    );
    let min_overlap = review
        .pairs
        .iter()
        .map(|p| p.overlap.longest_ms)
        .min()
        .unwrap();
    assert!(min_overlap > 0);
    let min_av_overlap = review
        .pairs
        .iter()
        .map(|p| {
            let t = p.av_overlap.as_ref().unwrap();
            assert_eq!(t.periods, 1);
            t.longest_ms
        })
        .min()
        .unwrap();
    assert!(min_av_overlap >= live_pairs.last().unwrap().2);
    for lane in &review.lanes {
        let i = lane
            .id
            .strip_prefix("target-")
            .unwrap()
            .parse::<usize>()
            .unwrap()
            - 1;
        let t = lane.tracks.as_ref().unwrap();
        assert_eq!(t.breaks, 0);
        assert_eq!(decoded[i]["video"], t.video.packets);
        assert_eq!(decoded[i]["audio"], t.audio.packets);
    }
    assert!(
        history
            .outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0 && o.connections.unchecked == 1)
    );
    assert_eq!(history.recordings.len(), 1);
    assert!(history.recordings[0].complete);
    let evidence = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "saved_targets_reopened":cfg!(windows),
        "destinations":16,"measured":before.measured,"target_kbps":planned.total_kbps,
        "total_kbps":before.total,"non_loopback_kbps":before.network,"rates_kbps":per_target,
        "after_disable":{"target":10,"measured":after.measured,"total_kbps":after.total},
        "send_pairs":review.pairs.len(),"min_overlap_ms":min_overlap,"min_av_overlap_ms":min_av_overlap,"live_pairs":live_pairs.len(),"unchecked":16,"recordings":1,"decoded":decoded});
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("Local fanout {evidence}");
}
