//! A shared lifetime lock permits multiple programmes, but no concurrent profile transfer.
use super::Result;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File},
    path::Path,
};

/// While a graphical restore is switching directories, this fixed sibling
/// holds the *whole* previous profile. Never create a blank profile over a
/// half-finished switch, including on first startup after a crash.
pub fn previous(root: &Path) -> std::path::PathBuf {
    root.with_file_name(".orange-streaming-restore-previous")
}

pub fn interrupted(root: &Path) -> Result<bool> {
    match fs::symlink_metadata(previous(root)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub fn access(root: &Path, exclusive: bool) -> Result<File> {
    let lock = acquire(root, exclusive)?;
    if interrupted(root)? {
        return Err("上次资料还原尚未完成，请先打开资料管理处理原件".into());
    }
    Ok(lock)
}

/// The only caller allowed past the interrupted-restore check is the
/// explicit, offline original-preservation operation.
pub fn repair_access(root: &Path) -> Result<File> {
    acquire(root, true)
}

fn acquire(root: &Path, exclusive: bool) -> Result<File> {
    let parent = root.parent().ok_or("无法定位用户资料目录")?;
    fs::create_dir_all(parent)?;
    // Keep the lock outside the profile so it also guards first launch during restore.
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(parent.join(".orange-streaming-profile.lock"))?;
    if exclusive {
        lock.try_lock()
    } else {
        lock.try_lock_shared()
    }
    .map_err(|_| "用户资料正在使用，请先关闭工作台、结束所有播出或等待备份还原完成")?;
    Ok(lock)
}

pub fn snapshot(source: &Path, target: &Path) -> Result<()> {
    let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.backup("main", target, None)?;
    // A snapshot is one self-contained file, including commits still in the source WAL.
    let copy = Connection::open_with_flags(target, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    copy.pragma_update(None, "journal_mode", "DELETE")?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseCounts {
    pub rooms: u64,
    pub sessions: u64,
    pub recording_entries: u64,
    pub copies: u64,
    pub card_decks: u64,
    pub prepared_cards: u64,
}

pub fn check_database(
    path: &Path,
    check_scene: impl FnMut(orange_program::scene::Deck) -> Result<()>,
) -> Result<()> {
    inspect_database(path, check_scene).map(|_| ())
}

/// Count only recognized tables on the same read-only connection used for
/// integrity checks. Do not resolve any recording path from the database.
pub fn inspect_database(
    path: &Path,
    mut check_scene: impl FnMut(orange_program::scene::Deck) -> Result<()>,
) -> Result<DatabaseCounts> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    if db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok"
        || db.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err("资料库完整性检查未通过".into());
    }
    if !db.table_exists(None, "rooms")? && !db.table_exists(None, "broadcasts")? {
        return Err("未找到房间或场次记录表".into());
    }
    if db.table_exists(None, "room_scenes")? {
        let mut stmt = db.prepare("SELECT contents FROM room_scenes")?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            check_scene(serde_json::from_str(&row?)?)?;
        }
    }
    let mut card_decks = 0;
    let mut prepared_cards = 0;
    if db.table_exists(None, "room_card_decks")? {
        use orange_program::scene::card::deck::{Deck, MAX_BYTES};
        let mut stmt = db.prepare(
            "SELECT CASE WHEN length(CAST(contents AS BLOB))<=?1 THEN contents ELSE '' END
             FROM room_card_decks WHERE contents IS NOT NULL",
        )?;
        for row in stmt.query_map([MAX_BYTES], |r| r.get::<_, String>(0))? {
            let cards = Deck::from_json(row?.as_bytes())?;
            card_decks += 1;
            prepared_cards += cards.cards.len() as u64;
        }
    }
    let count = |table: &str, query: &str| -> Result<u64> {
        if !db.table_exists(None, table)? {
            return Ok(0);
        }
        Ok(db.query_row(query, [], |r| r.get(0))?)
    };
    Ok(DatabaseCounts {
        card_decks,
        prepared_cards,
        rooms: count("rooms", "SELECT count(*) FROM rooms")?,
        sessions: count("broadcasts", "SELECT count(*) FROM broadcasts")?,
        recording_entries: count("local_recordings", "SELECT count(*) FROM local_recordings")?,
        copies: count("recording_copies", "SELECT count(*) FROM recording_copies")?,
    })
}

#[test]
fn inspection_counts_history_without_accessing_linked_recordings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("archive");
    let db = Connection::open(&file)?;
    db.execute_batch("CREATE TABLE rooms(title TEXT); INSERT INTO rooms VALUES('private title');
        CREATE TABLE broadcasts(id TEXT); INSERT INTO broadcasts VALUES ('one'), ('two');
        CREATE TABLE local_recordings(path TEXT); INSERT INTO local_recordings VALUES ('missing'),('other'),('third');
        CREATE TABLE recording_copies(path TEXT); INSERT INTO recording_copies VALUES ('outside');")?;
    drop(db);
    assert_eq!(
        inspect_database(&file, |_| Ok(()))?,
        DatabaseCounts {
            rooms: 1,
            sessions: 2,
            recording_entries: 3,
            copies: 1,
            ..Default::default()
        }
    );
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn snapshot_includes_wal_commits_but_not_uncommitted_edits() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let src = temp.path().join("profile");
    let dest = temp.path().join("copy");
    let db = Connection::open(&src)?;
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE rooms(title TEXT); INSERT INTO rooms VALUES ('原房间'); BEGIN; UPDATE rooms SET title='编辑中';")?;
    snapshot(&src, &dest)?;
    check_database(&dest, |_| Ok(()))?;
    let copy = Connection::open(dest)?;
    assert_eq!(
        copy.query_row("SELECT title FROM rooms", [], |r| r.get::<_, String>(0))?,
        "原房间"
    );
    assert_eq!(
        copy.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))?,
        "delete"
    );
    Ok(())
}
