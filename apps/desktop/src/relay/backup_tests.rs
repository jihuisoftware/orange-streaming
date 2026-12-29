use crate::production::{
    backup_voice::{
        Panel,
        tests::{load_sample, press},
    },
    tests::path,
};
use orange_program::backup_voice::Action;
use std::time::Duration;
#[test]
#[ignore = "local FFmpeg tone, packaged Windows presenter and isolated profile"]
fn windows_room_can_play_a_reviewed_recording_when_script_synthesis_fails() {
    use crate::relay::{
        Action as Control, Mix, NativeStart, Recording, StartSource,
        live_tests::{Session, manager},
    };
    use serde_json::json;
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home);
    let dir = home.join("emergency");
    std::fs::create_dir(&dir).unwrap();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let digest = asset.content_digest().unwrap().to_owned();
    let source=StartSource::Actor(Box::new(NativeStart{asset,name:"演示主持".into(),opening:String::new(),
        rundown:serde_json::from_value(json!({"show_captions":true,"presenters":{(digest):{"voice":{"id":"test-missing-mandarin"}}},
        "items":[{"title":"Test","text":"无法合成的测试段落"}]})).unwrap()}));
    let mgr = manager();
    let id = crate::secrets::token().unwrap();
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: 1,
        revision: 1,
        title: "Backup".into(),
        actor_key: "orange-duck".into(),
    };
    let recording: Recording = serde_json::from_value(
        json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":60}),
    )
    .unwrap();
    mgr.start(
        vec![],
        source,
        Some(session),
        Some(recording),
        Some(Mix::default()),
        None,
    )
    .unwrap()
    .unwrap();
    let mut run = Session(&mgr, id.clone());
    let before = run.wait(|s| {
        s.rundown["state"] == "failed"
            && s.recording["duration_ms"]
                .as_u64()
                .is_some_and(|ms| ms > 600)
    });
    let mut p = Panel::default();
    let status = before.backup_voice.unwrap();
    press(&mut p, status, &id, "备用录音");
    load_sample(&mut p, &dir);
    press(&mut p, status, &id, "我已试听并确认这段录音可以公开播出");
    let edit = press(&mut p, status, &id, "确认预载录音").unwrap();
    assert!(matches!(
        edit.action,
        Action::Arm {
            automatic: false,
            approved: true,
            ..
        }
    ));
    run.send(Control::BackupVoice(edit)).unwrap();
    let loaded = run.wait(|s| s.backup_voice.is_some_and(|v| v.samples == 76800));
    assert_eq!(loaded.rundown["state"], "failed");
    let request = press(&mut p, loaded.backup_voice.unwrap(), &id, "播出备用录音").unwrap();
    run.send(Control::BackupVoice(request)).unwrap();
    let done = run.wait(|s| s.cue["state"] == "finished" && s.cue["samples"] == 76800);
    assert_eq!(done.backup_voice.unwrap().samples, 0);
    assert_eq!(done.recording["run"], before.recording["run"]);
    assert_eq!(done.rundown["state"], "failed");
    std::thread::sleep(Duration::from_millis(360));
    run.send(Control::Stop).unwrap();
    run.1.clear();
    let log = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &id).unwrap();
    assert!(log.recordings.len() == 1 && log.recordings[0].complete);
    let out = std::process::Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(&log.recordings[0].path)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let count = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|s| i16::from_le_bytes(**s).unsigned_abs() > 800)
        .count();
    assert!(count > 50000);
    eprintln!(
        "Backup room evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"script_failed":true,"fallback_samples":76800,"audible_samples":count,
        "pointer":true,"automatic":false,"file_removed_before_send":true,"single_recording":true})
    );
}
