//! Offline directory switch. The current profile is only renamed, never
//! removed. A fixed sibling guards the interval between the two moves.
use super::{Result, access, exists, publish, verified};
use orange_sessions::profile::{previous, repair_access};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(super) struct Verified {
    pub folder: PathBuf,
    pub release: String,
    pub contents: super::Contents,
    pub available: Option<u64>,
    pub identity: String,
}
impl Verified {
    pub fn read(folder: PathBuf) -> Result<Self> {
        let (index, identity, contents) = verified(&folder, None, None)?;
        let release = index.release;
        if release.len() > 64
            || release.is_empty()
            || !release
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        {
            return Err("无法识别备份程序版本".into());
        }
        Ok(Self {
            folder,
            release,
            contents,
            available: None,
            identity,
        })
    }
}

fn check_space(required: u64, available: Option<u64>) -> Result<()> {
    if available.is_some_and(|n| n < required) {
        return Err("本机资料盘可用空间不足，未开始还原。请释放空间后重新校验。".into());
    }
    Ok(())
}

#[test]
fn restore_space_rejects_known_shortfall_but_does_not_claim_a_reservation() {
    assert!(check_space(8192, Some(8191)).is_err());
    assert!(check_space(8192, Some(8192)).is_ok());
    assert!(check_space(8192, None).is_ok());
}

pub(super) fn unique(parent: &Path, kind: &str) -> Result<PathBuf> {
    let nonce = crate::production::nonce()?;
    Ok(parent.join(format!(
        "Orange-{kind}-{}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        &nonce[..10]
    )))
}

// Also honor older applications which held only per-room draft/lease locks.
// Never require that the old database is readable in order to rescue it.
fn old_locks(root: &Path) -> Result<Vec<File>> {
    let mut locked = vec![];
    let mut pin = |path: PathBuf| -> Result<()> {
        if exists(&path, false)? {
            let file = File::options().read(true).write(true).open(path)?;
            file.try_lock()
                .map_err(|_| "请先关闭旧版工作台并结束所有播出")?;
            locked.push(file);
        }
        Ok(())
    };
    for dir in [root.to_owned(), root.join("SceneStudio")] {
        if !exists(&dir, true)? {
            continue;
        }
        pin(dir.join("draft.lock"))?;
        let leases = dir.join("session-leases");
        if exists(&leases, true)? {
            for item in fs::read_dir(leases)? {
                pin(item?.path())?;
            }
        }
    }
    let rooms = root.join("SceneStudio/rooms");
    if exists(&rooms, true)? {
        for item in fs::read_dir(rooms)? {
            let item = item?;
            if item
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<i64>().ok())
                .is_some()
                && exists(&item.path(), true)?
            {
                pin(item.path().join("draft.lock"))?;
            }
        }
    }
    Ok(locked)
}

#[derive(Debug, PartialEq)]
pub(super) enum Outcome {
    Restored,
    Preserved(PathBuf),
    RolledBack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Repair {
    ReturnOriginal,
    KeepBoth,
}
pub(super) fn pending(root: &Path) -> Result<Option<Repair>> {
    if !exists(&previous(root), true)? {
        return Ok(None);
    }
    Ok(Some(if exists(root, true)? {
        Repair::KeepBoth
    } else {
        Repair::ReturnOriginal
    }))
}

fn finish(root: &Path, saved: PathBuf) -> Result<Outcome> {
    publish(&previous(root), &saved)
        .map_err(|_| "还原资料已就位，原件仍在保护目录。请使用资料管理继续保留原件。")?;
    Ok(Outcome::Preserved(saved))
}

pub(super) fn repair(root: &Path, expected: Repair) -> Result<Outcome> {
    let _guard = repair_access(root)?;
    if pending(root)? != Some(expected) {
        return Err("资料状态已经变化，请刷新后再次核对".into());
    }
    match expected {
        Repair::ReturnOriginal => {
            publish(&previous(root), root)?;
            Ok(Outcome::RolledBack)
        }
        Repair::KeepBoth => finish(root, unique(root.parent().ok_or("目录无效")?, "Original")?),
    }
}

pub(super) fn apply(root: &Path, backup: &Verified, had_profile: bool) -> Result<Outcome> {
    let _guard = access(root, true)?;
    if exists(root, true)? != had_profile {
        return Err("现有资料状态已变化，请重新确认".into());
    }
    let parent = root.parent().ok_or("目录无效")?;
    let folder = backup.folder.canonicalize()?;
    let current = if had_profile {
        root.canonicalize()?
    } else {
        parent
            .canonicalize()?
            .join(root.file_name().ok_or("目录无效")?)
    };
    if folder.starts_with(&current) || current.starts_with(&folder) {
        return Err("请将备份放在用户资料之外的独立目录".into());
    }
    check_space(
        backup.contents.payload_bytes,
        orange_sessions::storage::available(parent),
    )?;
    let tmp = super::private_stage(parent)?;
    let (_, _, staged) = verified(&backup.folder, Some(tmp.path()), Some(&backup.identity))?;
    if staged != backup.contents {
        return Err("还原内容与已核对的统计不一致，请重新校验。".into());
    }
    if !had_profile {
        publish(tmp.path(), root)?;
        return Ok(Outcome::Restored);
    }
    let saved = unique(parent, "Original")?;
    let pending = previous(root);
    let locks = old_locks(root)?;
    // MoveFileW cannot rename a directory containing our own open files.
    // Keep the separate, exclusive lifetime lock across both moves.
    #[cfg(windows)]
    drop(locks);
    publish(root, &pending)
        .map_err(|e| format!("无法保留现有资料，请关闭仍在使用此目录的程序。{e}"))?;
    #[cfg(not(windows))]
    drop(locks);
    promote(root, tmp.path(), saved)
}

fn promote(root: &Path, staged: &Path, saved: PathBuf) -> Result<Outcome> {
    if let Err(error) = publish(staged, root) {
        if publish(&previous(root), root).is_ok() {
            return Err(format!("还原未完成，原资料已放回。{error}").into());
        }
        return Err("还原中断，原件仍在保护目录，请从资料管理继续处理。".into());
    }
    finish(root, saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::Deck;
    use orange_sessions::profile::interrupted;

    fn backup(dir: &Path) -> Result<(PathBuf, Verified)> {
        let root = dir.join("Orange Streaming");
        let studio = root.join("SceneStudio");
        fs::create_dir_all(&studio)?;
        fs::write(
            studio.join("draft.json"),
            serde_json::to_vec(&Deck::default())?,
        )?;
        fs::write(studio.join("draft.lock"), [])?;
        let folder = dir.join("恢复 点");
        super::super::run("--backup-profile", &root, &folder)?;
        Ok((root, Verified::read(folder)?))
    }

    #[test]
    fn restore_never_switches_when_reviewed_contents_no_longer_match() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, mut checked) = backup(tmp.path())?;
        let original = root.join("SceneStudio/draft.json");
        let bytes = fs::read(&original)?;
        checked.contents.saved_scenes += 1;
        assert!(apply(&root, &checked, true).is_err());
        assert_eq!(fs::read(original)?, bytes);
        assert!(pending(&root)?.is_none());
        Ok(())
    }

    #[test]
    fn restore_preserves_original_invalid_data_and_rechecks_every_lock() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, backup) = backup(tmp.path())?;
        let draft = root.join("SceneStudio/draft.json");
        let original = fs::read(&draft)?;
        fs::write(&draft, b"damaged")?;
        fs::write(root.join("local-only.txt"), b"keep this")?;
        let room = root.join("SceneStudio/rooms/2");
        fs::create_dir_all(&room)?;
        fs::create_dir_all(root.join("session-leases"))?;
        assert!(apply(&root, &backup, false).is_err());
        let active = access(&root, false)?;
        assert!(apply(&root, &backup, true).is_err());
        drop(active);
        for path in [
            room.join("draft.lock"),
            root.join("session-leases/old"),
            root.join("SceneStudio/draft.lock"),
        ] {
            let handle = File::create(path)?;
            handle.try_lock()?;
            assert!(apply(&root, &backup, true).is_err());
            assert_eq!(fs::read(&draft)?, b"damaged");
            assert!(!interrupted(&root)?);
        }
        let Outcome::Preserved(saved) = apply(&root, &backup, true)? else {
            panic!("lost previous directory")
        };
        assert_eq!(fs::read(&draft)?, original);
        assert!(!root.join("local-only.txt").exists());
        assert_eq!(fs::read(saved.join("SceneStudio/draft.json"))?, b"damaged");
        assert_eq!(fs::read(saved.join("local-only.txt"))?, b"keep this");
        assert!(saved.join("SceneStudio/rooms/2/draft.lock").is_file());
        assert!(!interrupted(&root)?);
        assert_eq!(Verified::read(backup.folder)?.identity, backup.identity);
        Ok(())
    }

    #[test]
    fn changing_verified_manifest_or_data_cannot_displace_the_current_directory() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, backup) = backup(tmp.path())?;
        let path = backup.folder.join(super::super::INDEX);
        let data = fs::read(&path)?;
        let mut changed = data.clone();
        changed.push(b' ');
        fs::write(&path, changed)?;
        assert!(Verified::read(backup.folder.clone()).is_ok());
        assert!(apply(&root, &backup, true).is_err());
        fs::write(path, data)?;
        fs::write(backup.folder.join("SceneStudio/draft.json"), b"{}")?;
        assert!(apply(&root, &backup, true).is_err());
        assert!(root.join("SceneStudio/draft.lock").exists());
        assert!(!interrupted(&root)?);
        assert_eq!(
            fs::read_dir(tmp.path())?
                .filter_map(|v| v.ok())
                .filter(|e| e.path().is_dir())
                .count(),
            2
        );
        Ok(())
    }

    #[test]
    fn previous_directory_recovers_both_interruption_points_without_overwrite() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, backup) = backup(tmp.path())?;
        let old = previous(&root);
        fs::write(root.join("original"), b"preserve")?;
        publish(&root, &old)?;
        assert_eq!(pending(&root)?, Some(Repair::ReturnOriginal));
        assert!(access(&root, false).is_err());
        assert!(super::super::run("--restore-profile", &root, &backup.folder).is_err());
        assert!(!root.exists());
        assert!(repair(&root, Repair::KeepBoth).is_err());
        assert_eq!(repair(&root, Repair::ReturnOriginal)?, Outcome::RolledBack);
        assert_eq!(fs::read(root.join("original"))?, b"preserve");

        publish(&root, &old)?;
        fs::create_dir(&root)?;
        fs::write(root.join("new"), b"new")?;
        assert!(access(&root, false).is_err());
        assert_eq!(pending(&root)?, Some(Repair::KeepBoth));
        assert!(repair(&root, Repair::ReturnOriginal).is_err());
        let Outcome::Preserved(saved) = repair(&root, Repair::KeepBoth)? else {
            panic!()
        };
        assert!(access(&root, false).is_ok());
        assert_eq!(fs::read(root.join("new"))?, b"new");
        assert_eq!(fs::read(saved.join("original"))?, b"preserve");
        Ok(())
    }

    #[test]
    fn failed_promotion_rolls_back_or_preserves_both_directories() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, _) = backup(tmp.path())?;
        let old = previous(&root);
        let not_staged = tmp.path().join("absent");
        let saved = tmp.path().join("preserved");
        publish(&root, &old)?;
        assert!(promote(&root, &not_staged, saved.clone()).is_err());
        assert!(root.join("SceneStudio/draft.json").is_file() && !old.exists());
        publish(&root, &old)?;
        fs::create_dir(&root)?;
        assert!(promote(&root, &not_staged, saved).is_err());
        assert!(root.is_dir() && old.join("SceneStudio/draft.json").is_file());
        assert!(interrupted(&root)?);
        Ok(())
    }

    #[test]
    fn initial_restore_and_nested_backup_are_distinct() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, mut backup) = backup(tmp.path())?;
        let nested = root.join("accidental-backup");
        publish(&backup.folder, &nested)?;
        backup.folder = nested;
        assert!(apply(&root, &backup, true).is_err());
        assert!(!interrupted(&root)?);
        let second = tempfile::tempdir()?;
        let fresh = second.path().join("Orange Streaming");
        assert_eq!(apply(&fresh, &backup, false)?, Outcome::Restored);
        assert!(fresh.join("SceneStudio/draft.json").is_file());
        assert!(!fresh.join(super::super::INDEX).exists());
        Ok(())
    }
}
