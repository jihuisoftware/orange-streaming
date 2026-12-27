//! A persisted playlist is a recipe of scene and card references. The worker
//! only receives the reviewed expansion for the current session.
use super::RoomStore;
use crate::production::playlist::preset::{MAX_BYTES, Preset};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

const READ: &str = "无法读取房间轮播设置，请检查资料库";
const WRITE: &str = "无法保存轮播设置，请检查资料库";
const STALE: &str = "房间或轮播已变化，请导出草稿并重新打开房间";
impl RoomStore {
    pub(crate) fn playlist(&self) -> Result<(i64, Option<Preset>), &'static str> {
        let row = self
            .db
            .query_row(
                "SELECT revision, CASE WHEN contents IS NULL THEN NULL
             WHEN length(CAST(contents AS BLOB))<=?2 THEN contents ELSE '' END
             FROM room_playlists WHERE room_id=?1",
                params![self.active, MAX_BYTES],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()
            .map_err(|_| READ)?;
        let Some((revision, raw)) = row else {
            return Ok((0, None));
        };
        if revision <= 0 {
            return Err(READ);
        }
        Ok((
            revision,
            raw.map(|v| Preset::parse(v.as_bytes())).transpose()?,
        ))
    }

    fn check_references(&self, list: &Preset) -> Result<(), &'static str> {
        list.check(&self.scenes().map_err(|_| READ)?.scenes)?;
        if list.needs_cards() {
            list.check_cards(self.card_deck()?.1.as_ref())?;
        }
        Ok(())
    }

    // A second editor may have saved changes since this desk was opened.
    // Recheck the selected recipe, scenes and linked cards together.
    pub(crate) fn review_playlist(
        &self,
        room: i64,
        expected: i64,
        list: &Preset,
    ) -> Result<(), &'static str> {
        let tx = self.db.unchecked_transaction().map_err(|_| READ)?;
        if room != self.active || self.playlist()?.0 != expected {
            return Err(STALE);
        }
        self.check_references(list)?;
        tx.commit().map_err(|_| READ)
    }

    pub(crate) fn save_playlist(
        &self,
        room: i64,
        expected: i64,
        list: Option<&Preset>,
    ) -> Result<i64, &'static str> {
        if room != self.active || expected < 0 || expected == i64::MAX {
            return Err(STALE);
        }
        // Validate references and compare the revision under the same write
        // lock. Old windows cannot overwrite a later save or undo a clear.
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(|_| WRITE)?;
        let (revision, prior) = self.playlist()?;
        if revision != expected || list.is_none() && prior.is_none() {
            return Err(STALE);
        }
        let data = if let Some(p) = list {
            self.check_references(p)?;
            let text = serde_json::to_string(p).map_err(|_| WRITE)?;
            if text.len() as u64 > MAX_BYTES {
                return Err(WRITE);
            }
            Some(text)
        } else {
            None
        };
        let changed=tx.execute("INSERT INTO room_playlists(room_id,revision,contents)
            SELECT id,?2+1,?3 FROM rooms WHERE id=?1 ON CONFLICT(room_id) DO UPDATE
            SET revision=excluded.revision,contents=excluded.contents WHERE room_playlists.revision=?2",
            params![room,expected,data]).map_err(|_|WRITE)?;
        if changed != 1 {
            return Err(STALE);
        }
        tx.commit().map_err(|_| WRITE)?;
        Ok(expected + 1)
    }
}

// Count a stale but well-formed list without discarding it during restore.
// No device, destination or media path is resolved by this inventory.
pub(crate) fn inventory(path: &Path) -> orange_sessions::Result<(u64, u64, u64)> {
    use orange_program::scene::{Deck, card::deck};
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    if !db.table_exists(None, "room_playlists")? {
        return Ok((0, 0, 0));
    }
    let mut stmt = db.prepare(
        "SELECT CASE WHEN length(CAST(p.contents AS BLOB))<=?1 THEN p.contents ELSE '' END,
        s.contents,c.contents FROM room_playlists p
        LEFT JOIN room_scenes s ON s.room_id=p.room_id
        LEFT JOIN room_card_decks c ON c.room_id=p.room_id
        WHERE p.contents IS NOT NULL",
    )?;
    let mut rows = stmt.query([MAX_BYTES])?;
    let (mut count, mut entries, mut stale) = (0, 0, 0);
    while let Some(row) = rows.next()? {
        let p = Preset::parse(row.get::<_, String>(0)?.as_bytes())?;
        let scenes: Deck = row
            .get::<_, Option<String>>(1)?
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default();
        let cards = row
            .get::<_, Option<String>>(2)?
            .map(|s| deck::Deck::from_json(s.as_bytes()))
            .transpose()?;
        count += 1;
        entries += p.len() as u64;
        if p.check(&scenes.scenes).is_err() || p.check_cards(cards.as_ref()).is_err() {
            stale += 1;
        }
    }
    Ok((count, entries, stale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::card::deck::Deck;
    #[test]
    fn room_playlist_revision_and_references_are_checked_before_save_and_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("studio.sqlite3");
        let open = || RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let mut db = open();
        let other = open();
        let mut room = db.load().unwrap();
        let id = room.id;
        let mut scenes = db.scenes().unwrap();
        let list = Preset::fixture(&scenes.scenes, &[1, 2, 1], 2);
        assert_eq!(db.playlist(), Ok((0, None)));
        assert_eq!(db.save_playlist(id, 0, Some(&list)), Ok(1));
        assert_eq!(other.playlist(), Ok((1, Some(list.clone()))));
        assert!(other.save_playlist(id, 0, Some(&list)).is_err());
        db.review_playlist(id, 1, &list).unwrap();
        let mut cards = Deck::from_json(include_bytes!(
            "../../../../assets/templates/PetStreet.orange-cards"
        ))
        .unwrap();
        let linked = Preset::linked_example(&scenes.scenes, &cards);
        assert!(db.save_playlist(id, 1, Some(&linked)).is_err());
        db.save_card_deck(id, 0, Some(&cards)).unwrap();
        assert_eq!(db.save_playlist(id, 1, Some(&linked)), Ok(2));
        assert!(other.review_playlist(id, 1, &list).is_err());
        assert!(other.save_playlist(id, 1, None).is_err());
        other.review_playlist(id, 2, &linked).unwrap();
        cards.cards[0].text = "changed elsewhere".into();
        other.save_card_deck(id, 1, Some(&cards)).unwrap();
        assert!(db.review_playlist(id, 2, &linked).is_err());
        assert!(db.save_playlist(id, 2, Some(&linked)).is_err());
        assert_eq!(inventory(&path).unwrap(), (1, 2, 1));
        assert_eq!(other.save_playlist(id, 2, None), Ok(3));
        assert!(db.save_playlist(id, 0, Some(&list)).is_err());
        assert_eq!(db.save_playlist(id, 3, Some(&list)), Ok(4));
        scenes.scenes[1].name = "private draft".into();
        db.save_scenes(&mut room, &scenes).unwrap();
        assert!(other.review_playlist(id, 4, &list).is_err());
        assert_eq!(inventory(&path).unwrap(), (1, 3, 1));
        let second = db.create("Other").unwrap().id;
        db.select(second).unwrap();
        assert!(db.save_playlist(id, 4, None).is_err());
        assert!(db.review_playlist(id, 4, &list).is_err());
        assert_eq!(open().playlist(), Ok((0, None)));
        db.select(id).unwrap();
        assert_eq!(open().playlist(), Ok((4, Some(list))));
        assert_eq!(db.load().unwrap().revision, room.revision);
    }
    #[test]
    fn room_playlist_keeps_corrupt_and_oversized_data_unmodified() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("studio.sqlite3");
        let db = RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        for bad in ["{}".to_owned(), " ".repeat(MAX_BYTES as usize + 1)] {
            db.db
                .execute(
                    "INSERT OR REPLACE INTO room_playlists VALUES(1,1,?1)",
                    [&bad],
                )
                .unwrap();
            assert!(db.playlist().is_err() && db.save_playlist(1, 1, None).is_err());
            assert!(inventory(&path).is_err());
            assert_eq!(
                db.db
                    .query_row(
                        "SELECT contents FROM room_playlists WHERE room_id=1",
                        [],
                        |r| r.get::<_, String>(0)
                    )
                    .unwrap(),
                bad
            );
        }
    }
}
