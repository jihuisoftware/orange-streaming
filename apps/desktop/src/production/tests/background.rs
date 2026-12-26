use super::*;

pub(super) fn root() -> PathBuf {
    path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(target_os = "macos") {
        "Library/Application Support/Orange Streaming/SceneStudio"
    } else {
        "Orange Streaming/SceneStudio"
    })
}

pub(super) fn detach(panel: &mut Panel) {
    panel.keep_running(&egui::Context::default()).unwrap();
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let (pending, done, note) = panel.background_exit();
        if done {
            break;
        }
        assert!(pending && Instant::now() < end, "handoff failed {note:?}");
        thread::sleep(Duration::from_millis(20));
    }
    panel.active.take();
}

pub(super) fn reopen(editor: &mut Editor) -> Panel {
    reopen_room(editor, 1)
}
pub(super) fn reopen_room(editor: &mut Editor, room: i64) -> Panel {
    let mut next = Panel::new(editor).unwrap();
    if room != 1 {
        next.bind_room(room, &root().join("rooms").join(room.to_string()));
    }
    next.exe = path("ORANGE_TEST_MEDIA_WORKER");
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(6);
    while !next.busy() {
        next.find_background(&root(), &ctx, editor);
        assert!(
            !next.background.retry && Instant::now() < until,
            "{}",
            next.note
        );
        thread::sleep(Duration::from_millis(30));
    }
    assert!(next.background.attached && next.open);
    assert!(
        next.destinations
            .iter()
            .all(|t| t.server.is_empty() && t.key.is_empty())
    );
    next
}

// Only armed in disposable tests. Stop the surviving worker even if the
// original controller has exited and a subsequent assertion panics.
pub(super) struct Cleanup;
impl Drop for Cleanup {
    fn drop(&mut self) {
        drop(RoomCleanup(1));
    }
}
pub(super) struct RoomCleanup(pub i64);
impl Drop for RoomCleanup {
    fn drop(&mut self) {
        if let Ok(Some(link)) = worker::Attachment::discover(root(), self.0)
            && let Ok(run) = link.attach(Default::default())
        {
            run.stop();
        }
    }
}

fn verify_continuity(file: &std::path::Path) {
    let tool = path("FFMPEG_BIN").join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
    for stream in ["v:0", "a:0"] {
        let output = Command::new(&tool)
            .args([
                "-v",
                "error",
                "-select_streams",
                stream,
                "-show_entries",
                "packet=dts_time",
                "-of",
                "csv=p=0",
            ])
            .arg(file)
            .output()
            .unwrap();
        assert!(output.status.success());
        let stamps: Vec<f64> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|s| s.trim_end_matches(',').parse().unwrap())
            .collect();
        assert!(stamps.len() > 100 && stamps.last().unwrap() - stamps[0] > 4.);
        let step = stamps[1] - stamps[0];
        assert!(step > 0.019 && step < 0.042);
        assert!(
            stamps
                .windows(2)
                .all(|p| (p[1] - p[0] - step).abs() <= 0.0011)
        );
        println!(
            "{stream} {} packets, {:.3} seconds",
            stamps.len(),
            stamps.last().unwrap() - stamps[0]
        );
    }
}

#[test]
#[ignore = "isolated local output, real controller process exit and FFmpeg loopback"]
fn background_continues_and_rejoins() {
    const PORT: &str = "ORANGE_HANDOFF_TEST_PORT";
    if let Ok(port) = std::env::var(PORT) {
        let (dir, editor, mut panel) = prepare("background");
        let addr = format!("127.0.0.1:{}", port.parse::<u16>().unwrap());
        panel
            .destinations
            .push(destination(&addr, Canvas::Landscape));
        panel.recording.as_mut().unwrap().canvas = Some(Canvas::Portrait);
        begin(&mut panel, &editor);
        let s = wait(panel.active.as_ref().unwrap(), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1800
                && s["destinations"][0]["state"] == "sending"
        });
        let id = s["session_id"].as_str().unwrap();
        assert!(!root().join(format!(".studio-live-{id}.bin")).exists());
        assert!(orange_sessions::background::find(&root(), 1).is_err());
        fs::write(dir.join("before.json"),serde_json::to_vec(&json!({"session":id,"run":s["recording"]["run"],"duration":s["recording"]["duration_ms"],"connection":s["destinations"][0]["connection"]})).unwrap()).unwrap();
        crate::scene_studio::tests::close_to_background(&root(), panel);
        return;
    }
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    let dir = home.join("background");
    assert!(!dir.exists() && !root().exists());
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    drop(socket);
    let mut receiver = listen(&home, &addr.to_string(), "background");
    let _cleanup = Cleanup;
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "production::tests::background::background_continues_and_rejoins",
            "--nocapture",
        ])
        .env(PORT, addr.port().to_string())
        .status()
        .unwrap();
    assert!(status.success());
    let before: Value =
        serde_json::from_slice(&fs::read(dir.join("before.json")).unwrap()).unwrap();
    let id = before["session"].as_str().unwrap();
    let ticket = root().join(format!(".studio-live-{id}.bin"));
    assert!(ticket.is_file() && before["connection"].is_number());
    assert!(worker::Attachment::discover(root(), 2).unwrap().is_none());
    thread::sleep(Duration::from_secs(2));
    let mut editor = editor(&dir);
    let mut next = reopen(&mut editor);
    assert!(!next.external && next.destinations.len() == 1);
    assert!(next.has_canvas(Canvas::Portrait) && next.has_canvas(Canvas::Landscape));
    let token = next.token.clone();
    let raw = fs::read(&ticket).unwrap();
    let ticket_text = String::from_utf8_lossy(&raw);
    assert!(!ticket_text.contains("studio-check"));
    #[cfg(windows)]
    assert!(!ticket_text.contains(&token));
    let run = next.active.as_ref().unwrap();
    let after = run.state().snapshot;
    assert_eq!(after["session_id"], id);
    assert_eq!(after["recording"]["run"], before["run"]);
    assert_eq!(after["destinations"][0]["connection"], before["connection"]);
    assert!(
        after["recording"]["duration_ms"].as_u64().unwrap()
            > before["duration"].as_u64().unwrap() + 1000
    );
    monitor_frame(&dir, run, Canvas::Landscape, "resumed", true);
    monitor_frame(&dir, run, Canvas::Portrait, "resumed-portrait", true);
    preload::click(&mut next, &mut editor, "预载预览素材");
    preload::ready(next.active.as_ref().unwrap());
    detach(&mut next);
    drop(next);
    let mut next = reopen(&mut editor);
    let run = next.active.as_ref().unwrap();
    let end = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 5500
    });
    assert_eq!(end["destinations"][0]["connection"], before["connection"]);
    assert_eq!(end["session_id"], id);
    assert!(end["scene"]["preload"].is_null());
    stop(&mut next);
    finish(&mut receiver);
    assert!(!ticket.exists());
    assert!(worker::Attachment::discover(root(), 1).unwrap().is_none());
    let record = orange_sessions::record(&root(), 1, id).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    assert_eq!(
        record
            .events
            .iter()
            .filter(|(_, _, k, _)| k == "studio_handoff")
            .count(),
        4
    );
    let mut diag = vec![];
    orange_sessions::export(&root(), 1, id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for secret in [token.as_str(), "studio-check", "127.0.0.1"] {
        assert!(!diag.contains(secret));
    }
    verify_continuity(&home.join("background.flv"));
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    verify_continuity(&files[0]);
}
