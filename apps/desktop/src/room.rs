use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::error::Error;
use std::path::PathBuf;

mod card_decks;
pub(crate) mod playlists;

pub struct Room {
    pub rundown: orange_program::rundown::Rundown,
    pub id: i64,
    pub title: String,
    pub opening: String,
    pub revision: i64,
}

pub struct RoomStore {
    db: Connection,
    active: i64,
}

impl RoomStore {
    pub(crate) fn active_id(&self) -> i64 {
        self.active
    }
    pub fn standby(&self) -> Result<orange_program::standby::Slate, Box<dyn Error + Send + Sync>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT contents FROM room_standby WHERE room=?1",
                [self.active],
                |r| r.get(0),
            )
            .optional()?;
        let profile: orange_program::standby::Slate = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        profile.validate()?;
        Ok(profile)
    }
    pub fn save_standby(
        &self,
        room: i64,
        profile: &orange_program::standby::Slate,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        if room != self.active {
            return Err("当前房间已切换，请重新加载".into());
        }
        profile.validate()?;
        self.db.execute("INSERT INTO room_standby(room,contents) VALUES(?1,?2) ON CONFLICT(room) DO UPDATE SET contents=excluded.contents",
            params![room,serde_json::to_string(profile)?])?;
        Ok(())
    }
    pub fn video(&self) -> Result<orange_program::video::Profile, Box<dyn Error + Send + Sync>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT contents FROM room_video WHERE room=?1",
                [self.active],
                |r| r.get(0),
            )
            .optional()?;
        let profile: orange_program::video::Profile = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        profile.validate()?;
        Ok(profile)
    }
    pub fn save_video(
        &self,
        room: i64,
        profile: &orange_program::video::Profile,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        if room != self.active {
            return Err("当前房间已切换，请重新加载".into());
        }
        profile.validate()?;
        self.db.execute("INSERT INTO room_video(room,contents) VALUES(?1,?2) ON CONFLICT(room) DO UPDATE SET contents=excluded.contents",
            params![room,serde_json::to_string(profile)?])?;
        Ok(())
    }
    pub fn scenes(&self) -> Result<orange_program::scene::Deck, Box<dyn Error + Send + Sync>> {
        let data: Option<String> = self
            .db
            .query_row(
                "SELECT contents FROM room_scenes WHERE room_id=?1",
                [self.active],
                |row| row.get(0),
            )
            .optional()?;
        let deck: orange_program::scene::Deck = data
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        deck.validate()?;
        Ok(deck)
    }

    pub fn save_scenes(
        &mut self,
        room: &mut Room,
        deck: &orange_program::scene::Deck,
    ) -> Result<(), Box<dyn Error>> {
        deck.validate()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if room.id != self.active
            || tx.execute(
                "UPDATE rooms SET revision=revision+1 WHERE id=?1 AND revision=?2",
                params![room.id, room.revision],
            )? != 1
        {
            return Err("房间草稿已更新，请重新载入房间".into());
        }
        tx.execute("INSERT INTO room_scenes(room_id,contents) VALUES(?1,?2) ON CONFLICT(room_id) DO UPDATE SET contents=excluded.contents",
            params![room.id,serde_json::to_string(deck)?])?;
        tx.commit()?;
        room.revision += 1;
        Ok(())
    }
    pub fn monitor_prefs(&self) -> rusqlite::Result<crate::listening::Prefs> {
        Ok(self
            .db
            .query_row(
                "SELECT device,label,volume,muted FROM room_monitor WHERE room=?1",
                [self.active],
                |r| {
                    Ok(crate::listening::Prefs {
                        device: r.get(0)?,
                        label: r.get(1)?,
                        volume: r.get(2)?,
                        muted: r.get(3)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }
    pub fn save_monitor(&self, p: &crate::listening::Prefs) -> rusqlite::Result<()> {
        self.db.execute("INSERT INTO room_monitor(room,device,label,volume,muted) VALUES(?1,?2,?3,?4,?5)
            ON CONFLICT(room) DO UPDATE SET device=excluded.device,label=excluded.label,volume=excluded.volume,muted=excluded.muted",
            params![self.active,p.device,p.label,p.volume,p.muted])?;
        Ok(())
    }
    pub fn saved_destinations(&self) -> Result<Option<Vec<u8>>, Box<dyn Error + Send + Sync>> {
        let sealed: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT sealed FROM relay_destinations WHERE id=?1",
                [self.active],
                |r| r.get(0),
            )
            .optional()?;
        Ok(sealed
            .map(|blob| crate::secrets::transform(&blob, false))
            .transpose()?)
    }

    pub fn save_destinations(
        &mut self,
        room: &mut Room,
        bytes: &[u8],
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        self.prepare_session(room, Some(bytes))
    }

    pub fn prepare_session(
        &mut self,
        room: &mut Room,
        destinations: Option<&[u8]>,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (revision,title,opening,sheet):(i64,String,String,String)=tx.query_row(
            "SELECT r.revision,r.title,r.opening,COALESCE(p.contents,'{}') FROM rooms r LEFT JOIN room_rundowns p ON p.room_id=r.id WHERE r.id=?1",
            [room.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        if self.active != room.id || revision != room.revision {
            return Err("房间草稿已更新，请重新载入后开播".into());
        }
        if title != room.title
            || opening != room.opening
            || serde_json::from_str::<orange_program::rundown::Rundown>(&sheet)? != room.rundown
        {
            return Err("当前编辑内容尚未保存，请先保存节目草稿".into());
        }
        let Some(bytes) = destinations else {
            // Recording alone must not touch the saved publishing profile.
            tx.commit()?;
            return Ok(());
        };
        let previous: Option<Vec<u8>> = tx
            .query_row(
                "SELECT sealed FROM relay_destinations WHERE id=?1",
                [room.id],
                |r| r.get(0),
            )
            .optional()?;
        let changed = previous
            .map(|blob| crate::secrets::transform(&blob, false))
            .transpose()?
            .as_deref()
            != Some(bytes);
        if changed {
            let sealed = crate::secrets::transform(bytes, true)?;
            tx.execute("INSERT INTO relay_destinations(id,sealed) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET sealed=excluded.sealed",params![room.id,sealed])?;
            tx.execute(
                "UPDATE rooms SET revision=revision+1 WHERE id=?1",
                [room.id],
            )?;
        }
        tx.commit()?;
        if changed {
            room.revision += 1;
        }
        Ok(())
    }

    /// A restart or second window addresses the same worker without storing secrets in plaintext.
    pub fn relay_keys(&mut self) -> Result<[String; 2], Box<dyn Error + Send + Sync>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sealed: Option<Vec<u8>> = tx
            .query_row(
                "SELECT sealed FROM relay_identity WHERE id=?1",
                [self.active],
                |row| row.get(0),
            )
            .optional()?;
        let keys = if let Some(data) = sealed {
            serde_json::from_slice(&crate::secrets::transform(&data, false)?)?
        } else {
            let keys = [crate::secrets::token()?, crate::secrets::token()?];
            let data = crate::secrets::transform(&serde_json::to_vec(&keys)?, true)?;
            tx.execute(
                "INSERT INTO relay_identity(id,sealed) VALUES(?1,?2)",
                params![self.active, data],
            )?;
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

    pub(crate) fn initialize(db: Connection) -> rusqlite::Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS rooms (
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
             CREATE TABLE IF NOT EXISTS room_characters(room_id INTEGER PRIMARY KEY, asset_key TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS prior_characters(room_id INTEGER PRIMARY KEY, asset_key TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS room_rundowns(room_id INTEGER PRIMARY KEY,contents TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS room_scenes(room_id INTEGER PRIMARY KEY,contents TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS room_playlists(
                room_id INTEGER PRIMARY KEY REFERENCES rooms(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL CHECK(revision>0), contents TEXT);
             CREATE TABLE IF NOT EXISTS room_card_decks(
                room_id INTEGER PRIMARY KEY REFERENCES rooms(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL CHECK(revision>0),
                contents TEXT);
             CREATE TABLE IF NOT EXISTS room_standby(room INTEGER PRIMARY KEY,contents TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS room_video(room INTEGER PRIMARY KEY,contents TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS last_room(singleton INTEGER PRIMARY KEY CHECK(singleton=1), room_id INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS room_monitor(room INTEGER PRIMARY KEY,device TEXT NOT NULL,label TEXT NOT NULL,
                volume INTEGER NOT NULL CHECK(volume BETWEEN 0 AND 100),muted INTEGER NOT NULL CHECK(muted IN(0,1)));
             CREATE TABLE IF NOT EXISTS room_ports(room_id INTEGER PRIMARY KEY, input_port INTEGER NOT NULL UNIQUE CHECK(input_port%2=0));
             CREATE TABLE IF NOT EXISTS relay_identity(id INTEGER PRIMARY KEY,sealed BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS relay_destinations(id INTEGER PRIMARY KEY,sealed BLOB NOT NULL);
             INSERT OR IGNORE INTO room_ports VALUES(1,19350);",
        )?;
        let active = db
            .query_row(
                "SELECT r.id FROM rooms r JOIN last_room s ON s.room_id=r.id WHERE s.singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(1);
        Ok(Self { db, active })
    }

    /// One SQLite read snapshot. No endpoint or encrypted value is queried.
    pub(crate) fn portable_room(
        &self,
        current: &Room,
        profile: &std::path::Path,
    ) -> orange_avatar::Result<crate::scene_studio::transfer::Outgoing> {
        let tx = self.db.unchecked_transaction()?;
        let room = self.load()?;
        if room.id != current.id
            || room.revision != current.revision
            || room.title != current.title
            || room.opening != current.opening
            || room.rundown != current.rundown
        {
            return Err("房间已变化或尚未保存，请刷新房间后再导出".into());
        }
        let (entries, selected) = self.characters()?;
        let actor = entries
            .into_iter()
            .find(|e| e.key == selected)
            .ok_or("找不到房间所选角色")?;
        let mut snapshot = crate::scene_studio::transfer::Outgoing::legacy(
            profile,
            room,
            self.scenes()?,
            self.video()?,
            self.standby()?,
            actor,
            self.card_deck().map(|(_, deck)| deck),
        )?;
        snapshot.attach_room_playlist(self.playlist().map(|(_, list)| list));
        tx.commit()?;
        Ok(snapshot)
    }
    pub fn rooms(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        self.db
            .prepare("SELECT id,title FROM rooms ORDER BY id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }
    pub fn select(&mut self, id: i64) -> rusqlite::Result<Room> {
        let room = self.load_id(id)?;
        self.db.execute("INSERT INTO last_room VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET room_id=excluded.room_id",[id])?;
        self.active = id;
        Ok(room)
    }
    pub fn create(&mut self, name: &str) -> orange_avatar::Result<Room> {
        self.create_template(name, "欢迎来到直播间。", &Default::default(), "orange-duck")
    }
    pub fn create_template(
        &mut self,
        name: &str,
        opening: &str,
        sheet: &orange_program::rundown::Rundown,
        actor: &str,
    ) -> orange_avatar::Result<Room> {
        sheet.validate(false)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err("房间名需要 1–80 个字符".into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO rooms(title,opening,revision) VALUES(?1,?2,1)",
            params![name, opening],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO room_rundowns VALUES(?1,?2)",
            params![id, serde_json::to_string(sheet)?],
        )?;
        tx.execute(
            "INSERT INTO room_characters VALUES(?1,?2)",
            params![id, actor],
        )?;
        tx.execute("INSERT INTO last_room VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET room_id=excluded.room_id",[id])?;
        tx.commit()?;
        self.active = id;
        Ok(self.load()?)
    }
    /// The original room retains its old OBS address. Each additional room reserves a distinct
    /// even/odd ingest and control pair for reattachment across desktop restarts.
    pub fn ports(&mut self) -> orange_avatar::Result<(std::net::SocketAddr, std::net::SocketAddr)> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let port: Option<u16> = tx
            .query_row(
                "SELECT input_port FROM room_ports WHERE room_id=?1",
                [self.active],
                |r| r.get(0),
            )
            .optional()?;
        let local = |p| std::net::SocketAddr::from(([127, 0, 0, 1], p));
        let port = if let Some(port) = port {
            port
        } else {
            let base: u16 =
                tx.query_row("SELECT MAX(input_port) FROM room_ports", [], |r| r.get(0))?;
            let mut selected = None;
            for p in (u32::from(base) + 2..=65534).step_by(2) {
                let p = p as u16;
                if let Ok(_input) = std::net::TcpListener::bind(local(p))
                    && let Ok(_admin) = std::net::TcpListener::bind(local(p + 1))
                {
                    tx.execute(
                        "INSERT INTO room_ports VALUES(?1,?2)",
                        params![self.active, p],
                    )?;
                    selected = Some(p);
                    break;
                }
            }
            selected.ok_or("无法为房间分配可用的本机端口")?
        };
        tx.commit()?;
        Ok((local(port), local(port + 1)))
    }

    pub fn characters(&self) -> orange_avatar::Result<(Vec<crate::characters::Entry>, String)> {
        use crate::characters::{Entry, library_path};
        use orange_avatar::Asset;
        let mut entries = vec![];
        for (id, name) in [
            ("orange-duck", "小橘 · 卡通鸭"),
            ("copper-fox", "赤栗 · 3D 狐狸"),
            ("studio-fox", "榛果 · 四足狐狸"),
            ("seed-san", "Seed-san · VRM 人形"),
        ] {
            entries.push(Entry {
                key: id.into(),
                name: name.into(),
                asset: Asset::Builtin { id: id.into() },
            });
        }
        let root = library_path()?;
        let mut stmt = self
            .db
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
            .db
            .query_row(
                "SELECT asset_key FROM room_characters WHERE room_id=?1",
                [self.active],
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
            .db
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
    pub fn add_shared_character(
        &mut self,
        item: &orange_program::team::AssetVersion,
    ) -> orange_avatar::Result<String> {
        // The same content can arrive from multiple teams or an earlier local import.
        self.db.execute(
            "INSERT INTO character_packs(asset_id,version,name,digest) VALUES(?1,?2,?3,?4)
            ON CONFLICT(digest) DO NOTHING",
            params![
                format!("shared/{}", item.digest),
                item.version,
                item.name,
                item.digest
            ],
        )?;
        Ok(item.digest.clone())
    }
    pub fn prior_character(&self) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT asset_key FROM prior_characters WHERE room_id=?1",
                [self.active],
                |row| row.get(0),
            )
            .optional()
    }
    pub fn choose_character(&mut self, room: &mut Room, key: &str) -> orange_avatar::Result<()> {
        if room.id != self.active {
            return Err("当前房间已切换".into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE rooms SET revision=revision+1 WHERE id=?1 AND revision=?2",
            params![room.id, room.revision],
        )? != 1
        {
            return Err("房间已在其他窗口更新，请重新打开".into());
        }
        tx.execute("INSERT INTO prior_characters(room_id,asset_key)
            SELECT ?1,previous FROM (SELECT COALESCE((SELECT asset_key FROM room_characters WHERE room_id=?1),'orange-duck') AS previous)
            WHERE previous!=?2 ON CONFLICT(room_id) DO UPDATE SET asset_key=excluded.asset_key",params![room.id,key])?;
        tx.execute("INSERT INTO room_characters VALUES(?1,?2) ON CONFLICT(room_id) DO UPDATE SET asset_key=excluded.asset_key",params![room.id,key])?;
        tx.commit()?;
        room.revision += 1;
        Ok(())
    }

    pub fn load(&self) -> rusqlite::Result<Room> {
        self.load_id(self.active)
    }
    fn load_id(&self, id: i64) -> rusqlite::Result<Room> {
        self.db.query_row(
            "SELECT r.title,r.opening,r.revision,COALESCE(p.contents,'{}') FROM rooms r
             LEFT JOIN room_rundowns p ON p.room_id=r.id WHERE r.id=?1",
            [id],
            |row| {
                Ok(Room {
                    rundown: serde_json::from_str(&row.get::<_, String>(3)?).map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            3,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                    })?,
                    id,
                    title: row.get(0)?,
                    opening: row.get(1)?,
                    revision: row.get(2)?,
                })
            },
        )
    }

    pub fn save(&mut self, room: &mut Room) -> Result<(), Box<dyn Error>> {
        room.rundown.validate(false)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE rooms SET title = ?1, opening = ?2, revision = revision + 1
             WHERE id = ?4 AND revision = ?3",
            params![room.title, room.opening, room.revision, room.id],
        )?;
        if changed == 0 {
            return Err("其他窗口已更新这份草稿。请复制当前修改，然后重新打开工作台。".into());
        }
        tx.execute("INSERT INTO room_rundowns VALUES(?1,?2) ON CONFLICT(room_id) DO UPDATE SET contents=excluded.contents",params![room.id,serde_json::to_string(&room.rundown)?])?;
        tx.commit()?;
        room.revision += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogue_and_matching_script_are_one_room_revision() {
        use orange_program::materials::{
            Card,
            revision::{Batch, Choice, Decision},
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rooms.sqlite");
        let mut db = RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let mut room = db.load().unwrap();
        let old = Card {
            code: "ABC".into(),
            title: "Old".into(),
            facts: "Old facts".into(),
            script: "Old script".into(),
            approved: true,
            ..Default::default()
        };
        room.rundown.items.push(old.segment().unwrap());
        room.rundown.materials.cards.push(old);
        db.save(&mut room).unwrap();
        let mut stale = db.load().unwrap();
        let before = room.revision;
        let plan = Batch::open(
            &room.rundown,
            "编号,类型,名称,别名,事实,话术\nABC,知识,New,,New facts,New script\n".as_bytes(),
        )
        .unwrap();
        plan.apply(
            &mut room.rundown,
            &[Decision {
                choice: Choice::Approve,
                replace: [0].into_iter().collect(),
                ..Default::default()
            }],
        )
        .unwrap();
        db.save(&mut room).unwrap();
        assert_eq!(room.revision, before + 1);
        assert!(db.save(&mut stale).is_err());
        drop(db);
        let reopened = RoomStore::initialize(Connection::open(path).unwrap())
            .unwrap()
            .load()
            .unwrap();
        assert_eq!(reopened.rundown.materials.cards[0].facts, "New facts");
        assert_eq!(reopened.rundown.items[0].text, "New script");
        assert_eq!(room.rundown, reopened.rundown);
    }

    #[test]
    fn offline_recording_never_reads_or_replaces_saved_targets() {
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut room = store.load().unwrap();
        let original = b"opaque profile";
        store
            .db
            .execute(
                "INSERT INTO relay_destinations(id,sealed) VALUES(1,?1)",
                [&original[..]],
            )
            .unwrap();
        store.prepare_session(&mut room, None).unwrap();
        let saved: Vec<u8> = store
            .db
            .query_row(
                "SELECT sealed FROM relay_destinations WHERE id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(saved, original);
        room.revision += 1;
        assert!(store.prepare_session(&mut room, None).is_err());
    }
    #[test]
    fn scene_drafts_survive_reopen_preserve_other_rooms_and_reject_stale_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rooms.sqlite");
        let mut store = RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let mut first = store.load().unwrap();
        let mut stale = store.load().unwrap();
        let mut deck = store.scenes().unwrap();
        deck.create(true).unwrap();
        deck.scenes[2].name = "图层草稿".into();
        deck.scenes[2].layers[0].portrait.bounds.h = 400;
        store.save_scenes(&mut first, &deck).unwrap();
        assert!(store.save_scenes(&mut stale, &Default::default()).is_err());
        store.create("其他直播间").unwrap();
        assert_eq!(store.scenes().unwrap(), Default::default());
        assert!(store.save_scenes(&mut first, &deck).is_err());
        drop(store);
        let mut next = RoomStore::initialize(Connection::open(path).unwrap()).unwrap();
        assert_eq!(next.select(first.id).unwrap().revision, first.revision);
        assert_eq!(next.scenes().unwrap(), deck);
    }
    #[test]
    fn video_profile_persists_per_room_and_cannot_be_written_to_a_stale_room() {
        use orange_program::video::{Profile, Rate, Resolution};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("profiles.sqlite");
        let mut store = RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let first = store.load().unwrap();
        assert_eq!(store.video().unwrap(), Profile::default());
        let video = Profile {
            rate: Rate::Fps30,
            resolution: Resolution::P1080,
            bitrate_kbps: 5400,
            encoder: Some("1".repeat(32)),
        };
        store.save_video(first.id, &video).unwrap();
        let slate = orange_program::standby::Slate {
            message: "稍后回来".into(),
        };
        store.save_standby(first.id, &slate).unwrap();
        let other = store.create("独立房间").unwrap();
        assert_eq!(store.video().unwrap(), Profile::default());
        assert!(store.save_video(first.id, &Profile::default()).is_err());
        assert_eq!(store.standby().unwrap(), Default::default());
        assert!(store.save_standby(first.id, &slate).is_err());
        assert!(
            store
                .save_video(
                    other.id,
                    &Profile {
                        bitrate_kbps: 0,
                        ..Default::default()
                    }
                )
                .is_err()
        );
        drop(store);
        let mut opened = RoomStore::initialize(Connection::open(path).unwrap()).unwrap();
        opened.select(first.id).unwrap();
        assert_eq!(opened.video().unwrap(), video);
        assert_eq!(opened.standby().unwrap(), slate);
    }

    #[test]
    fn monitor_preferences_are_room_local_and_do_not_revise_the_programme() {
        let profile = tempfile::tempdir().unwrap();
        let path = profile.path().join("rooms.sqlite");
        let mut store = RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let first = store.load().unwrap();
        let prefs = crate::listening::Prefs {
            device: "endpoint-a".into(),
            label: "耳机".into(),
            volume: 22,
            muted: true,
        };
        store.save_monitor(&prefs).unwrap();
        assert_eq!(store.load().unwrap().revision, first.revision);
        store.create("第二房间").unwrap();
        assert!(store.monitor_prefs().unwrap() == Default::default());
        store.select(first.id).unwrap();
        drop(store);
        let reopened = RoomStore::initialize(Connection::open(path).unwrap()).unwrap();
        assert!(reopened.monitor_prefs().unwrap() == prefs);
    }
    #[test]
    fn edited_draft_cannot_change_published_rundown_or_new_room_template() {
        use orange_program::materials::{Card, Type};
        use orange_program::rundown::{Kind, Rundown, Segment};
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut source = store.load().unwrap();
        let host_key = orange_avatar::Asset::Builtin {
            id: "copper-fox".into(),
        }
        .content_digest()
        .unwrap()
        .to_owned();
        source.rundown.presenters.insert(
            host_key.clone(),
            orange_program::presenter::Presenter {
                persona: "安静的图书管理员".into(),
                background: "在杉林书屋工作".into(),
                ..Default::default()
            },
        );
        source.rundown.looping = true;
        source.rundown.items.push(Segment {
            gestures: Vec::new(),
            title: "节目一".into(),
            text: "本场的台词".into(),
            kind: Kind::Product,
        });
        source.rundown.materials.cards.push(Card {
            code: "LOCAL-1".into(),
            title: "房间资料".into(),
            kind: Type::Product,
            facts: "测试事实".into(),
            approved: true,
            ..Default::default()
        });
        store.save(&mut source).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let spec = orange_sessions::Launch {
            id: format!("{:032x}", 77),
            room_id: source.id,
            revision: source.revision,
            title: source.title.clone(),
            actor_key: "copper-fox".into(),
        };
        let mut journal = orange_sessions::Journal::begin_programme(
            dir.path(),
            &spec,
            "native",
            &source.opening,
            &source.rundown,
            &[],
        )
        .unwrap();
        source.rundown = Rundown::default();
        store.save(&mut source).unwrap();
        journal.close("operator_stop").unwrap();
        let frozen = orange_sessions::record(dir.path(), source.id, &spec.id).unwrap();
        assert_eq!(frozen.rundown.items[0].text, "本场的台词");
        assert_eq!(frozen.rundown.materials.cards[0].facts, "测试事实");
        let copy = store
            .create_template("复用上场", &frozen.opening, &frozen.rundown, &frozen.actor)
            .unwrap();
        assert_eq!(copy.rundown, frozen.rundown);
        assert_eq!(
            copy.rundown.presenters[&host_key].background,
            "在杉林书屋工作"
        );
        assert_eq!(store.characters().unwrap().1, "copper-fox");
        assert!(store.prior_character().unwrap().is_none());
        assert!(store.saved_destinations().unwrap().is_none());
        let original = store.select(source.id).unwrap();
        assert!(original.rundown.items.is_empty() && original.rundown.presenters.is_empty());
        let mut evidence = Vec::new();
        orange_sessions::export(dir.path(), source.id, &spec.id, &mut evidence).unwrap();
        let evidence = String::from_utf8(evidence).unwrap();
        assert!(!evidence.contains("本场的台词") && !evidence.contains("测试事实"));
        assert!(!evidence.contains("杉林书屋"));
    }
    #[test]
    fn old_room_migrates_and_new_drafts_stay_separate_across_restart() {
        let folder = tempfile::tempdir().unwrap();
        let db = folder.path().join("studio.sqlite3");
        let legacy = Connection::open(&db).unwrap();
        legacy.execute_batch("CREATE TABLE rooms(id INTEGER PRIMARY KEY,title TEXT NOT NULL,opening TEXT NOT NULL,revision INTEGER NOT NULL);
            INSERT INTO rooms VALUES(1,'原房间','原台词',9);").unwrap();
        let mut store = RoomStore::initialize(legacy).unwrap();
        let old = store.load().unwrap();
        assert_eq!((old.id, old.revision), (1, 9));
        assert_eq!(store.ports().unwrap().0.port(), 19350);
        let mut second = store.create("第二直播间").unwrap();
        second.opening = "第二套台词".into();
        store.save(&mut second).unwrap();
        store.choose_character(&mut second, "copper-fox").unwrap();
        let ports = store.ports().unwrap();
        assert_ne!(ports.0.port(), 19350);
        assert_eq!(ports.0.port() + 1, ports.1.port());
        drop(store);
        let mut reopened = RoomStore::initialize(Connection::open(db).unwrap()).unwrap();
        assert_eq!(reopened.load().unwrap().id, second.id);
        assert_eq!(reopened.ports().unwrap(), ports);
        assert_eq!(reopened.characters().unwrap().1, "copper-fox");
        assert_eq!(reopened.select(1).unwrap().opening, "原台词");
        assert_eq!(reopened.characters().unwrap().1, "orange-duck");
        assert_eq!(reopened.rooms().unwrap().len(), 2);
    }

    #[test]
    #[ignore = "requires Windows per-user DPAPI"]
    fn encrypted_targets_and_worker_keys_are_room_scoped() {
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let a = store.relay_keys().unwrap();
        let mut draft = store.load().unwrap();
        let mut stale = store.load().unwrap();
        store.save_destinations(&mut draft, b"private-a").unwrap();
        assert!(
            store
                .save_destinations(&mut stale, b"older-target")
                .is_err()
        );
        let mut second = store.create("第二间").unwrap();
        let b = store.relay_keys().unwrap();
        assert_ne!(a[0], b[0]);
        assert_ne!(a[1], b[1]);
        assert!(store.saved_destinations().unwrap().is_none());
        store.save_destinations(&mut second, b"private-b").unwrap();
        store.select(1).unwrap();
        assert_eq!(store.relay_keys().unwrap(), a);
        assert_eq!(store.saved_destinations().unwrap().unwrap(), b"private-a");
    }

    #[test]
    fn character_choice_is_versioned_and_survives_reopening_the_room() {
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut room = store.load().unwrap();
        let mut stale = store.load().unwrap();
        store.choose_character(&mut room, "copper-fox").unwrap();
        assert!(store.choose_character(&mut stale, "orange-duck").is_err());
        assert_eq!(store.characters().unwrap().1, "copper-fox");
        assert_eq!(
            store.prior_character().unwrap().as_deref(),
            Some("orange-duck")
        );
        store.choose_character(&mut room, "seed-san").unwrap();
        let rollback = store.prior_character().unwrap().unwrap();
        assert_eq!(rollback, "copper-fox");
        store.choose_character(&mut room, &rollback).unwrap();
        assert_eq!(
            store.prior_character().unwrap().as_deref(),
            Some("seed-san")
        );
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
        let mut draft = store.load().unwrap();
        store.save_destinations(&mut draft, plain).unwrap();
        assert_eq!(store.saved_destinations().unwrap().unwrap(), plain);
        let blob: Vec<u8> = store
            .db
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
        let mut store = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let mut first = store.load().unwrap();
        let mut other = store.load().unwrap();
        first.opening = String::from("第一段播报");
        store.save(&mut first).unwrap();
        assert!(store.save(&mut other).is_err());
        assert_eq!(store.load().unwrap().opening, first.opening);
    }
}
