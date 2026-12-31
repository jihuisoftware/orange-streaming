//! Exercise long recording destinations through the actual operator controls.
use super::*;
use orange_program::recording::{Container, recovery};
use std::os::windows::ffi::OsStrExt;

fn decode_native(path: &Path) -> (usize, u16) {
    let mut review = orange_capture::player::Review::open(path, 0).unwrap();
    let mut pictures = 0;
    let mut peak = 0;
    while let Some(block) = review.read().unwrap() {
        pictures += usize::from(block.image.is_some());
        peak = peak.max(block.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap());
    }
    assert!(pictures > 20);
    (pictures, peak)
}

#[test]
#[ignore = "packaged Windows media worker, isolated output and native playback"]
fn deep_recording_directory_supports_replay_remux_recovery_and_silent_highlights() {
    let (dir, mut editor, mut desk) = prepare("deep-recording");
    let scratch = tempfile::tempdir_in(&dir).unwrap();
    let mut folder = scratch.path().join("本地录制 #1 %23");
    while folder.as_os_str().encode_wide().count() < 310 {
        folder.push("session archive");
    }
    fs::create_dir_all(&folder).unwrap();
    let recording = desk.recording.as_mut().unwrap();
    recording.directory = folder.clone();
    recording.container = Container::Flv;
    desk.open = true;
    begin(&mut desk, &editor);
    let ctx = egui::Context::default();
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    let status = |p: &Panel, check: fn(&Value) -> bool| wait(p.active.as_ref().unwrap(), check);
    let live = status(&desk, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 800
    });
    assert!(live["recording"]["free_bytes"].as_u64().is_some());
    let session = live["session_id"].as_str().unwrap();
    click(&mut desk, &mut editor, "开启缓存");
    status(&desk, |s| {
        s["recording"]["replay"]["available_ms"]
            .as_u64()
            .unwrap_or_default()
            >= 3200
    });
    click(&mut desk, &mut editor, "保存回放  F4");
    let saved = status(&desk, |s| {
        s["recording"]["replay"]["last"]["clip"]["number"] == 1
    });
    assert_eq!(saved["recording"]["replay"]["last"]["registered"], true);
    click(&mut desk, &mut editor, "静音查看回放");
    let preview = observe(&desk, |s| {
        s["rgb"].is_array() && s["peak"].as_u64().unwrap_or_default() > 500
    });
    assert_eq!(preview["muted"], true);
    click(&mut desk, &mut editor, "关闭回放预览");
    stop(&mut desk);
    let history = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert!(history.outputs.is_empty());
    assert_eq!(history.recordings.len(), 1);
    assert!(history.recordings[0].complete);
    assert_eq!(history.saved_clips.len(), 1);
    let original = Path::new(&history.recordings[0].path);
    let replay = Path::new(&history.saved_clips[0].path);
    assert_eq!(original.parent(), Some(folder.as_path()));
    assert_eq!(replay.parent(), Some(folder.as_path()));
    let before = fs::read(original).unwrap();
    let remux = recovery::flv_to_mp4(original, &folder).unwrap();
    let restored = recovery::save_copy(&remux.path, &folder).unwrap();
    let silent = folder.join("片段 #1.mp4");
    let plan = recovery::clip::prepare(replay, 0..3000, || false).unwrap();
    let frames = plan.summary().frames;
    plan.save_silent(&silent, |_, _| false).unwrap();
    let sound = decode_native(replay);
    let muted = decode_native(&silent);
    assert!(sound.1 > 500);
    assert_eq!(muted.1, 0);
    assert_eq!(recovery::inspect(&silent).unwrap().frames, frames);
    assert_eq!(decode_native(&remux.path), decode_native(&restored.path));
    assert_eq!(fs::read(original).unwrap(), before);
    assert_eq!(folder.read_dir().unwrap().count(), 5);
    println!(
        "Deep recording evidence {}",
        json!({
            "directory_units":folder.as_os_str().encode_wide().count(),"parts":history.recordings.len(),
            "replay_blocks":sound.0,"replay_peak":sound.1,"silent_frames":frames,"silent_peak":muted.1,
            "recording_preserved":true,"remux_and_recovery_match":true,"preview_muted":true
        })
    );
}
