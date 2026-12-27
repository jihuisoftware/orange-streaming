//! Local-only room storage and deliberate portable exports. Never reuse
//! the live draft or an inbox entry as a saved card.
use super::{Deck, Output, Panel};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, &'static str>;
pub(crate) const FILE: &str = "card-deck.json";
pub(crate) use orange_program::scene::card::deck::MAX_BYTES;

enum Location {
    File(PathBuf),
    #[cfg(windows)]
    Database {
        room: i64,
        revision: i64,
    },
}

pub(super) struct Room {
    location: Location,
    pub saved: Result<Option<Deck>>,
}

pub(crate) fn read(path: &Path) -> Result<Deck> {
    if !crate::profile::exists(path, false).map_err(|_| "信息卡文件路径无效")? {
        return Err("找不到信息卡文件");
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "无法读取信息卡文件")?;
    Deck::from_json(&bytes)
}
pub(crate) fn existing(path: &Path) -> Result<Option<Deck>> {
    if crate::profile::exists(path, false).map_err(|_| "信息卡文件路径无效")? {
        read(path).map(Some)
    } else {
        Ok(None)
    }
}

pub(crate) fn install(deck: &Deck, folder: &Path) -> Result<()> {
    write(deck, &folder.join(FILE), false)
}
fn write(deck: &Deck, path: &Path, replace: bool) -> Result<()> {
    deck.validate()?;
    let bytes = serde_json::to_vec_pretty(deck).map_err(|_| "无法生成信息卡文件")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("信息卡文件过大");
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("请重新选择目录")?)
        .map_err(|_| "无法创建信息卡临时文件")?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "信息卡写入失败，请检查空间和权限")?;
    if replace {
        temp.persist(path)
            .map_err(|_| "信息卡保存失败，请关闭正在使用该文件的程序")?;
    } else {
        temp.persist_noclobber(path)
            .map_err(|_| "未写入，请使用新的文件名")?;
    }
    Ok(())
}

impl Room {
    fn update(&mut self, deck: Option<&Deck>, output: &Output<'_>) -> Result<()> {
        let original = self
            .saved
            .as_ref()
            .map_err(|_| "原有卡组损坏，未覆盖，请先导出新文件")?;
        if deck.is_none() && original.is_none() {
            return Err("本房间还没有保存信息卡");
        }
        match (&mut self.location, output) {
            (Location::File(path), Output::Studio(_)) => {
                if existing(path)?.as_ref() != original.as_ref() {
                    return Err("房间信息卡已被修改，请先导出草稿并重新打开房间");
                }
                if let Some(d) = deck {
                    write(d, path, original.is_some())?;
                } else {
                    fs::remove_file(path).map_err(|_| "无法清除房间信息卡")?;
                }
            }
            #[cfg(windows)]
            (Location::Database { room, revision }, Output::Room { store, .. }) => {
                *revision = store.save_card_deck(*room, *revision, deck)?;
            }
            #[cfg(windows)]
            _ => return Err("信息卡与当前房间不匹配"),
        }
        self.saved = Ok(deck.cloned());
        Ok(())
    }
}
impl Panel {
    pub(crate) fn for_room(folder: &Path) -> Self {
        let path = folder.join(FILE);
        let saved = existing(&path);
        Self::from_location(Location::File(path), saved)
    }
    #[cfg(windows)]
    pub(crate) fn windows_room(store: &crate::room::RoomStore) -> Self {
        let (revision, saved) = match store.card_deck() {
            Ok((revision, cards)) => (revision, Ok(cards)),
            Err(e) => (0, Err(e)),
        };
        Self::from_location(
            Location::Database {
                room: store.active_id(),
                revision,
            },
            saved,
        )
    }
    fn from_location(location: Location, saved: Result<Option<Deck>>) -> Self {
        let deck = saved
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .cloned()
            .unwrap_or_default();
        Self {
            deck,
            room: Some(Room { location, saved }),
            ..Default::default()
        }
    }
    pub(crate) fn saved_cards(&self) -> &[orange_program::scene::card::Spec] {
        self.room
            .as_ref()
            .and_then(|r| r.saved.as_ref().ok())
            .and_then(Option::as_ref)
            .map_or(&[], |d| d.cards.as_slice())
    }
    pub(crate) fn dirty(&self) -> bool {
        match self
            .room
            .as_ref()
            .and_then(|r| r.saved.as_ref().ok())
            .and_then(Option::as_ref)
        {
            Some(d) => d != &self.deck,
            None => !self.deck.cards.is_empty(),
        }
    }
    pub(super) fn save(&mut self, output: &Output<'_>) -> Result<()> {
        self.room
            .as_mut()
            .ok_or("请先选择本机房间")?
            .update(Some(&self.deck), output)
    }
    pub(super) fn clear_saved(&mut self, output: &Output<'_>) -> Result<()> {
        self.room
            .as_mut()
            .ok_or("请先选择本机房间")?
            .update(None, output)?;
        self.reset(Deck::default());
        Ok(())
    }
    pub(super) fn revert(&mut self) {
        let saved = self
            .room
            .as_ref()
            .and_then(|r| r.saved.as_ref().ok())
            .and_then(Option::as_ref);
        self.reset(saved.cloned().unwrap_or_default());
    }
    pub(super) fn export(&self, path: &Path) -> Result<()> {
        write(&self.deck, path, false)
    }
}
