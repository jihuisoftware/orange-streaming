//! Local studio handoff. Only a user-confirmed background session creates a
//! locator. It is outside SQLite, backups, room packages and diagnostics.
use super::{Result, db, lease};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locator {
    pub room: i64,
    pub session: String,
    pub addr: SocketAddr,
    pub token: String,
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

fn path(dir: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err("invalid live session identifier".into());
    }
    Ok(dir.join(format!(".studio-live-{id}.bin")))
}

fn encode(bytes: &[u8]) -> Result<Vec<u8>> {
    #[cfg(windows)]
    return Ok(orange_credentials::transform(bytes, true)?);
    #[cfg(unix)]
    return Ok(bytes.to_vec());
    #[allow(unreachable_code)]
    Err("no private background storage".into())
}

fn read(file: &Path) -> Result<Locator> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let meta = fs::symlink_metadata(file)?;
    if !meta.is_file() {
        return Err("invalid background locator".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("invalid background locator".into());
        }
    }
    let handle = options.open(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let info = handle.metadata()?;
        if !info.is_file()
            || info.mode() & 0o077 != 0
            || info.uid() != unsafe { libc::geteuid() }
            || info.nlink() != 1
        {
            return Err("background locator is not private".into());
        }
    }
    let mut bytes = Vec::new();
    handle.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err("oversized background locator".into());
    }
    #[cfg(windows)]
    let bytes = orange_credentials::transform(&bytes, false)?;
    let locator: Locator =
        serde_json::from_slice(&bytes).map_err(|_| "invalid background locator")?;
    locator.validate()?;
    Ok(locator)
}

impl Locator {
    fn validate(&self) -> Result<()> {
        if !self.addr.ip().is_loopback()
            || self.addr.port() == 0
            || self.room < 1
            || !valid_id(&self.session)
            || !valid_id(&self.token)
            || self.token == self.session
        {
            return Err("invalid studio control endpoint".into());
        }
        Ok(())
    }
    pub fn register(&self, dir: &Path) -> Result<Registration> {
        self.validate()?;
        let out = path(dir, &self.session)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        let bytes = encode(&serde_json::to_vec(self)?)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&out)?;
        let registration = Registration(out);
        registration.verify(self)?;
        Ok(registration)
    }
}

pub struct Registration(PathBuf);
impl Registration {
    pub fn verify(&self, expected: &Locator) -> Result<()> {
        let entry = read(&self.0)?;
        if entry.room != expected.room
            || entry.session != expected.session
            || entry.addr != expected.addr
            || entry.token != expected.token
        {
            return Err("studio locator changed".into());
        }
        Ok(())
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn discard_abandoned(dir: &Path, id: &str) {
    if let Ok(name) = path(dir, id)
        && fs::symlink_metadata(&name).is_ok_and(|m| m.is_file())
    {
        let _ = fs::remove_file(name);
    }
}

/// The journal owner must still hold the exact session lease. Never try a
/// cached endpoint belonging to a closed room or a previous process.
pub fn find(dir: &Path, room: i64) -> Result<Option<(Locator, u64)>> {
    if !dir.join("studio.sqlite3").is_file() {
        return Ok(None);
    }
    let db = db(dir)?;
    let row = db
        .query_row(
            "SELECT id,coalesce((SELECT max(number) FROM studio_answers WHERE session=b.id),0)
        FROM broadcasts b WHERE room_id=?1 AND ended IS NULL",
            [room],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)),
        )
        .optional()?;
    let Some((id, number)) = row else {
        return Ok(None);
    };
    let file = path(dir, &id)?;
    let owner = lease(dir, &id)?;
    match owner.try_lock() {
        Ok(()) => {
            discard_abandoned(dir, &id);
            return Ok(None);
        }
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    let entry = read(&file)?;
    if entry.room != room || entry.session != id {
        return Err("wrong room or session".into());
    }
    Ok(Some((entry, number)))
}

/// Read only existing leases. The recovery utility must never create a lease,
/// repair a profile or migrate a database just to look for an active output.
pub fn held(dir: &Path, id: &str) -> Result<bool> {
    if !valid_id(id) {
        return Err("invalid live session identifier".into());
    }
    let leases = dir.join("session-leases");
    let file = leases.join(id);
    for (path, directory) in [(&leases, true), (&file, false)] {
        let meta = fs::symlink_metadata(path)?;
        if meta.is_symlink() || (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
            return Err("invalid lease location".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("invalid lease location".into());
            }
        }
    }
    let handle = File::open(file)?;
    match handle.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Re-read the exact identity shown to the operator. A later show in the same
/// room must never inherit an older confirmation.
pub fn current(dir: &Path, id: &str) -> Result<Option<Locator>> {
    if !held(dir, id)? {
        return Ok(None);
    }
    let locator = read(&path(dir, id)?)?;
    if locator.session != id {
        return Err("wrong background session".into());
    }
    Ok(Some(locator))
}

#[derive(Default)]
pub struct Inventory {
    pub live: Vec<Locator>,
    pub unavailable: usize,
}

/// Discover explicit background grants without depending on readable drafts,
/// room names or a working SQLite database. Never probe a stale endpoint.
pub fn inventory(dir: &Path) -> Result<Inventory> {
    let mut list = Inventory::default();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(id) = name
            .strip_prefix(".studio-live-")
            .and_then(|n| n.strip_suffix(".bin"))
        else {
            continue;
        };
        match current(dir, id) {
            Ok(Some(locator)) => list.live.push(locator),
            Ok(None) => {}
            Err(_) => list.unavailable += 1,
        }
    }
    list.live.sort_by_key(|l| l.room);
    Ok(list)
}

/// A released lease alone does not establish a clean shutdown.
pub fn ended_cleanly(dir: &Path, room: i64, id: &str) -> Result<bool> {
    Ok(clean_reason(dir, room, id)?.is_some())
}

/// Never infer completion from a refused control connection or a released
/// locator. A journal entry must belong to this room and session.
pub fn clean_reason(dir: &Path, room: i64, id: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    let reader = rusqlite::Connection::open_with_flags(
        dir.join("studio.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    reader.busy_timeout(std::time::Duration::from_millis(500))?;
    reader.pragma_update(None, "trusted_schema", false)?;
    Ok(reader.query_row("SELECT reason FROM broadcasts WHERE room_id=?1 AND id=?2 AND ended IS NOT NULL AND reason IN ('operator_stop','timer_stop','playlist_stop')",
        rusqlite::params![room,id],|row|row.get(0)).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn locator() -> Locator {
        Locator {
            room: 3,
            session: "a".repeat(32),
            addr: "127.0.0.1:3210".parse().unwrap(),
            token: "b".repeat(32),
        }
    }
    #[test]
    fn reject_nonlocal_stale_and_unscoped_endpoints() {
        for addr in ["192.0.2.1:123", "0.0.0.0:9", "127.0.0.1:0", "[::]:4"] {
            let mut entry = locator();
            entry.addr = addr.parse().unwrap();
            assert!(entry.validate().is_err());
        }
        let mut entry = locator();
        entry.token = entry.session.clone();
        assert!(entry.validate().is_err());
        entry = locator();
        entry.room = 0;
        assert!(entry.validate().is_err());
        assert!(path(Path::new("."), "../control").is_err());
    }
    #[test]
    fn registry_checks_current_lease_room_and_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let entry = locator();
        let file = path(root, &entry.session).unwrap();
        let ticket = entry.register(root).unwrap();
        assert!(entry.register(root).is_err());
        assert!(find(root, entry.room).unwrap().is_none());
        let launch = crate::Launch {
            id: entry.session.clone(),
            title: "Test".into(),
            room_id: entry.room,
            revision: 1,
            actor_key: "scene".into(),
        };
        let mut journal = crate::Journal::begin(root, &launch, "scene", "", &[]).unwrap();
        assert!(find(root, entry.room + 1).unwrap().is_none());
        let (found, number) = find(root, entry.room).unwrap().unwrap();
        assert_eq!(number, 0);
        ticket.verify(&found).unwrap();
        let mut other = locator();
        other.room += 1;
        assert!(ticket.verify(&other).is_err());
        fs::write(&file, encode(&serde_json::to_vec(&other).unwrap()).unwrap()).unwrap();
        assert!(find(root, entry.room).is_err());
        fs::write(&file, [0; 8193]).unwrap();
        assert!(find(root, entry.room).is_err());
        drop(ticket);
        assert!(!file.exists());
        assert!(find(root, entry.room).is_err());
        journal.close("operator_stop").unwrap();
        assert!(find(root, entry.room).unwrap().is_none());
    }
    #[test]
    fn emergency_inventory_needs_a_live_lease_but_no_database() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let entry = locator();
        let _ticket = entry.register(root).unwrap();
        let owner = lease(root, &entry.session).unwrap();
        assert!(inventory(root).unwrap().live.is_empty());
        owner.try_lock().unwrap();
        let duplicate = "d".repeat(32);
        let other = lease(root, &duplicate).unwrap();
        other.try_lock().unwrap();
        fs::copy(
            path(root, &entry.session).unwrap(),
            path(root, &duplicate).unwrap(),
        )
        .unwrap();
        let list = inventory(root).unwrap();
        assert_eq!(list.live.len(), 1);
        assert_eq!(list.live[0].session, entry.session);
        assert_eq!(list.unavailable, 1);
        assert!(ended_cleanly(root, entry.room, &entry.session).is_err());
        assert!(!root.join("studio.sqlite3").exists());
        drop(owner);
        assert!(current(root, &entry.session).unwrap().is_none());
        assert!(!held(root, &entry.session).unwrap());
    }

    #[test]
    fn abandoned_worker_removes_only_matching_locator() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let entry = locator();
        let file = path(root, &entry.session).unwrap();
        let ticket = entry.register(root).unwrap();
        let other = Locator {
            session: "c".repeat(32),
            ..locator()
        };
        let unrelated = other.register(root).unwrap();
        let conn = db(root).unwrap();
        conn.execute("INSERT INTO broadcasts(id,room_id,revision,title,actor,mode,opening,started,seen) VALUES(?1,?2,1,'Test','scene','scene','',1,1)",rusqlite::params![entry.session,entry.room]).unwrap();
        assert!(find(root, entry.room).unwrap().is_none());
        assert!(!file.exists());
        unrelated.verify(&other).unwrap();
        drop(ticket);
    }
    #[cfg(unix)]
    #[test]
    fn refuse_group_readable_or_linked_files() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let entry = locator();
        let ticket = entry.register(dir.path()).unwrap();
        let link = dir.path().join("link");
        symlink(&ticket.0, &link).unwrap();
        assert!(read(&link).is_err());
        fs::set_permissions(&ticket.0, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(ticket.verify(&entry).is_err());
    }
}
