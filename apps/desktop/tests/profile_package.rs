//! Exercise the packaged backup commands in isolated user directories.
//! No installed profile, account, device or live output is involved.
#![cfg(any(windows, target_os = "macos"))]
use orange_program::scene::{Deck, ImageStore, Input, Scene, media::Clip};
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "requires ORANGE_TEST_PROFILE_EXE pointing to a packaged desktop executable"]
fn packaged_private_profile_round_trip() {
    let exe = std::env::var_os("ORANGE_TEST_PROFILE_EXE").expect("missing packaged program");
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let source = base.join("测试资料");
    let restored = base.join("还原验证");
    let relative = if cfg!(windows) {
        "Orange Streaming"
    } else {
        "Library/Application Support/Orange Streaming"
    };
    let root = source.join(relative);
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio).unwrap();
    fs::create_dir(&restored).unwrap();
    let mut deck = Deck::default();
    let store = ImageStore::new(&studio);
    deck.append(
        store
            .import_scene_from(
                &include_bytes!("../../../assets/templates/OrangeLive.orange-scene")[..],
            )
            .unwrap(),
    )
    .unwrap();
    let clip = Clip::new(
        store
            .import_clip(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/capture/tests/media/pulses.mp4"),
            )
            .unwrap(),
    );
    let mut scene = Scene::new(1, "测试视频".into());
    scene.add(Input::Media { clip }).unwrap();
    deck.append(scene).unwrap();
    let draft = serde_json::to_vec(&deck).unwrap();
    fs::write(studio.join("draft.json"), &draft).unwrap();
    let pack = orange_avatar::builtin("orange-duck").unwrap();
    let id = pack.install(&root.join("characters")).unwrap();
    fs::write(root.join("discard.log"), "test-only").unwrap();
    let backup = base.join("备份 副本");
    let run = |home: &Path, op: &str| {
        Command::new(&exe)
            .env("LOCALAPPDATA", home)
            .env("HOME", home)
            .arg(op)
            .arg(&backup)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(run(&source, "--backup-profile"));
    assert!(!run(&source, "--backup-profile"));
    assert!(run(&source, "--verify-backup"));
    assert!(!run(&source, "--restore-profile"));
    assert!(run(&restored, "--restore-profile"));
    assert!(!run(&restored, "--restore-profile"));
    let dest = restored.join(relative);
    assert!(!dest.join("discard.log").exists() && !dest.join("orange-profile.json").exists());
    let output = dest.join("SceneStudio");
    assert_eq!(fs::read(output.join("draft.json")).unwrap(), draft);
    let media = ImageStore::new(&output);
    for scene in &deck.scenes {
        media.load(scene).unwrap();
        for file in scene.media_files() {
            media.open_clip(file).unwrap();
        }
    }
    assert_eq!(
        orange_avatar::Pack::from_directory(&dest.join("characters").join(id))
            .unwrap()
            .digest(),
        pack.digest()
    );
    fs::write(backup.join("SceneStudio/draft.json"), b"{}").unwrap();
    assert!(!run(&restored, "--verify-backup"));
    assert_eq!(fs::read(studio.join("draft.json")).unwrap(), draft);
    println!(
        "Packaged private profile recovered on {} including {} scenes, media and character. Existing profiles and damaged backups were refused.",
        std::env::consts::OS,
        deck.scenes.len()
    );
}
