//! Recheck the file or the Windows room revision when committing a draft.
use super::{
    Control, Panel, Scene, egui,
    preset::{Preset, ROOM_FILE},
};
use std::path::{Path, PathBuf};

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
    saved: Result<Option<Preset>, &'static str>,
    confirm_clear: bool,
    checked: Option<Vec<Scene>>,
    stale: bool,
    live_note: Option<&'static str>,
}
impl Panel {
    pub(in crate::production) fn for_room(folder: &Path) -> Self {
        Self::from_saved(Location::File(folder.into()), Preset::read_room(folder))
    }
    #[cfg(windows)]
    pub(super) fn check_room_review(
        &self,
        store: &crate::room::RoomStore,
        scenes: &[Scene],
    ) -> Result<(), &'static str> {
        let Some(Room {
            location: Location::Database { room, revision },
            ..
        }) = &self.room
        else {
            return Err("本场房间未就绪");
        };
        store.review_playlist(*room, *revision, &Preset::snapshot(self, scenes)?)
    }
    #[cfg(windows)]
    pub(crate) fn windows_room(store: &crate::room::RoomStore) -> Self {
        let (revision, list) = match store.playlist() {
            Ok((revision, list)) => (revision, Ok(list)),
            Err(e) => (0, Err(e)),
        };
        Self::from_saved(
            Location::Database {
                room: store.active_id(),
                revision,
            },
            list,
        )
    }
    fn from_saved(location: Location, saved: Result<Option<Preset>, &'static str>) -> Self {
        let mut panel = Self::default();
        if let Ok(Some(list)) = &saved {
            list.apply(&mut panel);
        }
        panel.room = Some(Room {
            location,
            saved,
            confirm_clear: false,
            checked: None,
            stale: false,
            live_note: None,
        });
        panel
    }

    pub(crate) fn dirty(&self) -> bool {
        let Some(room) = &self.room else { return false };
        match &room.saved {
            Ok(Some(list)) => list.differs(self),
            _ => !self.entries.is_empty(),
        }
    }

    pub(crate) fn revert(&mut self) {
        let Some(room) = &mut self.room else { return };
        room.confirm_clear = false;
        let saved = room.saved.clone();
        if let Ok(Some(list)) = saved {
            list.apply(self);
        } else {
            self.entries.clear();
            self.rounds = 1;
            self.clear_review();
        }
        self.note.clear();
    }

    #[cfg(test)]
    pub(super) fn save_room(&mut self, scenes: &[Scene]) -> Result<(), &'static str> {
        self.save_to(scenes, &Control::Studio(None))
    }
    fn save_to(&mut self, scenes: &[Scene], control: &Control<'_>) -> Result<(), &'static str> {
        let list = Preset::snapshot(self, scenes)?;
        let room = self.room.as_mut().ok_or("未选择本机房间")?;
        room.write(Some(list), control)?;
        room.confirm_clear = false;
        room.checked = None;
        self.clear_review();
        Ok(())
    }

    #[cfg(test)]
    fn clear_room(&mut self) -> Result<(), &'static str> {
        self.clear_from(&Control::Studio(None))
    }
    fn clear_from(&mut self, control: &Control<'_>) -> Result<(), &'static str> {
        let room = self.room.as_mut().ok_or("未选择本机房间")?;
        if !std::mem::take(&mut room.confirm_clear) || !matches!(room.saved, Ok(Some(_))) {
            return Err("请先确认清除已保存的轮播设置");
        }
        room.write(None, control)?;
        room.checked = None;
        self.revert();
        Ok(())
    }

    // Rebinding a local device does not change a portable scene digest.
    // Hash only when the saved scenes change, not on every repaint.
    pub(super) fn changed_scenes(&mut self, scenes: &[Scene]) -> bool {
        let Some(room) = &mut self.room else {
            return false;
        };
        let Ok(Some(list)) = &room.saved else {
            return false;
        };
        if room.checked.as_deref() != Some(scenes) {
            room.stale = list.check(scenes).is_err();
            room.checked = Some(scenes.to_vec());
        }
        room.stale
    }

    pub(super) fn save_while_running(
        &mut self,
        ui: &mut egui::Ui,
        editor: &super::Editor,
        control: &Control<'_>,
    ) {
        if self.dirty() && !self.entries.is_empty() {
            ui.weak("保存使用编辑区当前场景，正在执行的轮播保持原样。");
            if ui
                .add_enabled(
                    !editor.pending(),
                    egui::Button::new("保存编辑区轮播到本房间"),
                )
                .clicked()
            {
                let outcome = self.save_to(&editor.saved_scenes(), control);
                if let Some(room) = &mut self.room {
                    room.live_note = Some(
                        outcome
                            .err()
                            .unwrap_or("已保存本房间轮播，下次启动前仍需确认。"),
                    );
                }
            }
        }
        if let Some(note) = self.room.as_ref().and_then(|r| r.live_note) {
            ui.label(note);
        }
    }

    pub(super) fn storage(&mut self, ui: &mut egui::Ui, scenes: &[Scene], control: &Control<'_>) {
        if let Some(room) = &mut self.room {
            room.live_note = None;
        }
        let dirty = self.dirty();
        let stale = self.changed_scenes(scenes);
        let Some(room) = &self.room else {
            return;
        };
        let has_file = matches!(room.saved, Ok(Some(_)));
        if let Err(e) = room.saved {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{e}。原文件已保留，可另行导出当前列表。"),
            );
        } else if let Ok(Some(saved)) = &room.saved {
            ui.weak(format!("房间已保存 · {}", saved.description()));
        }
        if stale {
            let message = "已保存的轮播引用了已修改或删除的场景。请核对后重新保存，否则移交时不会附带此列表。";
            ui.colored_label(ui.visuals().warn_fg_color, message);
        }
        if let Err(e) = self.check_links() {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        if dirty {
            ui.weak("轮播修改尚未保存到本房间。");
        }
        if room.confirm_clear {
            ui.strong("清除本房间保存的轮播并清空编辑列表？场景和素材将保留。");
            ui.horizontal_wrapped(|ui| {
                if ui.button("确认清除轮播").clicked() {
                    self.note = self
                        .clear_from(control)
                        .err()
                        .unwrap_or("已清除本房间轮播。")
                        .into();
                }
                if ui.button("保留轮播").clicked() {
                    self.room.as_mut().unwrap().confirm_clear = false;
                }
            });
            return;
        }
        let can_save = room.saved.is_ok() && !self.entries.is_empty() && (dirty || stale);
        if !has_file && self.entries.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let label = if stale {
                "按当前场景更新并保存"
            } else {
                "保存本房间轮播"
            };
            if ui.add_enabled(can_save, egui::Button::new(label)).clicked() {
                self.note = self
                    .save_to(scenes, control)
                    .err()
                    .unwrap_or("已保存到本房间，重开后仍需确认轮播。")
                    .into();
            }
            if dirty && ui.button("撤销轮播修改").clicked() {
                self.revert();
            }
            if has_file && ui.button("清除已保存轮播…").clicked() {
                self.room.as_mut().unwrap().confirm_clear = true;
                self.clear_review();
            }
        });
    }
}

impl Room {
    fn write(&mut self, list: Option<Preset>, control: &Control<'_>) -> Result<(), &'static str> {
        let old = self
            .saved
            .as_ref()
            .map_err(|_| "原房间轮播无法读取，未覆盖")?;
        match (&mut self.location, control) {
            (Location::File(folder), Control::Studio(_)) => {
                if Preset::read_room(folder)?.as_ref() != old.as_ref() {
                    return Err("轮播文件已被修改，未覆盖。请另行导出并重新打开房间。");
                }
                let file = folder.join(ROOM_FILE);
                if let Some(p) = &list {
                    p.write(&file, old.is_some())?;
                } else {
                    std::fs::remove_file(file).map_err(|_| "无法清除房间轮播")?;
                }
            }
            #[cfg(windows)]
            (Location::Database { room, revision }, Control::Room { store, .. }) => {
                *revision = store.save_playlist(*room, *revision, list.as_ref())?;
            }
            #[cfg(windows)]
            _ => return Err("轮播与当前房间不匹配"),
        }
        self.saved = Ok(list);
        self.confirm_clear = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::production::playlist::{Entry, Hold};
    use orange_program::scene::{
        Deck, Input,
        capture::{Kind, Target},
    };
    use std::fs;

    #[test]
    fn room_draft_is_atomic_does_not_export_devices_and_checks_external_changes() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join(ROOM_FILE);
        let mut deck = Deck::default();
        deck.scenes[0]
            .add(Input::Capture {
                source: Kind::Window,
                stretch: false,
                standby_on_loss: false,
                target: Some(Target::Window {
                    handle: 31,
                    process: 82,
                    thread: 3,
                    class: "private-class".into(),
                }),
            })
            .unwrap();
        let mut panel = Panel::for_room(base.path());
        assert!(!panel.dirty() && !file.exists());
        panel.entries = vec![Entry::new(1), Entry::new(2), Entry::new(1)];
        panel.rounds = 0;
        assert!(panel.dirty());
        panel.save_room(&deck.scenes).unwrap();
        assert!(!panel.dirty());
        let text = fs::read_to_string(&file).unwrap();
        for key in [
            "private-class",
            "process",
            "handle",
            "thread",
            "captures",
            "窗口",
            "全屏测试",
            "stream_key",
            "token",
        ] {
            assert!(!text.contains(key));
        }
        let mut restored = Panel::for_room(base.path());
        assert_eq!(restored.entries, panel.entries);
        assert_eq!(restored.rounds, 0);
        let Input::Capture { target, .. } = &mut deck.scenes[0].layers[1].input else {
            panic!()
        };
        *target = None;
        assert!(!restored.changed_scenes(&deck.scenes));
        deck.scenes[1].name = "changed".into();
        assert!(restored.changed_scenes(&deck.scenes));
        restored.save_room(&deck.scenes).unwrap();
        assert!(!restored.changed_scenes(&deck.scenes));
        let updated = fs::read(&file).unwrap();
        assert_ne!(updated, text.as_bytes());
        panel.rounds = 2;
        assert!(panel.save_room(&deck.scenes).is_err());
        panel.room.as_mut().unwrap().confirm_clear = true;
        assert!(panel.clear_room().is_err());
        assert_eq!(fs::read(&file).unwrap(), updated);
        restored.entries[0].hold = Hold::MediaEnd { layer: 999 };
        assert!(restored.save_room(&deck.scenes).is_err());
        assert_eq!(fs::read(&file).unwrap(), updated);
        restored.revert();
        assert!(!restored.dirty());
        assert!(restored.clear_room().is_err());
        restored.room.as_mut().unwrap().confirm_clear = true;
        restored.clear_room().unwrap();
        assert!(!file.exists() && restored.entries.is_empty() && !restored.dirty());
    }

    #[test]
    fn bad_room_settings_cannot_replace_the_original() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(ROOM_FILE);
        for bytes in [
            b"{".to_vec(),
            vec![b' '; super::super::preset::MAX_BYTES as usize + 1],
        ] {
            fs::write(&path, &bytes).unwrap();
            let mut desk = Panel::for_room(tmp.path());
            assert!(desk.entries.is_empty());
            desk.entries.push(Entry::new(1));
            assert!(desk.save_room(&Deck::default().scenes).is_err());
            desk.room.as_mut().unwrap().confirm_clear = true;
            assert!(desk.clear_room().is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
}
