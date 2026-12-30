//! The portable format contains an order and scene content fingerprints.
//! Device choices, paths, names and runtime authorizations are never copied.
use super::*;
use orange_program::scene::transition::Effect;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub(crate) const ROOM_FILE: &str = "playlist.json";
pub(crate) const MAX_BYTES: u64 = 128 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preset {
    version: u8,
    rounds: u32,
    items: Vec<Reference>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Reference {
    entry: Entry,
    scene_sha256: String,
}

pub(crate) fn digest(scene: &Scene) -> Result<String, &'static str> {
    // Scene serialization deliberately omits bound device targets.
    let data = serde_json::to_vec(scene).map_err(|_| "场景内容无效")?;
    Ok(format!("{:x}", Sha256::digest(&data)))
}

fn requires_new_effect(t: Transition) -> bool {
    !matches!(
        t.effect,
        Effect::Cut | Effect::Dissolve | Effect::FadeBlack | Effect::WipeLeft | Effect::WipeRight
    )
}

impl Preset {
    fn version_for(items: &[Reference]) -> u8 {
        if items.iter().any(|i| i.entry.transition.effect.is_zoom()) {
            7
        } else if items.iter().any(|i| i.entry.hold.operator()) {
            6
        } else if items.iter().any(|i| i.entry.transition.effect.is_slide()) {
            5
        } else if items
            .iter()
            .any(|i| i.entry.transition.effect.palette().is_some())
        {
            4
        } else if items.iter().any(|i| i.entry.media_fade.is_some()) {
            3
        } else if items.iter().any(|i| i.entry.cue.is_some()) {
            2
        } else {
            1
        }
    }
    pub(crate) fn needs_cards(&self) -> bool {
        self.items.iter().any(|i| i.entry.cue.is_some())
    }
    pub(crate) fn check_cards(
        &self,
        deck: Option<&orange_program::scene::card::deck::Deck>,
    ) -> Result<(), &'static str> {
        if !self.needs_cards() {
            return Ok(());
        }
        let deck = deck.ok_or("随场信息卡需要匹配的卡组")?;
        deck.validate()?;
        let mut library = cue::Library::default();
        library.update(&deck.cards);
        for link in self.items.iter().filter_map(|i| i.entry.cue) {
            if library.get(link).is_none() {
                return Err("随场信息卡与卡组不匹配");
            }
        }
        Ok(())
    }
    fn has_fades(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.entry.media_fade.is_some())
    }
    pub(crate) fn minimum_with_cards(&self) -> &'static str {
        match self.minimum_room_reader() {
            "0.2.98" | "0.2.101" => "0.2.103",
            minimum => minimum,
        }
    }
    pub(crate) fn minimum_room_reader(&self) -> &'static str {
        if self.version == 7 {
            return "0.2.183";
        }
        if self.version == 6 {
            return "0.2.181";
        }
        if self.version == 5 {
            return "0.2.175";
        }
        if self.version == 4 {
            return "0.2.168";
        }
        if self.has_fades() {
            return "0.2.152";
        }
        if self
            .items
            .iter()
            .any(|r| matches!(r.entry.hold, Hold::SlideshowEnd { .. }))
        {
            return "0.2.136";
        }
        if self
            .items
            .iter()
            .any(|r| matches!(r.entry.hold, Hold::Countdown { .. }))
        {
            return "0.2.121";
        }
        if self.needs_cards() {
            return "0.2.104";
        }
        if self
            .items
            .iter()
            .any(|e| requires_new_effect(e.entry.transition))
        {
            "0.2.101"
        } else {
            "0.2.98"
        }
    }
    pub(super) fn snapshot(panel: &Panel, scenes: &[Scene]) -> Result<Self, &'static str> {
        panel.check()?;
        let mut items = Vec::with_capacity(panel.entries.len());
        for &entry in &panel.entries {
            items.push(Reference {
                entry,
                scene_sha256: digest(entry.scene(scenes)?)?,
            });
        }
        Ok(Self {
            version: Self::version_for(&items),
            rounds: panel.rounds,
            items,
        })
    }
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }
    pub(crate) fn rounds(&self) -> u32 {
        self.rounds
    }
    pub(crate) fn description(&self) -> String {
        let count = if self.rounds() == 0 {
            "持续循环".into()
        } else {
            format!("{} 轮", self.rounds)
        };
        format!("场景轮播 · {} 项 · {count}", self.len())
    }
    pub(crate) fn describe(&self, ui: &mut egui::Ui, scenes: &[Scene]) {
        ui.collapsing(self.description(), |ui| {
            for (i, item) in self.items.iter().enumerate() {
                let step = item.entry;
                let name = scenes
                    .iter()
                    .find(|s| s.id == step.id)
                    .map_or("场景已删除", |s| s.name.as_str());
                let hold = if i + 1 == self.len() && self.rounds == 1 {
                    "保留末项".into()
                } else {
                    step.hold.label()
                };
                ui.label(format!(
                    "{}. #{} {name} · {} · {hold}",
                    i + 1,
                    step.id,
                    step.transition.effect.description()
                ));
                if let Some(fade) = step.media_fade {
                    ui.weak(fade.description());
                }
                if let Some(cue) = step.cue {
                    ui.weak(format!("随场卡片 · 切入后 {} 秒显示", cue.delay_seconds));
                }
            }
        });
    }
    fn validate(&self) -> Result<(), &'static str> {
        let required = Self::version_for(&self.items);
        if self.version != required
            || self.rounds > MAX_ROUNDS
            || !(1..=MAX_SCENES).contains(&self.len())
        {
            return Err("轮播设置的版本、数量或轮数无效");
        }
        for (index, r) in self.items.iter().enumerate() {
            if let Some(link) = r.entry.cue
                && !orange_program::scene::playlist::delay_fits(
                    link.delay_seconds,
                    r.entry.hold,
                    r.entry.transition,
                    self.rounds == 1 && index + 1 == self.items.len(),
                )
            {
                return Err("随场卡片延时与停留时间不符");
            }
            if r.entry.id == 0
                || r.entry.media_fade.is_some_and(|f| !f.valid())
                || r.entry.transition.validate().is_err()
                || !r.entry.hold.valid()
                || !r.entry.hold.after_transition(r.entry.transition)
                || r.scene_sha256.len() != 64
                || !r
                    .scene_sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err("轮播设置含有无效的场景、摘要、等待或转场参数");
            }
        }
        Ok(())
    }
    pub(crate) fn check(&self, scenes: &[Scene]) -> Result<(), &'static str> {
        self.validate()?;
        for item in &self.items {
            if digest(item.entry.scene(scenes)?)? != item.scene_sha256 {
                return Err("房间中的场景与文件不一致，请核对房间和场景版本");
            }
        }
        Ok(())
    }
    pub(super) fn differs(&self, panel: &Panel) -> bool {
        self.rounds != panel.rounds
            || !self
                .items
                .iter()
                .map(|r| r.entry)
                .eq(panel.entries.iter().copied())
    }
    pub(super) fn apply(&self, panel: &mut Panel) {
        panel.entries = self.items.iter().map(|r| r.entry).collect();
        panel.rounds = self.rounds;
        panel.clear_review();
    }
    fn read(path: &Path) -> Result<Self, &'static str> {
        let mut raw = Vec::new();
        File::open(path)
            .map_err(|_| "无法打开轮播设置")?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut raw)
            .map_err(|_| "无法读取轮播设置")?;
        Self::parse(&raw)
    }
    pub(crate) fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() as u64 > MAX_BYTES {
            return Err("轮播设置文件过大");
        }
        let preset: Self = serde_json::from_slice(raw).map_err(|_| "无法识别轮播设置文件")?;
        preset.validate()?;
        Ok(preset)
    }
    pub(crate) fn read_room(folder: &Path) -> Result<Option<Self>, &'static str> {
        let path = folder.join(ROOM_FILE);
        if !crate::profile::exists(&path, false).map_err(|_| "房间轮播路径无效")? {
            return Ok(None);
        }
        Self::read(&path).map(Some)
    }
    pub(super) fn write(&self, path: &Path, replace: bool) -> Result<(), &'static str> {
        self.validate()?;
        let mut draft = tempfile::NamedTempFile::new_in(path.parent().ok_or("请选择轮播文件目录")?)
            .map_err(|_| "无法创建轮播临时文件")?;
        let data = serde_json::to_vec_pretty(self).map_err(|_| "无法导出轮播设置")?;
        draft
            .write_all(&data)
            .and_then(|_| draft.as_file().sync_all())
            .map_err(|_| "文件未完整写入，请重新保存")?;
        if replace {
            draft.persist(path).map_err(|_| "无法替换本房间轮播设置")?;
        } else {
            draft
                .persist_noclobber(path)
                .map_err(|_| "创建失败，请换用未占用的新文件名")?;
        }
        Ok(())
    }
    pub(crate) fn install(&self, folder: &Path, scenes: &[Scene]) -> Result<(), &'static str> {
        self.check(scenes)?;
        self.write(&folder.join(ROOM_FILE), false)
    }
    #[cfg(test)]
    pub(crate) fn linked_example(
        scenes: &[Scene],
        deck: &orange_program::scene::card::deck::Deck,
    ) -> Self {
        Self::linked_starter(scenes, deck).unwrap()
    }
    pub(crate) fn linked_starter(
        scenes: &[Scene],
        deck: &orange_program::scene::card::deck::Deck,
    ) -> Result<Self, &'static str> {
        let mut list = Panel::default();
        list.cards.update(&deck.cards);
        let effects = [
            Effect::Cut,
            Effect::PushUp,
            Effect::PushLeft,
            Effect::IrisOpen,
        ];
        for ((scene, spec), effect) in scenes.iter().zip(&deck.cards).zip(effects) {
            list.entries.push(Entry {
                id: scene.id,
                hold: Hold::Seconds {
                    seconds: u32::from(spec.seconds) + 3,
                },
                transition: Transition {
                    effect,
                    duration_ms: if effect == Effect::Cut { 0 } else { 800 },
                },
                media_fade: None,
                cue: Some(cue::Link {
                    digest: cue::digest(spec),
                    delay_seconds: 1,
                }),
            });
        }
        Self::snapshot(&list, scenes)
    }
    #[cfg(test)]
    pub(crate) fn fixture(scenes: &[Scene], ids: &[u32], rounds: u32) -> Self {
        let mut entries: Vec<_> = ids.iter().map(|&id| Entry::new(id)).collect();
        for (index, entry) in entries.iter_mut().enumerate() {
            entry.hold = Hold::Seconds {
                seconds: 1 + index as u32,
            };
            if index == 1 {
                entry.transition = Transition {
                    effect: Effect::Dissolve,
                    duration_ms: 400,
                };
            }
        }
        Self::snapshot(
            &Panel {
                entries,
                rounds,
                ..Default::default()
            },
            scenes,
        )
        .unwrap()
    }
}

#[cfg(test)]
impl crate::production::Panel {
    pub(crate) fn playlist_copy(&self, scenes: &[Scene]) -> Result<Preset, &'static str> {
        Preset::snapshot(&self.playlist, scenes)
    }
    pub(crate) fn store_playlist(
        &mut self,
        preset: Preset,
        scenes: &[Scene],
    ) -> Result<(), &'static str> {
        preset.check(scenes)?;
        preset.apply(&mut self.playlist);
        self.playlist.save_room(scenes)
    }
}

impl Panel {
    pub(super) fn color_tour(&mut self, scenes: &[Scene]) -> Result<(), &'static str> {
        self.install_tour(
            scenes,
            include_bytes!("../../../../../assets/templates/ColorTour.orange-playlist"),
        )
    }
    pub(super) fn slide_tour(&mut self, scenes: &[Scene]) -> Result<(), &'static str> {
        self.install_tour(
            scenes,
            include_bytes!("../../../../../assets/templates/SlideTour.orange-playlist"),
        )
    }
    pub(super) fn zoom_tour(&mut self, scenes: &[Scene]) -> Result<(), &'static str> {
        self.install_tour(
            scenes,
            include_bytes!("../../../../../assets/templates/ZoomTour.orange-playlist"),
        )
    }
    fn install_tour(&mut self, scenes: &[Scene], bytes: &[u8]) -> Result<(), &'static str> {
        let [first, second, ..] = scenes else {
            return Err("请先保存两个场景");
        };
        if !self.entries.is_empty() || self.review.is_some() {
            return Err("请先清空编辑区并取消核对");
        }
        // The built-in tours borrow only timing and effects. External
        // imports still check the exact scene digests before replacing a draft.
        let example = Preset::parse(bytes)?;
        self.entries = example
            .items
            .iter()
            .enumerate()
            .map(|(i, step)| Entry {
                id: if i % 2 == 0 { second.id } else { first.id },
                transition: step.entry.transition,
                hold: step.entry.hold,
                cue: None,
                media_fade: None,
            })
            .collect();
        self.clear_review();
        self.rounds = 1;
        Ok(())
    }
    pub(super) fn save(&self, path: &Path, scenes: &[Scene]) -> Result<(), &'static str> {
        Preset::snapshot(self, scenes)?.write(path, false)
    }
    pub(super) fn load(&mut self, path: &Path, scenes: &[Scene]) -> Result<(), &'static str> {
        let preset = Preset::read(path)?;
        preset.check(scenes)?;
        preset.apply(self);
        Ok(())
    }
    pub(super) fn files(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        let dialog = || rfd::FileDialog::new().add_filter("场景轮播", &["orange-playlist"]);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.entries.is_empty(), egui::Button::new("导出轮播设置…"))
                .clicked()
                && let Some(path) = dialog()
                    .set_file_name("场景轮播.orange-playlist")
                    .save_file()
            {
                self.note = self
                    .save(&path, scenes)
                    .err()
                    .unwrap_or("已导出轮播设置，不含素材和设备授权。")
                    .into();
            }
            if ui.button("载入轮播设置…").clicked()
                && let Some(path) = dialog().pick_file()
            {
                self.note = self
                    .load(&path, scenes)
                    .err()
                    .unwrap_or("已载入，请核对场景与采集来源。")
                    .into();
            }
        });
        let colored = self
            .entries
            .iter()
            .any(|e| e.transition.effect.palette().is_some());
        let zooms = self.entries.iter().any(|e| e.transition.effect.is_zoom());
        let slides = self.entries.iter().any(|e| e.transition.effect.is_slide());
        let manual = self.entries.iter().any(|e| e.hold.operator());
        if zooms {
            ui.weak("含角落缩放转场的轮播、房间包和备份需要 0.2.183 或更新版本。");
        } else if manual {
            ui.weak("含手动切场的轮播、房间包和备份需要 0.2.181 或更新版本。");
        } else if slides {
            ui.weak("含覆盖或移出转场的轮播、房间包和备份需要 0.2.175 或更新版本。");
        } else if colored {
            ui.weak("含自选色转场的轮播、房间包和备份需要 0.2.168 或更新版本。");
        } else if self.entries.iter().any(|e| e.media_fade.is_some()) {
            ui.weak("含素材淡变的轮播需要 0.2.152 或更新版本。");
        }
        if self.has_links() {
            ui.weak(
                "随场卡需要 0.2.104 或更新版本。轮播仅保存卡片摘要和延时，请另行导出配套卡组。",
            );
        } else if !manual
            && !colored
            && !slides
            && !zooms
            && self
                .entries
                .iter()
                .any(|e| requires_new_effect(e.transition))
        {
            ui.weak("当前轮播使用了新转场，载入设置或还原备份需要 0.2.101 或更新版本。");
        }
        ui.weak("设置只适用于内容匹配的房间。载入成功后替换当前列表，仍要单独确认开播和轮播。");
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
impl Preset {
    pub(crate) fn playback(scenes: &[Scene], steps: &[Value]) -> Self {
        let entries = steps
            .iter()
            .cloned()
            .map(|s| serde_json::from_value(s).unwrap())
            .collect();
        Self::snapshot(
            &Panel {
                entries,
                rounds: 2,
                ..Default::default()
            },
            scenes,
        )
        .unwrap()
    }
}
