use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::error::Error;
use std::path::PathBuf;

pub struct Room {
    pub title: String,
    pub opening: String,
    revision: i64,
}

pub struct RoomStore(Connection);

impl RoomStore {
    pub fn saved_destinations(&self) -> Result<Option<Vec<u8>>, Box<dyn Error + Send + Sync>> {
        self.0.execute_batch("CREATE TABLE IF NOT EXISTS relay_destinations(id INTEGER PRIMARY KEY, sealed BLOB NOT NULL)")?;
        let sealed: Option<Vec<u8>> = self
            .0
            .query_row(
                "SELECT sealed FROM relay_destinations WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(sealed
            .map(|blob| crate::secrets::transform(&blob, false))
            .transpose()?)
    }

    pub fn save_destinations(&self, bytes: &[u8]) -> Result<(), Box<dyn Error + Send + Sync>> {
        let sealed = crate::secrets::transform(bytes, true)?;
        self.0.execute("INSERT INTO relay_destinations(id,sealed) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET sealed=excluded.sealed",[sealed])?;
        Ok(())
    }

    /// A restart or second window addresses the same worker without storing secrets in plaintext.
    pub fn relay_keys(&mut self) -> Result<[String; 2], Box<dyn Error + Send + Sync>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS relay_identity(id INTEGER PRIMARY KEY, sealed BLOB NOT NULL)")?;
        let sealed: Option<Vec<u8>> = tx
            .query_row("SELECT sealed FROM relay_identity WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let keys = if let Some(data) = sealed {
            serde_json::from_slice(&crate::secrets::transform(&data, false)?)?
        } else {
            let keys = [crate::secrets::token()?, crate::secrets::token()?];
            let data = crate::secrets::transform(&serde_json::to_vec(&keys)?, true)?;
            tx.execute("INSERT INTO relay_identity(id,sealed) VALUES(1,?1)", [data])?;
            keys
        };
        tx.commit()?;
        Ok(keys)
    }
    pub fn open() -> Result<Self, Box<dyn Error + Send + Sync>> {
        let base = std::env::var_os("LOCALAPPDATA")
            .ok_or("Windows user data directory LOCALAPPDATA is not set")?;
        let dir = PathBuf::from(base).join("Orange Streaming");
        std::fs::create_dir_all(&dir)?;
        Ok(Self::initialize(Connection::open(
            dir.join("studio.sqlite3"),
        )?)?)
    }

    fn initialize(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS rooms (
                 id INTEGER PRIMARY KEY,
                 title TEXT NOT NULL,
                 opening TEXT NOT NULL,
                 revision INTEGER NOT NULL
             );
             INSERT OR IGNORE INTO rooms VALUES
                 (1, '动物主播工作室', '大家好，我是今天的主持人小橘。欢迎来到直播间！', 1);",
        )?;
        Ok(Self(db))
    }

    pub fn load(&self) -> rusqlite::Result<Room> {
        self.0.query_row(
            "SELECT title, opening, revision FROM rooms WHERE id = 1",
            [],
            |row| {
                Ok(Room {
                    title: row.get(0)?,
                    opening: row.get(1)?,
                    revision: row.get(2)?,
                })
            },
        )
    }

    pub fn save(&self, room: &mut Room) -> Result<(), Box<dyn Error>> {
        let changed = self.0.execute(
            "UPDATE rooms SET title = ?1, opening = ?2, revision = revision + 1
             WHERE id = 1 AND revision = ?3",
            params![room.title, room.opening, room.revision],
        )?;
        if changed == 0 {
            return Err("其他窗口已更新这份草稿。请复制当前修改，然后重新打开工作台。".into());
        }
        room.revision += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Windows user data protection"]
    fn relay_identity_and_destination_secrets_survive_reopen_encrypted() {
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let first = store.relay_keys().unwrap();
        assert_ne!(first[0], first[1]);
        assert_eq!(first, store.relay_keys().unwrap());
        assert!(store.saved_destinations().unwrap().is_none());
        let plain = b"example-test-stream-secret";
        store.save_destinations(plain).unwrap();
        assert_eq!(store.saved_destinations().unwrap().unwrap(), plain);
        let blob: Vec<u8> = store
            .0
            .query_row(
                "SELECT sealed FROM relay_destinations WHERE id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!blob.windows(plain.len()).any(|window| window == plain));
    }

    #[test]
    fn stale_window_does_not_overwrite_saved_edits() {
        let store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut first = store.load().unwrap();
        let mut other = store.load().unwrap();
        first.opening = String::from("第一段播报");
        store.save(&mut first).unwrap();
        assert!(store.save(&mut other).is_err());
        assert_eq!(store.load().unwrap().opening, first.opening);
    }
}
