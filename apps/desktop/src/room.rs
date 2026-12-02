use rusqlite::{Connection, params};
use std::error::Error;
use std::path::PathBuf;

pub struct Room {
    pub title: String,
    pub opening: String,
    revision: i64,
}

pub struct RoomStore(Connection);

impl RoomStore {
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
