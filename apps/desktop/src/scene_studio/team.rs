//! Team sessions are scoped to this window and never enter a local profile.
//! Taking a rehearsal copy creates a separate room, not an in-place edit.
use super::{Asset, BUILTINS, Deck, Draft, Path, PathBuf, Studio, egui, mpsc, rooms};
use orange_program::{
    scene::{Input, Scene},
    team::{AssetVersion, Draft as Script},
};

#[derive(Clone)]
struct Rehearsal {
    scenes: Option<crate::team::scenes::Source>,
    include_scenes: bool,
    name: String,
    script: Script,
    asset: Option<Asset>,
}
#[derive(Default)]
pub(super) struct Window {
    panel: crate::team::Panel,
    proposed: Option<Rehearsal>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    writing: Option<mpsc::Receiver<Result<i64, String>>>,
    message: String,
}

pub(super) fn library(root: &Path) -> Result<PathBuf, String> {
    let path = root
        .parent()
        .ok_or("无法定位本机角色库")?
        .join("characters");
    crate::profile::exists(&path, true).map_err(|e| e.to_string())?;
    Ok(path)
}

fn installed(root: &Path, digest: &str) -> Result<Asset, String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("无效角色版本".into());
    }
    let path = library(root)?.join(digest);
    if !crate::profile::exists(&path, true).map_err(|e| e.to_string())? {
        return Err("本机没有匹配版本，请从团队取回或手动选择本地角色包".into());
    }
    Ok(Asset::Directory {
        path,
        digest: digest.to_owned(),
    })
}

pub(super) fn matched(root: &Path, digest: &str) -> Result<Asset, String> {
    for (id, _) in BUILTINS {
        let actor = Asset::Builtin { id: id.into() };
        if actor.content_digest().ok() == Some(digest) {
            return Ok(actor);
        }
    }
    let actor = installed(root, digest)?;
    actor
        .read()
        .map_err(|e| e.to_string())?
        .load()
        .map_err(|e| e.to_string())?;
    Ok(actor)
}

impl Rehearsal {
    fn new(
        root: &Path,
        script: Script,
        item: Option<AssetVersion>,
        local: Option<&Asset>,
        scenes: Option<crate::team::scenes::Source>,
    ) -> Result<Self, String> {
        if !script.validate() {
            return Err("团队草稿内容无效".into());
        }
        let asset = match item {
            Some(item) => Some(installed(root, &item.digest)?),
            None => local.cloned(),
        };
        let name = format!(
            "{} · 排练",
            script
                .title
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(43)
                .collect::<String>()
        );
        Ok(Self {
            include_scenes: scenes.is_some(),
            scenes,
            name,
            script,
            asset,
        })
    }
    fn create(
        &self,
        root: &Path,
        cancel: tokio::sync::oneshot::Receiver<()>,
    ) -> orange_sessions::Result<i64> {
        let mut deck = Deck::default();
        let mut scene = Scene::new(1, "团队排练".into());
        scene.add(Input::Pattern)?;
        if let Some(actor) = &self.asset {
            let digest = actor.content_digest()?.to_owned();
            if let Asset::Directory { .. } = actor {
                let pack = actor.read()?;
                pack.load()?;
                pack.install(&library(root)?)?;
            }
            scene.add(Input::Avatar { digest })?;
        }
        if let Some(source) = self.scenes.as_ref().filter(|_| self.include_scenes) {
            let mut scenes = source.import(root, cancel)?;
            if scenes.is_empty() || scenes.len() > 2 {
                return Err("团队场景数量无效".into());
            }
            for (index, s) in scenes.iter_mut().enumerate() {
                s.id = index as u32 + 1;
            }
            // The selected actor may be absent from the programme or may
            // differ from a role expected by the template. Keep both intact.
            let extra = scene.host().is_some() && scene.host() != scenes[0].host();
            deck.scenes = scenes;
            if extra {
                deck.append(scene)?;
                deck.selected = 1;
            }
        } else {
            deck.scenes[0] = scene;
        }
        let staged = tempfile::Builder::new()
            .prefix("rehearsal-")
            .tempdir_in(root)?;
        {
            let (draft, _) = Draft::open(staged.path()).map_err(|e| e.to_string())?;
            draft.save(&deck).map_err(|e| e.to_string())?;
        }
        crate::production::host::write_rehearsal(staged.path(), &self.script)?;
        rooms::Catalog::add_prepared(root, &self.name, staged)
    }
}

impl Window {
    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }
    fn poll(&mut self, rooms: &mut rooms::Panel) {
        let Some(rx) = &self.writing else {
            return;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("创建排练副本的任务中断".to_owned()),
            Ok(r) => r,
        };
        self.writing = None;
        self.cancel = None;
        self.message = match result {
            Ok(id) => {
                rooms.refresh();
                self.proposed = None;
                format!("已创建本机房间 #{id}。关闭团队窗口，在房间管理中打开副本。")
            }
            Err(e) => e,
        };
    }
    fn content(&mut self, ui: &mut egui::Ui, studio: &Studio) {
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if let Some(copy) = &mut self.proposed {
            ui.heading("创建本机排练副本");
            ui.label(format!(
                "{} · {} 段节目 · {} 条资料",
                copy.script.title,
                copy.script.rundown.items.len(),
                copy.script.rundown.materials.cards.len()
            ));
            ui.label("保留开场词、节目单和资料。副本不含口令、推流地址、排期或设备绑定。");
            if let Some(source) = &copy.scenes {
                ui.add_enabled_ui(self.writing.is_none(), |ui| {
                    ui.checkbox(&mut copy.include_scenes, "同时取回团队场景与素材");
                });
                for (i, v) in source.versions.iter().enumerate() {
                    ui.label(format!(
                        "{} · {} · {:.2} MiB",
                        if i == 0 { "主场景" } else { "备用画面" },
                        v.name,
                        v.bytes as f64 / 1048576.
                    ));
                    if v.needs_capture {
                        ui.weak("请在本机重新选择采集设备。");
                    }
                }
                ui.weak("备用画面作为第二个可编辑场景保存，使用前请自行指定本机备用画面。");
            }
            if !copy.include_scenes {
                ui.weak("副本使用本机测试画面。");
            }
            if copy.asset.is_some() {
                ui.label(
                    "副本包含角色图层。打开后点「匹配场景角色」，检查本机音色并按需启用主持。",
                );
            }
            let mut cancel = false;
            ui.add_enabled_ui(self.writing.is_none(), |ui| {
                ui.label("新房间名称");
                ui.add(egui::TextEdit::singleline(&mut copy.name).char_limit(48));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !copy.name.trim().is_empty(),
                            egui::Button::new("创建排练副本"),
                        )
                        .clicked()
                    {
                        let work = copy.clone();
                        let (stop, cancelled) = tokio::sync::oneshot::channel();
                        self.cancel = Some(stop);
                        let root = studio.rooms.root.clone();
                        let ctx = ui.ctx().clone();
                        let (tx, rx) = mpsc::channel();
                        self.writing = Some(rx);
                        self.message.clear();
                        std::thread::spawn(move || {
                            let result = work.create(&root, cancelled).map_err(|e| e.to_string());
                            let _ = tx.send(result);
                            ctx.request_repaint();
                        });
                    }
                    cancel = ui.button("取消创建").clicked();
                });
            });
            if self.writing.is_some() {
                ui.spinner();
                if copy.include_scenes
                    && self.cancel.as_ref().is_some_and(|s| !s.is_closed())
                    && ui.button("取消下载").clicked()
                    && let Some(stop) = self.cancel.take()
                {
                    let _ = stop.send(());
                }
            }
            if cancel {
                self.proposed = None;
                self.message.clear();
            }
            return;
        }
        ui.weak("关闭此窗口会断开团队连接。仅在明确发布时上传当前房间的主持内容或所选角色。");
        let local = studio.production.team_source(studio.rooms.current());
        if local.is_none() {
            ui.label("本机主持草稿未保存或无法读取，暂不可作为团队草稿。");
        }
        let asset = studio.editor.programme_host();
        if let Some(room) = self.panel.show(ui, local, asset) {
            self.message.clear();
            let scenes = self.panel.source(&room);
            match Rehearsal::new(&studio.rooms.root, room.draft, room.asset, asset, scenes) {
                Ok(copy) => self.proposed = Some(copy),
                Err(e) => self.message = e,
            }
            ui.ctx().request_repaint();
        }
    }
}

impl Studio {
    pub(super) fn team_window(&mut self, ctx: &egui::Context) {
        let Some(mut team) = self.team.take() else {
            return;
        };
        team.poll(&mut self.rooms);
        let mut open = true;
        egui::Window::new("团队工作台 · 独立窗口")
            .open(&mut open)
            .collapsible(false)
            .default_size([810., 550.])
            .vscroll(true)
            .show(ctx, |ui| team.content(ui, self));
        if open || team.busy() {
            self.team = Some(team);
        }
    }
}

#[cfg(test)]
pub(crate) fn verify_download(panel: &crate::team::Panel, room: orange_program::team::Room) {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().join("profile");
    let root = base.join("SceneStudio");
    let first = Studio::new(&root).unwrap();
    let asset = room.asset.clone().unwrap();
    let digest = asset.digest.clone();
    let library_root = orange_sessions::user_data().unwrap().join("SceneStudio");
    let actor = installed(&library_root, &digest).unwrap();
    actor
        .read()
        .unwrap()
        .install(&base.join("characters"))
        .unwrap();
    let source = panel.source(&room).unwrap();
    assert_eq!(source.versions.len(), 2);
    let script = room.draft;
    let mut copy = Rehearsal::new(&root, script.clone(), room.asset, None, Some(source)).unwrap();
    let (stop, rx) = tokio::sync::oneshot::channel();
    stop.send(()).unwrap();
    assert!(
        copy.create(&root, rx)
            .unwrap_err()
            .to_string()
            .contains("取消")
    );
    assert_eq!(rooms::Catalog::read(&root).unwrap().ids().count(), 1);
    let mut broken = copy.clone();
    broken.scenes.as_mut().unwrap().versions[0].bytes -= 1;
    let (_stop, rx) = tokio::sync::oneshot::channel();
    assert!(broken.create(&root, rx).is_err());
    assert!(!root.join("rooms/2").exists());
    copy.name = "团队演练".into();
    let (_stop, rx) = tokio::sync::oneshot::channel();
    assert_eq!(copy.create(&root, rx).unwrap(), 2);
    assert_eq!(first.rooms.id, 1);
    assert!(!first.production.busy());
    drop(first);
    let backup = folder.path().join("backup");
    crate::profile::run("--backup-profile", &base, &backup).unwrap();
    crate::profile::run("--verify-backup", &base, &backup).unwrap();
    let restored = folder.path().join("restored");
    crate::profile::run("--restore-profile", &restored, &backup).unwrap();
    let template = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeDawn.orange-scene"
    ));
    let expected = orange_program::scene::ImageStore::new(&folder.path().join("reference"))
        .import_scene_from(&template[..])
        .unwrap();
    let mut observations = Vec::new();
    for home in [base, restored] {
        let root = home.join("SceneStudio");
        let desk = Studio::in_room(&root, 2).unwrap();
        let scenes = desk.editor.saved_scenes();
        assert_eq!(scenes[0].layers.len(), 7);
        assert_eq!(scenes[0].media_files().len(), 1);
        assert_eq!(scenes[1].name, "本地备用卡");
        assert_eq!(scenes[1].layers, expected.layers);
        let animated = scenes[1]
            .layers
            .iter()
            .filter(|l| l.motion.landscape.is_some() && l.motion.portrait.is_some())
            .count();
        assert!(animated > 0);
        assert!(scenes.iter().any(|s| s.host() == Some(digest.as_str())));
        assert_eq!(
            matched(&root, &digest).unwrap().read().unwrap().digest(),
            digest
        );
        observations.push(serde_json::json!({
            "rooms":rooms::Catalog::read(&root).unwrap().ids().count(),
            "scenes":scenes.len(),"primary_layers":scenes[0].layers.len(),
            "primary_media":scenes[0].media_files().len(),"standby_layers":scenes[1].layers.len(),
            "animated_standby_layers":animated,
            "actor":digest,"started":desk.production.busy()
        }));
        let plan = desk.production.team_source(desk.rooms.current()).unwrap();
        assert_eq!(plan.opening, script.opening);
        assert_eq!(
            serde_json::to_value(plan.rundown).unwrap(),
            serde_json::to_value(&script.rundown).unwrap()
        );
        assert!(!desk.production.busy());
        for file in ["presenter.json", "draft.json"] {
            let bytes = std::fs::read_to_string(root.join("rooms/2").join(file)).unwrap();
            for key in [
                "ORANGE_TEST_TEAM_MEMBER",
                "ORANGE_TEST_PUBLISH_MEMBER",
                "ORANGE_TEST_TEAM_BASE",
            ] {
                assert!(!bytes.contains(&std::env::var(key).unwrap()));
            }
        }
    }
    assert_eq!(observations[0], observations[1]);
    println!(
        "TEAM_STUDIO_CHECK {}",
        serde_json::json!({
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "version":env!("CARGO_PKG_VERSION"), "original":observations[0],"restored":observations[1],
            "cancelled_before_creation":true,"wrong_size_rejected":true,"credentials_absent":true
        })
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_studio::tests::interact;
    fn script() -> Script {
        Script {
            title: "周末场".into(),
            opening: "试播开场".into(),
            rundown: Default::default(),
        }
    }
    #[test]
    fn team_window_does_not_switch_room_or_start_output() {
        let tmp = tempfile::tempdir().unwrap();
        let mut desk = Studio::new(tmp.path()).unwrap();
        let ctx = egui::Context::default();
        interact(&ctx, &mut desk, &["团队工作台"], "连接团队");
        assert!(desk.team.is_some() && !desk.can_switch());
        assert!(!desk.production.busy());
        assert!(!tmp.path().join("rooms.json").exists());
    }
    #[test]
    fn isolated_rehearsal_preserves_current_room_and_rejects_duplicate_or_invalid_drafts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("SceneStudio");
        let mut desk = Studio::new(&root).unwrap();
        let mut blank = script();
        blank.title.clear();
        assert!(Rehearsal::new(&root, blank, None, None, None).is_err());
        assert!(matched(&root, "../unsafe").is_err());
        let mut copy = Rehearsal::new(&root, script(), None, None, None).unwrap();
        let create = |copy: &Rehearsal| {
            let (_stop, rx) = tokio::sync::oneshot::channel();
            copy.create(&root, rx)
        };
        assert_eq!(create(&copy).unwrap(), 2);
        assert!(create(&copy).is_err());
        assert!(!root.join("rooms/3").exists());
        let original = std::fs::read(root.join("rooms/2/draft.json")).unwrap();
        copy.name = "小橘预演".into();
        let actor = Asset::Builtin {
            id: "orange-duck".into(),
        };
        copy.asset = Some(actor.clone());
        assert_eq!(create(&copy).unwrap(), 3);
        assert_eq!(
            std::fs::read(root.join("rooms/2/draft.json")).unwrap(),
            original
        );
        desk.switch_room(2).unwrap();
        assert!(desk.editor.scene_actor_digest().is_none());
        assert_eq!(
            desk.production
                .team_source(desk.rooms.current())
                .unwrap()
                .opening,
            "试播开场"
        );
        desk.switch_room(3).unwrap();
        let key = desk.editor.scene_actor_digest().unwrap();
        assert_eq!(matched(&root, key).unwrap(), actor);
        assert!(desk.editor.programme_host().is_none());
        assert!(!desk.production.busy());
        assert!(!root.join("presenter.json").exists());
    }
}
