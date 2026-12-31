use super::*;
#[cfg(any(windows, target_os = "macos"))]
mod replay;
use orange_program::scene::{Input, Scene};

#[test]
fn clean_view_is_off_by_default_and_changes_invalidate_preflight() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = editor(tmp.path());
    let mut p = Panel::new(&mut editor).unwrap();
    p.recording = Some(default_recording(tmp.path().to_owned()));
    let cfg = p.config(&editor, &nonce().unwrap()).unwrap();
    assert!(cfg["recording"].get("clean").is_none());
    p.review = Some(reviewed(cfg));
    p.recording.as_mut().unwrap().clean = true;
    assert!(p.confirm(&editor, &egui::Context::default()).is_err());
    let cfg = p.config(&editor, &nonce().unwrap()).unwrap();
    assert_eq!(cfg["recording"]["clean"], true);
    p.external = true;
    let cfg = p.config(&editor, &nonce().unwrap()).unwrap();
    assert!(cfg["recording"].get("clean").is_none());
}

#[test]
#[ignore = "Windows or Mac packaged worker, disposable studio and FFmpeg"]
fn clean_view_recording_only_reopens_with_the_same_private_picture() {
    let (dir, _, mut p) = prepare("clean-recording");
    let _cleanup = background::Cleanup;
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "Local presentation".into());
    scene.background = [24, 146, 105];
    scene.add(Input::Solid { rgb: [218, 55, 29] }).unwrap();
    scene.layers[0].overlay = true;
    deck.scenes[0] = scene;
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    p.open = true;
    p.recording.as_mut().unwrap().canvas = Some(Canvas::Portrait);
    preload::click(&mut p, &mut editor, "净版录像");
    assert!(p.recording.as_ref().unwrap().clean);
    begin(&mut p, &editor);
    assert!(!p.recording.as_ref().unwrap().clean);
    let initial = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 450
    });
    let session = initial["session_id"].as_str().unwrap();
    assert_eq!(initial["recording"]["clean"], true);
    assert_eq!(initial["programme"]["video_encoders"], 1);
    assert_eq!(initial["still_canvases"], json!([]));
    #[cfg(any(windows, target_os = "macos"))]
    monitor::still::Panel::denied_for_test(
        p.active.as_ref().unwrap().listener(session).unwrap(),
        session,
        orange_program::monitor_feed::Still {
            canvas: Canvas::Portrait,
            standby: initial["standby"]["revision"].as_u64().unwrap(),
            cover: initial["scene"]["capture_cover"]["revision"].as_u64(),
        },
    );
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut editor);
    let after = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1150
    });
    assert_eq!(after["session_id"], session);
    assert_eq!(after["recording"]["canvas"], "portrait");
    assert_eq!(after["recording"]["clean"], true);
    stop(&mut p);
    let history = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert_eq!(history.recordings.len(), 1);
    assert!(history.recordings[0].complete && history.recording_runs[0].clean);
    let output =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(&history.recordings[0].path)
            .args([
                "-an",
                "-vf",
                "scale=8:8:flags=area",
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .unwrap();
    assert!(output.status.success());
    let (frames, extra) = output.stdout.as_chunks::<192>();
    assert!(frames.len() >= 25 && extra.is_empty());
    for image in frames {
        for p in image.as_chunks::<3>().0 {
            assert!(
                p[0] < 40 && p[1] > 125 && p[2] > 85,
                "overlay entered file {p:?}"
            );
        }
    }
    println!(
        "Clean desk evidence {}",
        json!({"encoder_count":1,"reattached":true,"frames":frames.len(),"portrait":true,"sealed":true,"next_run_default":true})
    );
}
