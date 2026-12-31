//! Explicit room handoff. The wire format is an allow-list, not a database dump.
mod starters;
use super::{
    Asset, BUILTINS, Deck, Draft, ImageStore, Pack, Path, PathBuf, Studio, egui, fs, mpsc, rooms,
    team,
};
#[cfg(test)]
pub(crate) mod tests;
use crate::production::card_deck::storage as cards;
use crate::production::{self, host::Plan, playlist::preset::Preset};
use orange_program::{
    scene::{Input, card::deck::Deck as CardDeck},
    video::Profile,
};
use orange_sessions::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{self, BufReader, BufWriter, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAGIC: &[u8; 8] = b"ORROOM01";
// Preserve the original bytes when neither optional attachment is selected.
// Older readers must reject a packet they cannot restore completely.
const WITH_PLAYLIST: &[u8; 8] = b"ORROOM02";
const WITH_CARDS: &[u8; 8] = b"ORROOM03";
fn card_field<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<CardDeck>, D::Error> {
    CardDeck::deserialize(d).map(Some)
}
fn playlist_field<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Preset>, D::Error> {
    Preset::deserialize(d).map(Some)
}
const MAX_HEADER: usize = 3 * 1024 * 1024;
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    title: String,
    deck: Deck,
    presenter: Plan,
    video: Profile,
    actors: BTreeSet<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "playlist_field"
    )]
    playlist: Option<Preset>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "card_field"
    )]
    cards: Option<CardDeck>,
}
fn builtin(digest: &str) -> bool {
    BUILTINS
        .iter()
        .any(|(id, _)| Asset::Builtin { id: (*id).into() }.content_digest().ok() == Some(digest))
}
impl Header {
    fn custom_roles(&self) -> BTreeSet<String> {
        self.deck
            .scenes
            .iter()
            .flat_map(|s| &s.layers)
            .filter_map(|layer| match &layer.input {
                Input::Avatar { digest } => Some(digest),
                _ => None,
            })
            .chain(self.presenter.preferred_actor.iter())
            .filter(|d| !builtin(d))
            .cloned()
            .collect()
    }
    fn portable(&mut self, embed: bool) {
        self.video.encoder = None;
        for (id, settings) in &mut self.presenter.sheet.presenters {
            if !settings.voice.id.is_empty() {
                settings.voice.id.clear();
                self.presenter.confirm_voice.insert(id.clone());
            }
        }
        self.actors = if embed {
            self.custom_roles()
        } else {
            Default::default()
        };
    }
    fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.chars().count() > 120
            || self.title.chars().any(char::is_control)
        {
            return Err("房间名称无效，请先修改名称".into());
        }
        self.deck.validate()?;
        if let Some(list) = &self.playlist {
            list.check(&self.deck.scenes)?;
            list.check_cards(self.cards.as_ref())?;
        }
        if let Some(cards) = &self.cards {
            cards.validate()?;
        }
        self.video.validate()?;
        if self.video.encoder.is_some()
            || !self.presenter.valid()
            || self
                .presenter
                .sheet
                .presenters
                .values()
                .any(|v| !v.voice.id.is_empty())
        {
            return Err("房间包含无效的主持或本机设备设置".into());
        }
        if !self.actors.is_empty() && self.actors != self.custom_roles() {
            return Err("角色清单与房间引用不一致".into());
        }
        Ok(())
    }
    fn read(input: &mut impl Read) -> Result<Self> {
        let mut magic = [0; 8];
        input.read_exact(&mut magic)?;
        if &magic != MAGIC && &magic != WITH_PLAYLIST && &magic != WITH_CARDS {
            return Err("房间包格式或版本不支持".into());
        }
        let data = field(input, MAX_HEADER)?;
        let mut expected = [0; 32];
        input.read_exact(&mut expected)?;
        if <[u8; 32]>::from(Sha256::digest(&data)) != expected {
            return Err("房间清单校验失败".into());
        }
        let header: Self = serde_json::from_slice(&data)?;
        if &magic != header.magic() {
            return Err("房间包版本与轮播或卡组清单不一致".into());
        }
        header.validate()?;
        Ok(header)
    }
    fn magic(&self) -> &'static [u8; 8] {
        if self.cards.is_some() {
            WITH_CARDS
        } else if self.playlist.is_some() {
            WITH_PLAYLIST
        } else {
            MAGIC
        }
    }
    fn write(&self, out: &mut impl Write) -> Result<()> {
        self.validate()?;
        let data = serde_json::to_vec(self)?;
        out.write_all(self.magic())?;
        put(out, &data, MAX_HEADER)?;
        out.write_all(&Sha256::digest(&data))?;
        Ok(())
    }
    fn describe(&self, ui: &mut egui::Ui) {
        let layers = self.deck.scenes.iter().flat_map(|s| &s.layers);
        let devices = layers
            .filter(|l| matches!(l.input, Input::Capture { .. }))
            .count();
        ui.strong(&self.title);
        if self.deck.scenes.iter().any(|s| s.mask_count() != 0) {
            ui.colored_label(ui.visuals().warn_fg_color,"局部遮挡只作用于合成画面，房间包包含未遮挡的原始素材。接收端需 0.2.123 或更新版本。");
        }
        if self
            .deck
            .scenes
            .iter()
            .flat_map(|scene| &scene.layers)
            .any(|l| matches!(l.input, Input::Timer { .. }))
        {
            ui.weak("含画面计时器，接收工作台和播出节点需要 0.2.121 或更新版本。");
        }
        if self
            .deck
            .scenes
            .iter()
            .flat_map(|scene| &scene.layers)
            .any(|l| l.slideshow().is_some())
        {
            ui.weak(
                "图片轮播图层需要 0.2.135 或更新版本。按图片播完自动切场需要 0.2.136 或更新版本。",
            );
        }
        ui.label(format!(
            "{} 个场景 · {} 段节目 · {} 条资料 · {} 个自定义角色版本",
            self.deck.scenes.len(),
            self.presenter.sheet.items.len(),
            self.presenter.sheet.materials.cards.len(),
            self.custom_roles().len()
        ));
        ui.label(format!(
            "{}p · {} fps · {} kbps · 待绑定采集 {} 层",
            self.video.resolution.short_edge(),
            self.video.rate.fps(),
            self.video.bitrate_kbps,
            devices
        ));
        if devices > 0 {
            ui.collapsing("核对待绑定的采集图层", |ui| {
                ui.weak("接收端需要重新绑定设备。尺寸锁定要求 0.2.187 或更新版本。");
                crate::relay::scenes::capture_inventory(ui, &self.deck);
            });
        }
        ui.collapsing("核对场景与素材", |ui| {
            for scene in &self.deck.scenes {
                ui.label(format!(
                    "{} · {} 层 · {} 个媒体文件",
                    scene.name,
                    scene.layers.len(),
                    scene.media_files().len()
                ));
            }
        });
    }
}
fn field(input: &mut impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut count = [0; 4];
    input.read_exact(&mut count)?;
    let n = u32::from_le_bytes(count) as usize;
    if n == 0 || n > limit {
        return Err("房间包字段长度无效".into());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(data)
}
fn put(out: &mut impl Write, bytes: &[u8], limit: usize) -> Result<()> {
    if bytes.is_empty() || bytes.len() > limit {
        return Err("房间包内容过大".into());
    }
    out.write_all(&u32::try_from(bytes.len())?.to_le_bytes())?;
    out.write_all(bytes)?;
    Ok(())
}

struct Stream<'a, T>(T, &'a AtomicBool);
impl<T> Stream<'_, T> {
    fn check(&self) -> io::Result<()> {
        if self.1.load(Ordering::Acquire) {
            Err(io::Error::other("操作已取消"))
        } else {
            Ok(())
        }
    }
}
impl<T: Read> Read for Stream<'_, T> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.0.read(b)
    }
}
impl<T: Write> Write for Stream<'_, T> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.check()?;
        self.0.flush()
    }
}

pub(crate) struct Outgoing {
    header: Header,
    store: ImageStore,
    profile: PathBuf,
    selected: Option<Asset>,
    playlist_note: Option<&'static str>,
    // Keep saved text out of the header until the operator opts in.
    available_cards: Option<CardDeck>,
    card_note: Option<&'static str>,
}
impl Outgoing {
    fn export(mut self, path: &Path, embed: bool, cancel: &AtomicBool) -> Result<()> {
        if path.exists() {
            return Err("请选择一个新的房间包文件名".into());
        }
        self.header.portable(embed);
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("导出路径无效")?)?;
        {
            let mut out = Stream(BufWriter::new(tmp.as_file_mut()), cancel);
            self.header.write(&mut out)?;
            for key in &self.header.actors {
                out.check()?;
                let actor = match &self.selected {
                    Some(a) if a.content_digest()? == key => a.clone(),
                    _ => team::matched(&self.profile.join("SceneStudio"), key)?,
                };
                let pack = actor.read()?;
                let mut bytes = Vec::new();
                pack.write_bundle(&mut bytes)?;
                drop(pack);
                let checked = Pack::from_bundle(&bytes)?;
                if &checked.digest() != key {
                    return Err("角色版本已变化".into());
                }
                checked.load()?;
                put(&mut out, &bytes, orange_avatar::BUNDLE_LIMIT)?;
            }
            self.store.write_deck_assets(&self.header.deck, &mut out)?;
            out.flush()?;
        }
        tmp.as_file().sync_all()?;
        if cancel.load(Ordering::Acquire) {
            return Err("操作已取消".into());
        }
        tmp.persist_noclobber(path)?;
        Ok(())
    }
}
struct Incoming {
    package: starters::Package,
    preview: Option<starters::Preview>,
    size: u64,
    header: Header,
    name: String,
}
impl Incoming {
    fn describe_package(&self, ui: &mut egui::Ui) {
        self.header.describe(ui);
        if let Some(deck) = &self.header.cards {
            describe_cards(ui, deck, self.header.playlist.as_ref());
        }
        if let Some(list) = &self.header.playlist {
            list.describe(ui, &self.header.deck.scenes);
            ui.weak("轮播将保存在新房间中，打开后不会自动启动。");
        }
        ui.label(format!(
            "文件大小 {:.2} MiB · 包内自定义角色 {} 个 · 需确认本机音色 {} 个",
            self.size as f64 / 1048576.,
            self.header.actors.len(),
            self.header.presenter.confirm_voice.len()
        ));
    }
    fn preview(path: PathBuf) -> Result<Self> {
        let package = starters::Package::File(path);
        let (mut file, size) = package.open()?;
        let header = package.read(&mut file)?;
        let name = header.title.chars().take(48).collect();
        Ok(Self {
            package,
            header,
            name,
            size,
            preview: None,
        })
    }
    fn install(self, root: &Path, cancel: &AtomicBool) -> Result<i64> {
        rooms::Catalog::read(root)?.check_new(&self.name)?;
        let (file, size) = self.package.open()?;
        if size != self.size {
            return Err("确认后房间包大小已变化，请重新选择".into());
        }
        let mut input = Stream(file, cancel);
        let header = self.package.read(&mut input)?;
        if self.header != header {
            return Err("确认后房间清单已变化，请重新选择".into());
        }
        let staging = tempfile::Builder::new()
            .prefix("room-import-")
            .tempdir_in(root)?;
        let packaged = tempfile::Builder::new()
            .prefix("role-import-")
            .tempdir_in(root)?;
        for key in &header.actors {
            let bytes = field(&mut input, orange_avatar::BUNDLE_LIMIT)?;
            let pack = Pack::from_bundle(&bytes)?;
            drop(bytes);
            if &pack.digest() != key {
                return Err("角色原件与房间清单不符".into());
            }
            pack.load()?;
            pack.install(packaged.path())?;
        }
        // Validate the local representations before publishing shared originals.
        {
            let (draft, _) = Draft::open(staging.path()).map_err(|e| e.to_string())?;
            draft.save(&header.deck).map_err(|e| e.to_string())?;
        }
        header
            .presenter
            .save(&staging.path().join("presenter.json"))?;
        production::save_video(&staging.path().join("video.json"), &header.video)?;
        if let Some(deck) = &header.cards {
            cards::install(deck, staging.path())?;
        }
        if let Some(list) = &header.playlist {
            list.install(staging.path(), &header.deck.scenes)?;
        }
        let images = root.join("scene-images");
        if crate::profile::exists(&images, true)? {
            crate::profile::exists(&images.join("media"), true)?;
        }
        ImageStore::new(root).read_deck_assets(&header.deck, &mut input)?;
        if !header.actors.is_empty() {
            let library = team::library(root)?;
            fs::create_dir_all(&library)?;
            for key in &header.actors {
                input.check()?;
                let dest = library.join(key);
                if !crate::profile::exists(&dest, true)?
                    && fs::rename(packaged.path().join(key), &dest).is_ok()
                {
                    continue;
                }
                if !crate::profile::exists(&dest, true)?
                    || Pack::from_directory(&dest)?.digest() != *key
                {
                    return Err("无法安装角色版本，已保留原角色库".into());
                }
            }
        }
        input.check()?;
        rooms::Catalog::add_prepared(root, &self.name, staging)
    }
}

impl Outgoing {
    #[cfg(windows)]
    pub(crate) fn attach_room_playlist(
        &mut self,
        list: std::result::Result<Option<Preset>, &'static str>,
    ) {
        match list {
            Ok(Some(p))
                if p.check(&self.header.deck.scenes).is_ok()
                    && p.check_cards(self.available_cards.as_ref()).is_ok() =>
            {
                self.header.playlist = Some(p);
            }
            Ok(None) => {}
            _ => {
                self.playlist_note =
                    Some("已保存的轮播无法读取或与当前场景、卡组不匹配，本次移交不包含轮播。")
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn legacy(
        profile: &Path,
        room: crate::room::Room,
        deck: Deck,
        video: Profile,
        standby: orange_program::standby::Slate,
        actor: crate::characters::Entry,
        cards: std::result::Result<Option<CardDeck>, &'static str>,
    ) -> Result<Self> {
        let (available_cards, card_note) = match cards {
            Ok(decks) => (decks, None),
            Err(_) => (None, Some("无法读取已保存的卡组，本次只移交其他房间内容。")),
        };
        let presenter = Plan {
            name: actor.name,
            opening: room.opening,
            sheet: room.rundown,
            standby,
            preferred_actor: Some(actor.asset.content_digest()?.to_owned()),
            ..Default::default()
        };
        let title = if room.title.trim().is_empty() {
            "未命名房间".to_owned()
        } else {
            room.title
        };
        Ok(Self {
            header: Header {
                title,
                deck,
                presenter,
                video,
                actors: Default::default(),
                playlist: None,
                cards: None,
            },
            store: ImageStore::new(profile),
            profile: profile.into(),
            selected: Some(actor.asset),
            playlist_note: None,
            available_cards,
            card_note,
        })
    }
    fn studio(studio: &Studio) -> Result<Self> {
        if studio.editor.pending() || studio.production.unsaved_host() || studio.loading.is_some() {
            return Err("请先保存场景和主持草稿，等待素材准备完毕".into());
        }
        let root = &studio.rooms.root;
        let catalog = rooms::Catalog::read(root)?;
        let folder = catalog.path(root, studio.rooms.id)?;
        for name in ["draft.json", "presenter.json", "video.json"] {
            crate::profile::exists(&folder.join(name), false)?;
        }
        let deck = Draft::read(&studio.draft.path).map_err(|e| e.to_string())?;
        let (playlist, playlist_note) = match Preset::read_room(&folder) {
            Ok(Some(list)) if list.check(&deck.scenes).is_ok() => (Some(list), None),
            Ok(Some(_)) => (
                None,
                Some("房间保存的轮播与当前场景不匹配，本次不会打包轮播。请先核对并重新保存。"),
            ),
            Ok(None) => (None, None),
            Err(_) => (None, Some("无法读取已保存的轮播，本次只导出其他房间内容。")),
        };
        let (available_cards, card_note) = match cards::existing(&folder.join(cards::FILE)) {
            Ok(list) => (
                list,
                studio
                    .production
                    .unsaved_cards()
                    .then_some("信息卡有未保存的修改，移交只能选用已保存版本。"),
            ),
            Err(_) => (None, Some("无法读取已保存的卡组，本次只移交其他房间内容。")),
        };
        let (playlist, playlist_note) = if playlist
            .as_ref()
            .is_some_and(|p| p.check_cards(available_cards.as_ref()).is_err())
        {
            (
                None,
                Some("已保存的轮播与卡组不匹配，请重选随场卡并保存后再移交轮播。"),
            )
        } else {
            (playlist, playlist_note)
        };
        let mut presenter = Plan::load(&folder.join("presenter.json"))?;
        let selected = studio.editor.programme_host().cloned();
        if let Some(actor) = &selected {
            presenter.preferred_actor = Some(actor.content_digest()?.to_owned());
        }
        Ok(Self {
            header: Header {
                title: catalog.name(studio.rooms.id)?.to_owned(),
                deck,
                playlist,
                cards: None,
                video: production::load_video(&folder.join("video.json"))?,
                presenter,
                actors: Default::default(),
            },
            store: ImageStore::new(root),
            profile: root.parent().ok_or("房间资料路径无效")?.into(),
            selected,
            available_cards,
            card_note,
            playlist_note: playlist_note.or_else(|| {
                studio
                    .production
                    .unsaved_playlist()
                    .then_some("编辑中的轮播尚未保存。移交只使用已保存的设置。")
            }),
        })
    }
}
fn describe_cards(ui: &mut egui::Ui, deck: &CardDeck, list: Option<&Preset>) {
    let minimum = if deck.cards.iter().any(|card| card.scroll.is_some()) {
        "支持卡组滚动字幕条的版本".to_owned()
    } else {
        format!(
            "{} 或更新版本",
            list.map_or("0.2.103", Preset::minimum_with_cards)
        )
    };
    ui.label(format!(
        "含 {} 张信息卡原文，需用 {minimum} 打开。导入不会启动轮播。",
        deck.cards.len()
    ));
    ui.collapsing("核对卡组文字与时长", |ui| {
        for (i, card) in deck.cards.iter().enumerate() {
            ui.label(format!(
                "{}. {} {} · {} 秒{}",
                i + 1,
                card.title,
                card.text,
                card.seconds,
                card.motion_label()
            ));
        }
        let repeat = if deck.rounds == 0 {
            "持续循环".to_owned()
        } else {
            format!("{} 轮", deck.rounds)
        };
        ui.weak(format!("{repeat} · 卡片间隔 {} 秒", deck.gap_seconds));
    });
}

enum Done {
    Read(Box<Incoming>),
    Exported,
    Installed(i64),
}
struct Work {
    stop: Arc<AtomicBool>,
    response: mpsc::Receiver<std::result::Result<Done, String>>,
}
#[derive(Default)]
pub(crate) struct Panel {
    visible: bool,
    busy: Option<Work>,
    outgoing: Option<Box<Outgoing>>,
    include_playlist: bool,
    include_cards: bool,
    incoming: Option<Box<Incoming>>,
    installed: Option<i64>,
    embed: bool,
    note: String,
}
impl Panel {
    pub(super) fn open(&mut self) {
        self.note.clear();
        self.visible = true;
    }
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }
    pub(super) fn busy(&self) -> bool {
        self.busy.is_some()
    }
    fn export_selection(&mut self, source: Result<Outgoing>) {
        self.visible = true;
        self.embed = false;
        self.outgoing = None;
        self.installed = None;
        self.include_cards = false;
        self.note.clear();
        match source {
            Ok(room) => {
                self.include_playlist = room
                    .header
                    .playlist
                    .as_ref()
                    .is_some_and(|list| !list.needs_cards());
                self.outgoing = Some(Box::new(room));
            }
            Err(e) => self.note = e.to_string(),
        }
    }
    #[cfg(windows)]
    pub(crate) fn legacy(
        &mut self,
        store: &crate::room::RoomStore,
        room: &crate::room::Room,
        dirty_cards: bool,
        dirty_playlist: bool,
    ) {
        self.export_selection(
            orange_sessions::user_data().and_then(|profile| store.portable_room(room, &profile)),
        );
        if dirty_playlist
            && let Some(room) = &mut self.outgoing
            && room.playlist_note.is_none()
        {
            room.playlist_note = Some("轮播有未保存的修改，移交只能选用已保存版本。");
        }
        if dirty_cards
            && let Some(room) = &mut self.outgoing
            && room.card_note.is_none()
        {
            room.card_note = Some("信息卡有未保存的修改，移交只能选用已保存版本。");
        }
    }
    fn run(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&AtomicBool) -> Result<Done> + Send + 'static,
    ) {
        let (tx, response) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(false));
        let stop = flag.clone();
        let ctx = ctx.clone();
        self.installed = None;
        self.busy = Some(Work { stop, response });
        self.note.clear();
        std::thread::spawn(move || {
            let result = work(&flag).map_err(|e| {
                if flag.load(Ordering::Acquire) {
                    "房间移交已取消".to_owned()
                } else {
                    e.to_string()
                }
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, studio: Option<&mut Studio>) {
        let Some(job) = &self.busy else {
            return;
        };
        let reply = match job.response.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("文件任务中断，请核对本机资料".to_owned()),
            Ok(r) => r,
        };
        let job_cancelled = job.stop.load(Ordering::Acquire);
        self.busy = None;
        self.note = match reply {
            Ok(Done::Read(_)) if job_cancelled => "已取消预览。".into(),
            Ok(Done::Read(package)) => {
                self.incoming = Some(package);
                String::new()
            }
            Ok(Done::Exported) => {
                "已导出房间包。请在接收电脑的独立场景制作中打开「房间移交」。".to_owned()
            }
            Ok(Done::Installed(id)) => {
                if let Some(studio) = studio {
                    studio.rooms.refresh();
                    self.installed = Some(id);
                }
                format!(
                    "已新建本机房间 #{id}，当前房间保持不变。请先核对内容、设备和音色，再开始输出。"
                )
            }
            Err(e) => e,
        };
    }
    #[cfg(windows)]
    pub(crate) fn show_legacy(&mut self, ctx: &egui::Context) {
        self.show(ctx, None);
    }
    pub(super) fn show(&mut self, ctx: &egui::Context, mut studio: Option<&mut Studio>) {
        if !self.visible {
            return;
        }
        self.poll(studio.as_deref_mut());
        let mut open = true;
        egui::Window::new("房间移交 · Windows 与 Mac")
            .open(&mut open)
            .collapsible(false)
            .default_width(490.)
            .default_height(600.)
            .vscroll(true)
            .show(ctx, |ui| self.content(ui, studio));
        if self.busy() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            if !open && let Some(work) = &self.busy {
                work.stop.store(true, Ordering::Release);
            }
        } else if !open {
            *self = Self::default();
        }
    }
    fn content(&mut self, ui: &mut egui::Ui, studio: Option<&mut Studio>) {
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
        if let Some(work) = &self.busy {
            ui.spinner();
            if work.stop.load(Ordering::Acquire) {
                ui.label("正在停止…");
            } else if ui.button("取消文件操作").clicked() {
                work.stop.store(true, Ordering::Release);
            }
            return;
        }
        if let Some(source) = &self.outgoing {
            source.header.describe(ui);
            if let Some(note) = source.playlist_note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            if let Some(note) = source.card_note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            if let Some(deck) = &source.available_cards {
                ui.checkbox(&mut self.include_cards, "同时移交已保存的卡组和文字原文");
                if self.include_cards {
                    describe_cards(
                        ui,
                        deck,
                        source
                            .header
                            .playlist
                            .as_ref()
                            .filter(|_| self.include_playlist),
                    );
                }
            }
            if let Some(list) = &source.header.playlist {
                let ready = !list.needs_cards() || self.include_cards;
                if !ready {
                    self.include_playlist = false;
                    ui.weak("此轮播关联了信息卡。请先勾选移交卡组，再决定是否同时移交轮播。");
                }
                ui.add_enabled(
                    ready,
                    egui::Checkbox::new(&mut self.include_playlist, "包含本房间保存的轮播"),
                );
                if self.include_playlist {
                    list.describe(ui, &source.header.deck.scenes);
                    if !self.include_cards {
                        ui.weak(format!(
                            "含轮播的房间包需要 {} 或更新版本。接收端仍须自行确认开播和轮播。",
                            list.minimum_room_reader()
                        ));
                    }
                } else {
                    ui.weak("本次不包含场景轮播，原房间设置不变。");
                }
            }
            ui.label("使用打开移交窗口时已保存的草稿。包括隐藏图层原件、开场词、节目单、未审核资料与角色设定，请先确认有权移交。");
            if !source.header.custom_roles().is_empty() {
                ui.checkbox(&mut self.embed, "同时打包引用的自定义角色原件");
                if !self.embed {
                    ui.weak("只保留角色版本。接收端需另行提供相同版本的角色包。");
                }
            }
            ui.weak("不导出平台目标、口令、设备绑定、录制路径、历史记录和本机编码器。");
            if ui.button("另存房间包").clicked()
                && let Some(mut path) = rfd::FileDialog::new()
                    .add_filter("Orange 房间包", &["orange-room"])
                    .set_file_name("studio.orange-room")
                    .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension("orange-room");
                }
                let mut source = self.outgoing.take().unwrap();
                if self.include_cards {
                    source.header.cards = source.available_cards.take();
                }
                if !self.include_playlist {
                    source.header.playlist = None;
                }
                let embed = self.embed;
                self.run(ui.ctx(), move |stop| {
                    source.export(&path, embed, stop)?;
                    Ok(Done::Exported)
                });
            }
            return;
        }
        let Some(desk) = studio else {
            return;
        };
        if let Some(id) = self.installed {
            if ui.button("在房间管理中打开…").clicked() {
                desk.rooms.review(id);
                *self = Self::default();
                return;
            }
            ui.separator();
        }
        if let Some(import) = &mut self.incoming {
            let builtin = import.preview.is_some();
            if builtin {
                ui.heading(&import.header.title);
                ui.weak("确认后新建本机房间，保留当前草稿。不启动录制、推流、朗读或采集。");
            } else {
                import.describe_package(ui);
                ui.weak("仅预读了清单。请只导入可信来源。校验通过后会新建房间，不改动当前房间，不启动采集和输出。");
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("新房间名称");
                ui.add(egui::TextEdit::singleline(&mut import.name).char_limit(48));
            });
            let (create, cancel) = ui
                .horizontal_wrapped(|ui| {
                    let create = ui
                        .add_enabled(
                            !import.name.trim().is_empty(),
                            egui::Button::new("校验并创建新房间"),
                        )
                        .clicked();
                    let cancel = ui
                        .button(if builtin {
                            "返回示例列表"
                        } else {
                            "放弃导入"
                        })
                        .clicked();
                    (create, cancel)
                })
                .inner;
            if create {
                let package = self.incoming.take().unwrap();
                let root = desk.rooms.root.clone();
                self.run(ui.ctx(), move |stop| {
                    Ok(Done::Installed(package.install(&root, stop)?))
                });
            } else if cancel {
                self.incoming = None;
            } else if let Some(preview) = &mut import.preview {
                ui.separator();
                preview.show(ui);
                ui.collapsing("房间内容与轮播详情", |ui| {
                    import.describe_package(ui)
                });
            }
            return;
        }
        ui.strong("从内置示例新建");
        ui.weak("可离线查看横竖屏布局。选择示例只会预览，确认后才会新建房间。");
        for example in starters::Example::ALL {
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                if ui.button(example.label()).clicked() {
                    let root = desk.rooms.root.clone();
                    self.run(ui.ctx(), move |stop| {
                        Ok(Done::Read(Box::new(starters::Preview::load(
                            &root, example, stop,
                        )?)))
                    });
                }
                ui.weak(example.description());
            });
        }
        ui.separator();
        ui.label("可接收旧 Windows 房间或独立工作台的房间包。导入后要重新绑定采集和音色。");
        ui.horizontal_wrapped(|ui| {
            if ui.button("导出当前房间").clicked() {
                self.export_selection(Outgoing::studio(desk));
            }
            if ui.button("选择房间包").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Orange 房间包", &["orange-room"])
                    .pick_file()
            {
                self.run(ui.ctx(), move |_| {
                    Ok(Done::Read(Box::new(Incoming::preview(path)?)))
                });
            }
        });
    }
}
