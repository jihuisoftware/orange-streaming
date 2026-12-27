//! Offline same-user recovery. Never construct a path from a manifest entry.
use orange_program::scene::{Deck, ImageStore};
use orange_sessions::{
    Result,
    profile::{access, inspect_database, snapshot},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod manager;
#[cfg(any(windows, target_os = "macos"))]
mod restore;
#[cfg(test)]
mod tests;

const INDEX: &str = "orange-profile.json";
const LIMIT: u64 = 16 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    os: String,
    release: String,
    files: BTreeMap<String, String>,
}

pub(crate) fn exists(path: &Path, dir: bool) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("用户资料不能包含重解析点".into());
        }
    }
    if meta.is_symlink() || !(if dir { meta.is_dir() } else { meta.is_file() }) {
        return Err("资料文件类型不正确或包含符号链接".into());
    }
    Ok(true)
}
fn digest(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn check_scene(base: &Path, deck: Deck) -> Result<()> {
    deck.validate()?;
    let store = ImageStore::new(base);
    for scene in &deck.scenes {
        for digest in scene.layers.iter().flat_map(|l| l.image_digests()) {
            if !exists(&base.join("scene-images").join(digest), false)? {
                return Err("场景图片缺失".into());
            }
        }
        store.load(scene)?;
        for clip in scene.media_files() {
            store.open_clip(clip)?;
        }
    }
    Ok(())
}

/// Derived while verifying the actual files. Deliberately not a field of
/// the on-disk manifest: older backups and readers keep the same format.
#[derive(Clone, Copy, Serialize, Default, Debug, PartialEq, Eq)]
struct Contents {
    entries: u64,
    payload_bytes: u64,
    local_rooms: u64,
    studio_rooms: u64,
    saved_scenes: u64,
    sessions: u64,
    recording_entries: u64,
    recording_copies: u64,
    image_files: u64,
    media_files: u64,
    character_packs: u64,
    presenter_sheets: u64,
    video_profiles: u64,
    playlists: u64,
    playlist_entries: u64,
    stale_playlists: u64,
    card_decks: u64,
    prepared_cards: u64,
}

#[derive(Default)]
struct Inventory {
    files: BTreeMap<String, String>,
    contents: Contents,
}
impl Inventory {
    fn add(&mut self, base: &Path, path: &Path, hash: String) -> Result<()> {
        let key = path
            .strip_prefix(base)?
            .to_str()
            .ok_or("资料路径无效")?
            .replace('\\', "/");
        self.files.insert(key, hash);
        Ok(())
    }
    // A missing output means verification only. Restoration hashes the staged bytes.
    fn file(
        &mut self,
        base: &Path,
        output: Option<&Path>,
        path: &Path,
        db_snapshot: bool,
    ) -> Result<String> {
        let dest = output.map(|out| out.join(path.strip_prefix(base).unwrap()));
        if let Some(to) = &dest {
            fs::create_dir_all(to.parent().unwrap())?;
            if db_snapshot {
                snapshot(path, to)?;
            } else {
                let mut target = File::create_new(to)?;
                io::copy(&mut File::open(path)?, &mut target)?;
                target.sync_all()?;
            }
        }
        let mut hash = Sha256::new();
        let length = io::copy(&mut File::open(dest.as_deref().unwrap_or(path))?, &mut hash)?;
        self.contents.payload_bytes = self
            .contents
            .payload_bytes
            .checked_add(length)
            .ok_or("备份文件总量超出范围")?;
        let hash = format!("{:x}", hash.finalize());
        self.add(base, path, hash.clone())?;
        Ok(hash)
    }
}

fn inventory(base: &Path, output: Option<&Path>, backup: bool) -> Result<Inventory> {
    if !exists(base, true)? {
        return Err("资料目录不存在".into());
    }
    let mut files = Inventory::default();
    let mut locks = Vec::new();
    for sub in ["", "SceneStudio"] {
        let before = files.files.len();
        let dir = base.join(sub);
        let check = output.unwrap_or(base).join(sub);
        if !exists(&dir, true)? {
            continue;
        }
        if backup {
            // Older workers and scene editors do not hold the shared profile lock.
            let mut legacy = vec![dir.join("draft.lock")];
            let leases = dir.join("session-leases");
            if exists(&leases, true)? {
                for item in fs::read_dir(leases)? {
                    legacy.push(item?.path());
                }
            }
            for path in legacy {
                if exists(&path, false)? {
                    let lock = File::options().read(true).write(true).open(path)?;
                    lock.try_lock()
                        .map_err(|_| "请关闭场景编辑器并结束所有播出")?;
                    locks.push(lock);
                }
            }
        }
        let images = dir.join("scene-images");
        if exists(&images, true)? {
            for media in [false, true] {
                let folder = if media {
                    images.join("media")
                } else {
                    images.clone()
                };
                if !exists(&folder, true)? {
                    continue;
                }
                for entry in fs::read_dir(folder)? {
                    let path = entry?.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let key = if media {
                        let Some((key, "mp4" | "m4a" | "mp3" | "wav")) = name.split_once('.')
                        else {
                            continue;
                        };
                        key
                    } else {
                        name
                    };
                    if !digest(key) {
                        continue;
                    }
                    if !exists(&path, false)? || files.file(base, output, &path, false)? != key {
                        return Err("场景素材内容已变化".into());
                    }
                    if media {
                        files.contents.media_files += 1;
                    } else {
                        files.contents.image_files += 1;
                    }
                }
            }
        }
        let db = dir.join("studio.sqlite3");
        if exists(&db, false)? {
            for suffix in ["-wal", "-shm", "-journal"] {
                if exists(&dir.join(format!("studio.sqlite3{suffix}")), false)? && !backup {
                    return Err("备份资料库含有额外日志文件".into());
                }
            }
            files.file(base, output, &db, backup)?;
            let stats = inspect_database(&check.join("studio.sqlite3"), |deck| {
                files.contents.saved_scenes += deck.scenes.len() as u64;
                check_scene(&check, deck)
            })?;
            #[cfg(windows)]
            if sub != "SceneStudio" {
                let (count, entries, stale) =
                    crate::room::playlists::inventory(&check.join("studio.sqlite3"))?;
                files.contents.playlists += count;
                files.contents.playlist_entries += entries;
                files.contents.stale_playlists += stale;
            }
            files.contents.local_rooms += stats.rooms;
            files.contents.card_decks += stats.card_decks;
            files.contents.prepared_cards += stats.prepared_cards;
            files.contents.sessions += stats.sessions;
            files.contents.recording_entries += stats.recording_entries;
            files.contents.recording_copies += stats.copies;
        }
        if sub == "SceneStudio" {
            use crate::scene_studio::rooms::{Catalog, FILE};
            let index = dir.join(FILE);
            if exists(&index, false)? {
                files.file(base, output, &index, false)?;
            }
            let rooms = Catalog::read(&check)?;
            // Validate every numeric room directory; never adopt an orphan
            // if the catalog was truncated or removed.
            if exists(&dir.join("rooms"), true)? {
                for entry in fs::read_dir(dir.join("rooms"))? {
                    let entry = entry?;
                    let name = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| "无效房间路径")?;
                    if name.starts_with('.') && !entry.file_type()?.is_dir() {
                        continue;
                    }
                    let id = name.parse::<i64>().map_err(|_| "无效房间编号")?;
                    if id <= 1 || id.to_string() != name || !rooms.ids().contains(&id) {
                        return Err("房间目录与清单不匹配，请先核对资料".into());
                    }
                }
            }
            for id in rooms.ids() {
                let src = rooms.path(&dir, id)?;
                let dst = rooms.path(&check, id)?;
                if backup && id != 1 && exists(&src.join("draft.lock"), false)? {
                    let lock = File::options()
                        .read(true)
                        .write(true)
                        .open(src.join("draft.lock"))?;
                    lock.try_lock().map_err(|_| "请先关闭所有独立房间")?;
                    locks.push(lock);
                }
                let draft = src.join("draft.json");
                let cards = src.join(crate::production::card_deck::storage::FILE);
                let card_deck = if exists(&cards, false)? {
                    if fs::metadata(&cards)?.len()
                        > crate::production::card_deck::storage::MAX_BYTES
                    {
                        return Err("信息卡文件过大".into());
                    }
                    files.file(base, output, &cards, false)?;
                    let deck = crate::production::card_deck::storage::read(
                        &dst.join(crate::production::card_deck::storage::FILE),
                    )?;
                    files.contents.card_decks += 1;
                    files.contents.prepared_cards += deck.cards.len() as u64;
                    Some(deck)
                } else {
                    None
                };
                let playlist = src.join(crate::production::playlist::preset::ROOM_FILE);
                let list = if exists(&playlist, false)? {
                    if fs::metadata(&playlist)?.len()
                        > crate::production::playlist::preset::MAX_BYTES
                    {
                        return Err("房间轮播设置过大".into());
                    }
                    files.file(base, output, &playlist, false)?;
                    crate::production::playlist::preset::Preset::read_room(&dst)?
                } else {
                    None
                };
                if exists(&draft, false)? {
                    files.file(base, output, &draft, false)?;
                    let file = File::open(dst.join("draft.json"))?;
                    if file.metadata()?.len() > crate::scene_studio::MAX_DRAFT {
                        return Err("草稿过大".into());
                    }
                    let deck: Deck = serde_json::from_reader(io::BufReader::new(file))?;
                    files.contents.saved_scenes += deck.scenes.len() as u64;
                    if let Some(list) = &list
                        && (list.check(&deck.scenes).is_err()
                            || list.check_cards(card_deck.as_ref()).is_err())
                    {
                        files.contents.stale_playlists += 1;
                    }
                    check_scene(&check, deck)?;
                } else if let Some(list) = &list
                    && (list.check(&Deck::default().scenes).is_err()
                        || list.check_cards(card_deck.as_ref()).is_err())
                {
                    files.contents.stale_playlists += 1;
                }
                if let Some(list) = list {
                    files.contents.playlists += 1;
                    files.contents.playlist_entries += list.len() as u64;
                }
                let video = src.join("video.json");
                if exists(&video, false)? {
                    files.file(base, output, &video, false)?;
                    crate::production::load_video(&dst.join("video.json"))?;
                    files.contents.video_profiles += 1;
                }
                let plan = src.join("presenter.json");
                if exists(&plan, false)? {
                    files.file(base, output, &plan, false)?;
                    crate::production::host::check_backup(&dst.join("presenter.json"))?;
                    files.contents.presenter_sheets += 1;
                }
            }
            if files.files.len() > before {
                files.contents.studio_rooms = rooms.ids().count() as u64;
            }
        }
    }
    let library = base.join("characters");
    if exists(&library, true)? {
        for entry in fs::read_dir(library)? {
            let path = entry?.path();
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| digest(n))
            else {
                continue;
            };
            if !exists(&path, true)? {
                return Err("角色包缺失".into());
            }
            let pack = orange_avatar::Pack::from_directory(&path)?;
            if pack.digest() != name {
                return Err("角色包校验失败".into());
            }
            if let Some(out) = output {
                pack.install(&out.join("characters"))?;
            }
            files.add(base, &path, name.to_owned())?;
            files.contents.character_packs += 1;
            // A character directory is a single digest entry, but its
            // manifest and every materialized asset need disk space.
            for bytes in std::iter::once(&pack.manifest).chain(pack.files.values()) {
                files.contents.payload_bytes = files
                    .contents
                    .payload_bytes
                    .checked_add(bytes.len() as u64)
                    .ok_or("角色素材总量超出范围")?;
            }
        }
    }
    if files.files.is_empty() {
        return Err("没有可备份的资料".into());
    }
    files.contents.entries = files.files.len() as u64;
    Ok(files)
}

fn private_stage(parent: &Path) -> Result<tempfile::TempDir> {
    let mut staging = tempfile::Builder::new();
    staging.prefix(".orange-profile-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staging.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(staging.tempdir_in(parent)?)
}

fn stage(target: &Path) -> Result<tempfile::TempDir> {
    if exists(target, true)? {
        return Err("目标已存在，请保留原资料并改用新目录".into());
    }
    private_stage(target.parent().ok_or("目录无效")?)
}

#[cfg(any(windows, target_os = "macos"))]
fn report(backup: &restore::Verified) -> Result<String> {
    // Do not copy arbitrary labels, locations or identifiers from a profile.
    let mut parts = backup.release.split('.');
    let numeric = parts
        .by_ref()
        .take(3)
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        .count()
        == 3
        && parts.next().is_none();
    let data = serde_json::json!({"schema":1,"version":env!("CARGO_PKG_VERSION"),
        "source_version":numeric.then_some(&backup.release),"os":std::env::consts::OS,
        "contents":backup.contents,"includes_recording_files":false,"includes_studio_targets":false});
    Ok(serde_json::to_string_pretty(&data)?)
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn inspect(folder: &Path, output: &Path) -> Result<()> {
    let output = std::path::absolute(output)?;
    let parent = output.parent().ok_or("请选择新的报告文件名")?;
    if parent.canonicalize()?.starts_with(folder.canonicalize()?) {
        return Err("请把摘要保存在备份文件夹以外".into());
    }
    let checked = restore::Verified::read(folder.into())?;
    let text = report(&checked)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    writeln!(file, "{text}")?;
    file.as_file().sync_all()?;
    file.persist_noclobber(output)
        .map_err(|_| "无法保存摘要，请选择新的文件名并核对目录权限")?;
    Ok(())
}

pub(crate) fn run(action: &str, root: &Path, folder: &Path) -> Result<()> {
    let folder = std::path::absolute(folder)?;
    let _guard = if action == "--verify-backup" {
        None
    } else {
        Some(access(root, true)?)
    };
    if action == "--backup-profile" {
        if folder
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case(".orange-streaming-restore-previous"))
        {
            return Err("该目录名保留给还原操作，请换用其他目录".into());
        }
        if folder
            .parent()
            .ok_or("目录无效")?
            .canonicalize()?
            .starts_with(root.canonicalize()?)
        {
            return Err("请选择用户资料之外的备份目录".into());
        }
        let tmp = stage(&folder)?;
        let files = inventory(root, Some(tmp.path()), true)?.files;
        let bytes = serde_json::to_vec_pretty(&Manifest {
            version: 1,
            os: std::env::consts::OS.into(),
            release: env!("CARGO_PKG_VERSION").into(),
            files,
        })?;
        if bytes.len() as u64 > LIMIT {
            return Err("备份清单过大".into());
        }
        let mut index = File::create_new(tmp.path().join(INDEX))?;
        index.write_all(&bytes)?;
        index.sync_all()?;
        drop(index);
        publish(tmp.path(), &folder)?;
        return Ok(());
    }
    let tmp = match action {
        "--restore-profile" => Some(stage(root)?),
        "--verify-backup" => None,
        _ => return Err("未知的资料操作".into()),
    };
    verified(&folder, tmp.as_ref().map(|t| t.path()), None)?;
    if let Some(tmp) = tmp {
        publish(tmp.path(), root)?;
    }
    Ok(())
}

fn publish(source: &Path, target: &Path) -> Result<()> {
    if exists(target, true)? {
        return Err("目标目录已存在，请保留原件".into());
    }
    // Do not replace a directory created between the check and the move.
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::MoveFileW, core::HSTRING};
        unsafe {
            MoveFileW(
                &HSTRING::from(source.as_os_str()),
                &HSTRING::from(target.as_os_str()),
            )?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let from = CString::new(source.as_os_str().as_bytes())?;
        let to = CString::new(target.as_os_str().as_bytes())?;
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    fs::rename(source, target)?;
    Ok(())
}

// Re-read the manifest and validate the exact bytes that will be used.
// A previous successful UI check never authorizes a different backup.
fn verified(
    folder: &Path,
    staged: Option<&Path>,
    expected: Option<&str>,
) -> Result<(Manifest, String, Contents)> {
    use std::io::Read;
    let index = folder.join(INDEX);
    if !exists(folder, true)? || !exists(&index, false)? {
        return Err("未找到有效备份清单".into());
    }
    let mut bytes = Vec::new();
    File::open(index)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("备份清单过大".into());
    }
    let identity = format!("{:x}", Sha256::digest(&bytes));
    if expected.is_some_and(|old| old != identity) {
        return Err("备份清单已变化，请重新选择并校验".into());
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    if manifest.version != 1 || manifest.os != std::env::consts::OS {
        return Err("备份格式或系统不匹配".into());
    }
    let checked = inventory(folder, staged, false)?;
    if checked.files != manifest.files {
        return Err("备份不完整或内容已变化".into());
    }
    Ok((manifest, identity, checked.contents))
}
