use super::*;
use orange_program::scene::{Input, Scene, media::Clip};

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
    #[cfg(any(windows, target_os = "macos"))]
    {
        let summary = restore::Verified::read(backup.clone())?.contents;
        assert_eq!(summary.character_packs, 1);
        assert_eq!(summary.studio_rooms, 1);
        assert_eq!(summary.saved_scenes, deck.scenes.len() as u64);
        // The bundled OrangeLive template has one clip, separate from the pulse fixture.
        assert_eq!(summary.media_files, 2);
        assert_eq!(fs::read_dir(studio.join("scene-images/media"))?.count(), 2);
        assert!(summary.image_files > 0);
        fn total(dir: &Path) -> Result<u64> {
            let mut bytes = 0;
            for item in fs::read_dir(dir)? {
                let item = item?;
                if item.file_type()?.is_dir() {
                    bytes += total(&item.path())?;
                } else if item.file_name() != INDEX {
                    bytes += item.metadata()?.len();
                }
            }
            Ok(bytes)
        }
        assert_eq!(summary.payload_bytes, total(&backup)?);
    }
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
    fs::write(room.join("publish-targets.dpapi"), b"not-for-transfer")?;
    fs::write(room.join("publish-targets.keychain"), [93u8; 32])?;
    let lock = File::create(room.join("draft.lock"))?;
    lock.try_lock()?;
    assert!(run("--backup-profile", &root, &backup).is_err());
    drop(lock);
    run("--backup-profile", &root, &backup)?;
    run("--verify-backup", &root, &backup)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        let output = tmp.path().join("review.json");
        inspect(&backup, &output)?;
        let text = fs::read_to_string(&output)?;
        let v: serde_json::Value = serde_json::from_str(&text)?;
        let c = &v["contents"];
        assert_eq!(c["studio_rooms"], 2);
        assert_eq!(c["video_profiles"], 1);
        assert_eq!(c["presenter_sheets"], 1);
        assert_eq!(c["saved_scenes"], deck.scenes.len() as u64);
        assert_eq!(v["includes_recording_files"], false);
        assert_eq!(v["includes_studio_targets"], false);
        for private in [
            "第二间",
            "测试间",
            "notes.log",
            "not-for-transfer",
            "publish-targets",
            "SceneStudio",
            "3400kbps",
        ] {
            assert!(!text.contains(private));
        }
        assert!(inspect(&backup, &output).is_err());
        assert_eq!(fs::read_to_string(&output)?, text);
        assert!(inspect(&backup, &backup.join("summary.json")).is_err());
        assert!(!backup.join("summary.json").exists());
    }
    fs::rename(&root, tmp.path().join("original"))?;
    run("--restore-profile", &root, &backup)?;
    assert_eq!(Catalog::read(&studio)?.path(&studio, id)?, room);
    assert_eq!(fs::read(room.join("draft.json"))?, draft);
    assert!(!room.join("publish-targets.dpapi").exists());
    assert!(!room.join("publish-targets.keychain").exists());
    assert_eq!(fs::read(room.join("video.json"))?, settings);
    assert_eq!(fs::read(room.join("presenter.json"))?, plan);
    assert!(!studio.join("draft.json").exists() && !room.join("notes.log").exists());
    check_scene(&studio, deck)?;
    fs::write(backup.join("SceneStudio/rooms/2/presenter.json"), b"{}")?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        let path = tmp.path().join("rejected.json");
        assert!(inspect(&backup, &path).is_err());
        assert!(!path.exists());
    }
    assert!(run("--verify-backup", &root, &backup).is_err());
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn card_decks_restore_per_room_without_text_in_the_summary() -> Result<()> {
    use crate::production::card_deck::storage;
    use crate::scene_studio::rooms::Catalog;
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("local");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    let (rooms, id) = Catalog::edit(&studio, None, "Other")?;
    let extra = rooms.path(&studio, id)?;
    fs::create_dir_all(&extra)?;
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/PetStreet.orange-cards");
    let mut deck = storage::read(&example)?;
    fs::copy(&example, studio.join(storage::FILE))?;
    deck.cards.truncate(2);
    deck.cards[0].text = "private room text".into();
    fs::write(extra.join(storage::FILE), serde_json::to_vec(&deck)?)?;
    let backup = temp.path().join("backup");
    run("--backup-profile", &root, &backup)?;
    run("--verify-backup", &root, &backup)?;
    let report = temp.path().join("inventory.json");
    inspect(&backup, &report)?;
    let bytes = fs::read_to_string(report)?;
    assert!(!bytes.contains("private room text"));
    let status: serde_json::Value = serde_json::from_str(&bytes)?;
    assert_eq!(status["contents"]["card_decks"], 2);
    assert_eq!(status["contents"]["prepared_cards"], 6);
    fs::rename(&root, temp.path().join("source"))?;
    run("--restore-profile", &root, &backup)?;
    assert_eq!(
        storage::read(&studio.join(storage::FILE))?,
        storage::read(&example)?
    );
    assert_eq!(storage::read(&extra.join(storage::FILE))?, deck);
    fs::write(backup.join("SceneStudio").join(storage::FILE), b"{}")?;
    assert!(run("--verify-backup", &root, &backup).is_err());
    fs::write(studio.join(storage::FILE), b"{}")?;
    let invalid = temp.path().join("invalid");
    assert!(run("--backup-profile", &root, &invalid).is_err() && !invalid.exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn room_card_decks_backup_counts_both_stores_and_rejects_broken_sqlite_cards() -> Result<()> {
    use crate::{production::card_deck::storage, room::RoomStore};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("profile");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    let mut d = orange_program::scene::card::deck::Deck::from_json(include_bytes!(
        "../../../../assets/templates/PetStreet.orange-cards"
    ))?;
    storage::install(&d, &studio)?;
    let file = root.join("studio.sqlite3");
    let db = RoomStore::initialize(rusqlite::Connection::open(&file)?)?;
    d.cards.truncate(2);
    d.cards[0].text = "private Windows room display".into();
    db.save_card_deck(db.active_id(), 0, Some(&d))?;
    drop(db);
    let backup = tmp.path().join("backup");
    run("--backup-profile", &root, &backup)?;
    let report = tmp.path().join("inventory.json");
    inspect(&backup, &report)?;
    let raw = fs::read_to_string(&report)?;
    assert!(!raw.contains("private Windows room display"));
    let summary: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(summary["contents"]["card_decks"], 2);
    assert_eq!(summary["contents"]["prepared_cards"], 6);
    fs::rename(&root, tmp.path().join("original"))?;
    run("--restore-profile", &root, &backup)?;
    let db = RoomStore::initialize(rusqlite::Connection::open(&file)?)?;
    assert_eq!(db.card_deck(), Ok((1, Some(d))));
    db.save_card_deck(db.active_id(), 1, None)?;
    drop(db);
    let counts = inspect_database(&file, |_| Ok(()))?;
    assert_eq!(counts.card_decks, 0);
    assert_eq!(counts.prepared_cards, 0);
    rusqlite::Connection::open(&file)?.execute("UPDATE room_card_decks SET contents='{}'", [])?;
    let invalid = tmp.path().join("broken");
    assert!(run("--backup-profile", &root, &invalid).is_err() && !invalid.exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn room_playlist_backup_restores_stale_refs_without_granting_permissions() -> Result<()> {
    use crate::{production::playlist::preset::Preset, room::RoomStore};
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("room");
    fs::create_dir_all(&root)?;
    let file = root.join("studio.sqlite3");
    let db = RoomStore::initialize(rusqlite::Connection::open(&file)?)?;
    let mut cards = orange_program::scene::card::deck::Deck::from_json(include_bytes!(
        "../../../../assets/templates/PetStreet.orange-cards"
    ))?;
    cards.cards[0].text = "private display".into();
    let playlist = Preset::linked_example(&db.scenes()?.scenes, &cards);
    db.save_card_deck(1, 0, Some(&cards))?;
    db.save_playlist(1, 0, Some(&playlist))?;
    db.save_card_deck(1, 1, None)?;
    drop(db);
    let backup = dir.path().join("backup");
    run("--backup-profile", &root, &backup)?;
    let report = dir.path().join("report.json");
    inspect(&backup, &report)?;
    let raw = fs::read_to_string(report)?;
    assert!(!raw.contains("private display"));
    let data: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(data["contents"]["playlists"], 1);
    assert_eq!(data["contents"]["stale_playlists"], 1);
    assert_eq!(data["contents"]["playlist_entries"], 2);
    fs::rename(&root, dir.path().join("source"))?;
    run("--restore-profile", &root, &backup)?;
    let db = RoomStore::initialize(rusqlite::Connection::open(&file)?)?;
    assert_eq!(db.playlist(), Ok((1, Some(playlist.clone()))));
    assert!(db.review_playlist(1, 1, &playlist).is_err());
    let raw = serde_json::to_string(&playlist)?;
    for field in [
        "private display",
        "narration",
        "finish_after",
        "session_id",
        "captures",
    ] {
        assert!(!raw.contains(field));
    }
    Ok(())
}
#[test]
fn backup_restores_per_room_playlists_and_flags_stale_refs_without_losing_them() -> Result<()> {
    use crate::production::playlist::preset::{Preset, ROOM_FILE};
    use crate::scene_studio::rooms::Catalog;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("用户");
    let studio = root.join("SceneStudio");
    fs::create_dir_all(&studio)?;
    let (catalog, id) = Catalog::edit(&studio, None, "副本")?;
    let second = catalog.path(&studio, id)?;
    fs::create_dir_all(&second)?;
    let mut deck = Deck::default();
    let first = Preset::fixture(&deck.scenes, &[1, 2, 1], 3);
    let other = Preset::fixture(&deck.scenes, &[2, 1], 0);
    first.install(&studio, &deck.scenes)?;
    other.install(&second, &deck.scenes)?;
    deck.scenes[0].background = [222, 23, 77];
    fs::write(second.join("draft.json"), serde_json::to_vec(&deck)?)?;
    let target = tmp.path().join("backup");
    run("--backup-profile", &root, &target)?;
    run("--verify-backup", &root, &target)?;
    let output = tmp.path().join("summary.json");
    inspect(&target, &output)?;
    let info: serde_json::Value = serde_json::from_slice(&fs::read(&output)?)?;
    assert_eq!(info["contents"]["playlists"], 2);
    assert_eq!(info["contents"]["playlist_entries"], 5);
    assert_eq!(info["contents"]["stale_playlists"], 1);
    assert!(!info.to_string().contains("scene_sha256"));
    fs::rename(&root, tmp.path().join("original"))?;
    run("--restore-profile", &root, &target)?;
    assert_eq!(Preset::read_room(&studio)?, Some(first));
    assert_eq!(Preset::read_room(&second)?, Some(other.clone()));
    assert!(other.check(&deck.scenes).is_err());
    let file = target.join("SceneStudio").join(ROOM_FILE);
    let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
    raw["items"][0]["scene_sha256"] = "not a digest".into();
    fs::write(file, serde_json::to_vec(&raw)?)?;
    assert!(run("--verify-backup", &root, &target).is_err());
    fs::write(second.join(ROOM_FILE), b"{}")?;
    let invalid = tmp.path().join("invalid");
    assert!(run("--backup-profile", &root, &invalid).is_err());
    assert!(!invalid.exists());
    Ok(())
}
