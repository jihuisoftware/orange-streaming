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
                 (1, '动物主播工作室', '大家好，我是今天的主持人小橘。欢迎来到直播间！', 1);
             CREATE TABLE IF NOT EXISTS character_packs (
                 asset_id TEXT NOT NULL, version TEXT NOT NULL, name TEXT NOT NULL, digest TEXT NOT NULL UNIQUE,
                 PRIMARY KEY (asset_id,version)
             );
             CREATE TABLE IF NOT EXISTS room_characters(room_id INTEGER PRIMARY KEY, asset_key TEXT NOT NULL);",
        )?;
        Ok(Self(db))
    }

    pub fn characters(&self) -> orange_avatar::Result<(Vec<crate::characters::Entry>, String)> {
        use crate::characters::{Entry, library_path};
        use orange_avatar::Asset;
        let mut entries = vec![];
        for (id, name) in [
            ("orange-duck", "小橘 · 卡通鸭"),
            ("copper-fox", "赤栗 · 3D 狐狸"),
        ] {
            entries.push(Entry {
                key: id.into(),
                name: name.into(),
                asset: Asset::Builtin { id: id.into() },
            });
        }
        let root = library_path()?;
        let mut stmt = self
            .0
            .prepare("SELECT name, version, digest FROM character_packs ORDER BY name,version")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let hash: String = row.get(2)?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("角色库校验码无效".into());
            }
            entries.push(Entry {
                key: hash.clone(),
                name: format!(
                    "{} · v{}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?
                ),
                asset: Asset::Directory {
                    path: root.join(&hash),
                    digest: hash,
                },
            });
        }
        let selected: Option<String> = self
            .0
            .query_row(
                "SELECT asset_key FROM room_characters WHERE room_id=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok((entries, selected.unwrap_or_else(|| "orange-duck".into())))
    }
    pub fn add_character(
        &mut self,
        id: &str,
        ver: &str,
        name: &str,
        digest: &str,
    ) -> orange_avatar::Result<String> {
        if let Some(pack) = orange_avatar::builtin(id)
            && ver == "1"
        {
            if pack.digest() != digest {
                return Err("同名内置角色的此版本已发布，请增加版本号".into());
            }
            return Ok(id.to_owned());
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO character_packs VALUES(?1,?2,?3,?4)",
            params![id, ver, name, digest],
        )?;
        let existing: String = tx.query_row(
            "SELECT digest FROM character_packs WHERE asset_id=?1 AND version=?2",
            params![id, ver],
            |r| r.get(0),
        )?;
        if existing != digest {
            return Err("这个角色版本已存在且内容不同，请为新素材使用新版本号".into());
        }
        tx.commit()?;
        Ok(existing)
    }
    pub fn choose_character(&mut self, room: &mut Room, key: &str) -> orange_avatar::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE rooms SET revision=revision+1 WHERE id=1 AND revision=?1",
            [room.revision],
        )? != 1
        {
            return Err("房间已在其他窗口更新，请重新打开".into());
        }
        tx.execute("INSERT INTO room_characters VALUES(1,?1) ON CONFLICT(room_id) DO UPDATE SET asset_key=excluded.asset_key",[key])?;
        tx.commit()?;
        room.revision += 1;
        Ok(())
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
    fn character_choice_is_versioned_and_survives_reopening_the_room() {
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut room = store.load().unwrap();
        let mut stale = store.load().unwrap();
        store.choose_character(&mut room, "copper-fox").unwrap();
        assert!(store.choose_character(&mut stale, "orange-duck").is_err());
        assert_eq!(store.characters().unwrap().1, "copper-fox");
        let hash = "a".repeat(64);
        assert_eq!(
            store
                .add_character("artist-sample", "1", "形象", &hash)
                .unwrap(),
            hash
        );
        assert!(
            store
                .add_character("artist-sample", "1", "形象", &"b".repeat(64))
                .is_err()
        );
        assert!(
            store
                .add_character("orange-duck", "1", "冲突", &hash)
                .is_err()
        );
    }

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
