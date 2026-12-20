use super::*;
use orange_program::scene::{Scene, media::Clip};

#[test]
fn preserves_both_libraries_and_rejects_damaged_or_overwriting_restore() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("用户");
    let backup = temp.path().join("升级 备份");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    let mut deck = Deck::default();
    let store = ImageStore::new(&studio);
    let scene = store.import_scene_from(
        &include_bytes!("../../../../assets/templates/OrangeLive.orange-scene")[..],
    )?;
    deck.append(scene)?;
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/capture/tests/media/pulses.mp4");
    let clip = Clip::new(store.import_clip(&file)?);
    let media = store.media_path(&clip.file)?;
    let mut scene = Scene::new(1, "媒体".into());
    scene.add(Input::Media { clip })?;
    deck.append(scene)?;
    fs::write(studio.join("draft.json"), serde_json::to_vec(&deck)?)?;
    let pack = orange_avatar::builtin("orange-duck").unwrap();
    let key = pack.install(&root.join("characters"))?;
    fs::write(root.join("private.log"), "不要导出")?;
    fs::write(studio.join("draft.lock"), [])?;
    let lock = File::options()
        .read(true)
        .write(true)
        .open(studio.join("draft.lock"))?;
    lock.try_lock()?;
    assert!(run("--backup-profile", &root, &backup).is_err());
    drop(lock);
    let open = access(&root, false)?;
    let worker = access(&root, false)?;
    drop(open);
    assert!(run("--backup-profile", &root, &backup).is_err());
    drop(worker);
    assert!(!backup.exists());
    assert!(run("--backup-profile", &root, &root.join("子目录")).is_err());
    run("--backup-profile", &root, &backup)?;
    run("--verify-backup", &root, &backup)?;
    assert!(run("--backup-profile", &root, &backup).is_err());
    assert!(run("--restore-profile", &root, &backup).is_err());
    fs::rename(&root, temp.path().join("原件"))?;
    run("--restore-profile", &root, &backup)?;
    assert!(!root.join("private.log").exists());
    assert!(!studio.join("draft.lock").exists());
    assert!(!root.join(INDEX).exists());
    assert_eq!(
        orange_avatar::Pack::from_directory(&root.join("characters").join(key))?.digest(),
        pack.digest()
    );
    assert_eq!(fs::read(&media)?, fs::read(file)?);
    fs::rename(&root, temp.path().join("还原"))?;
    fs::write(backup.join(media.strip_prefix(&root)?), b"bad")?;
    assert!(run("--verify-backup", &root, &backup).is_err());
    assert!(run("--restore-profile", &root, &backup).is_err());
    assert!(!root.exists());
    Ok(())
}

#[test]
fn index_cannot_choose_paths_or_inject_unlisted_contents() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("用户");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    fs::write(
        studio.join("draft.json"),
        serde_json::to_vec(&Deck::default())?,
    )?;
    let backup = temp.path().join("升级备份");
    run("--backup-profile", &root, &backup)?;
    fs::rename(&root, temp.path().join("原件"))?;
    let index = backup.join(INDEX);
    let mut manifest: Manifest = serde_json::from_slice(&fs::read(&index)?)?;
    manifest.files.insert("../other".into(), "0".repeat(64));
    fs::write(&index, serde_json::to_vec(&manifest)?)?;
    assert!(run("--restore-profile", &root, &backup).is_err());
    assert!(!root.exists() && !temp.path().join("other").exists());
    Ok(())
}

#[test]
fn studio_room_catalog_and_shared_media_restore_together() -> Result<()> {
    use crate::scene_studio::rooms::Catalog;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("User");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    let (rooms, id) = Catalog::edit(&studio, None, "测试间")?;
    let room = rooms.path(&studio, id)?;
    fs::create_dir_all(&room)?;
    let mut deck = Deck::default();
    let store = ImageStore::new(&studio);
    deck.append(store.import_scene_from(
        &include_bytes!("../../../../assets/templates/OrangeLive.orange-scene")[..],
    )?)?;
    let plan = serde_json::to_vec(&serde_json::json!({
        "version":1,"name":"测试","opening":"第二间开场白","sheet":orange_program::rundown::Rundown::default()
    }))?;
    let draft = serde_json::to_vec(&deck)?;
    let settings = br#"{"bitrate_kbps":3400}"#;
    fs::write(room.join("video.json"), settings)?;
    fs::write(room.join("draft.json"), &draft)?;
    fs::write(room.join("presenter.json"), &plan)?;
    fs::write(room.join("notes.log"), b"private")?;
    let backup = tmp.path().join("backup");
    let lock = File::create(room.join("draft.lock"))?;
    lock.try_lock()?;
    assert!(run("--backup-profile", &root, &backup).is_err());
    drop(lock);
    run("--backup-profile", &root, &backup)?;
    run("--verify-backup", &root, &backup)?;
    fs::rename(&root, tmp.path().join("original"))?;
    run("--restore-profile", &root, &backup)?;
    assert_eq!(Catalog::read(&studio)?.path(&studio, id)?, room);
    assert_eq!(fs::read(room.join("draft.json"))?, draft);
    assert_eq!(fs::read(room.join("video.json"))?, settings);
    assert_eq!(fs::read(room.join("presenter.json"))?, plan);
    assert!(!studio.join("draft.json").exists() && !room.join("notes.log").exists());
    check_scene(&studio, deck)?;
    fs::write(backup.join("SceneStudio/rooms/2/presenter.json"), b"{}")?;
    assert!(run("--verify-backup", &root, &backup).is_err());
    Ok(())
}
