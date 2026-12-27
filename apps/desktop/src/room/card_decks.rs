//! A room's prepared cards are independent of its on-air session, presenter
//! and scene revision. Keep the revision after clearing to reject stale saves.
use super::RoomStore;
use orange_program::scene::card::deck::{Deck, MAX_BYTES};
use rusqlite::{OptionalExtension, params};

const READ: &str = "无法读取本房间卡组，请检查资料库";
const WRITE: &str = "无法保存本房间卡组，请检查资料库";
const STALE: &str = "房间或卡组已变化，请先导出草稿并重新打开房间";

impl RoomStore {
    pub(crate) fn card_room(&self) -> i64 {
        self.active
    }
    pub(crate) fn card_deck(&self) -> Result<(i64, Option<Deck>), &'static str> {
        let row = self
            .db
            .query_row(
                "SELECT revision, CASE WHEN contents IS NULL THEN NULL
             WHEN length(CAST(contents AS BLOB))<=?2 THEN contents ELSE '' END
             FROM room_card_decks WHERE room_id=?1",
                params![self.active, MAX_BYTES],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()
            .map_err(|_| READ)?;
        let Some((rev, content)) = row else {
            return Ok((0, None));
        };
        if rev <= 0 {
            return Err(READ);
        }
        Ok((
            rev,
            content.map(|s| Deck::from_json(s.as_bytes())).transpose()?,
        ))
    }

    pub(crate) fn save_card_deck(
        &self,
        room: i64,
        expected: i64,
        deck: Option<&Deck>,
    ) -> Result<i64, &'static str> {
        if room != self.active || expected < 0 || expected == i64::MAX {
            return Err(STALE);
        }
        let text = if let Some(d) = deck {
            d.validate()?;
            let s = serde_json::to_string(d).map_err(|_| WRITE)?;
            if s.len() as u64 > MAX_BYTES {
                return Err(WRITE);
            }
            Some(s)
        } else {
            None
        };
        let changed = if expected == 0 {
            if text.is_none() {
                return Err(STALE);
            }
            self.db.execute(
                "INSERT INTO room_card_decks(room_id,revision,contents)
                SELECT id,1,?2 FROM rooms WHERE id=?1 ON CONFLICT(room_id) DO NOTHING",
                params![room, text],
            )
        } else {
            self.db.execute(
                "UPDATE room_card_decks SET revision=revision+1,contents=?3
                WHERE room_id=?1 AND revision=?2 AND EXISTS(SELECT 1 FROM rooms WHERE id=?1)",
                params![room, expected, text],
            )
        }
        .map_err(|_| WRITE)?;
        if changed != 1 {
            return Err(STALE);
        }
        Ok(expected + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    fn example() -> Deck {
        Deck::from_json(include_bytes!(
            "../../../../assets/templates/PetStreet.orange-cards"
        ))
        .unwrap()
    }
    #[test]
    fn room_card_decks_reject_stale_saves_across_clear_and_room_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("room.sqlite");
        let open = || RoomStore::initialize(Connection::open(&path).unwrap()).unwrap();
        let mut db = open();
        let second = open();
        let first = db.card_room();
        let before = db.load().unwrap().revision;
        assert_eq!(db.card_deck(), Ok((0, None)));
        let mut d = example();
        assert_eq!(db.save_card_deck(first, 0, Some(&d)), Ok(1));
        assert!(second.save_card_deck(first, 0, Some(&d)).is_err());
        assert_eq!(second.card_deck(), Ok((1, Some(d.clone()))));
        assert_eq!(second.save_card_deck(first, 1, None), Ok(2));
        assert!(db.save_card_deck(first, 1, Some(&d)).is_err());
        assert!(db.save_card_deck(first, 0, Some(&d)).is_err());
        assert_eq!(db.card_deck(), Ok((2, None)));
        assert_eq!(db.save_card_deck(first, 2, Some(&d)), Ok(3));
        assert!(second.save_card_deck(first, 1, None).is_err());
        assert_eq!(db.load().unwrap().revision, before);
        let other = db.create("Second").unwrap().id;
        db.select(other).unwrap();
        assert_eq!(db.card_deck(), Ok((0, None)));
        assert!(db.save_card_deck(first, 3, None).is_err());
        d.cards.truncate(1);
        db.save_card_deck(other, 0, Some(&d)).unwrap();
        assert_eq!(open().card_deck(), Ok((1, Some(d))));
        db.select(first).unwrap();
        assert_eq!(open().card_deck(), Ok((3, Some(example()))));
    }
    #[test]
    fn room_card_decks_validate_every_saved_entry_and_reject_corrupt_storage() {
        let db = RoomStore::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let id = db.card_room();
        let mut deck = example();
        deck.cards[1].seconds = 0;
        assert!(db.save_card_deck(id, 0, Some(&deck)).is_err());
        assert_eq!(db.card_deck(), Ok((0, None)));
        for text in ["{}".to_owned(), " ".repeat(MAX_BYTES as usize + 1)] {
            db.db
                .execute(
                    "INSERT OR REPLACE INTO room_card_decks VALUES(?1,1,?2)",
                    params![id, text],
                )
                .unwrap();
            assert!(db.card_deck().is_err());
        }
    }
}
