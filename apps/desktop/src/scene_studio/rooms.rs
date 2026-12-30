//! Local studio rooms share immutable media. Index 1 keeps all pre-0.2.42
//! paths. Names are display data only and can never select a directory.
use super::*;
use orange_sessions::Result as Checked;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub(crate) const FILE: &str = "rooms.json";
const LIMIT: u64 = 1024 * 1024;
const DEFAULT: &str = "默认直播间";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Catalog {
    version: u32,
    // IDs are one-based, append-only and never recycled.
    names: Vec<String>,
}
impl Default for Catalog {
    fn default() -> Self {
        Self {
            version: 1,
            names: vec![DEFAULT.into()],
        }
    }
}
impl Catalog {
    fn validate(&self) -> Checked<()> {
        if self.version != 1 || self.names.is_empty() {
            return Err("直播间目录版本或内容无效".into());
        }
        let mut seen = HashSet::new();
        for name in &self.names {
            if name.trim() != name
                || name.is_empty()
                || name.chars().count() > 48
                || name.chars().any(char::is_control)
            {
                return Err("房间名需为 1–48 个可见字符".into());
            }
            if !seen.insert(name.to_lowercase()) {
                return Err("已有同名直播间".into());
            }
        }
        Ok(())
    }
    pub(crate) fn read(root: &Path) -> Checked<Self> {
        let path = root.join(FILE);
        if !crate::profile::exists(&path, false)? {
            return Ok(Self::default());
        }
        let file = File::open(path)?;
        if file.metadata()?.len() > LIMIT {
            return Err("直播间目录过大".into());
        }
        let catalog: Self = serde_json::from_reader(io::BufReader::new(file))?;
        catalog.validate()?;
        Ok(catalog)
    }
    pub(crate) fn ids(&self) -> std::ops::RangeInclusive<i64> {
        1..=self.names.len() as i64
    }
    pub(super) fn name(&self, id: i64) -> Checked<&str> {
        if !self.ids().contains(&id) {
            return Err("找不到该直播间".into());
        }
        Ok(&self.names[id as usize - 1])
    }
    pub(crate) fn path(&self, root: &Path, id: i64) -> Checked<PathBuf> {
        self.name(id)?;
        if id == 1 {
            return Ok(root.to_owned());
        }
        let parent = root.join("rooms");
        let folder = parent.join(id.to_string());
        if crate::profile::exists(&parent, true)? {
            crate::profile::exists(&folder, true)?;
        }
        Ok(folder)
    }
    pub(crate) fn edit(
        root: &Path,
        rename: Option<(i64, &str)>,
        name: &str,
    ) -> Checked<(Self, i64)> {
        Self::commit(root, rename, name, None)
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn unused_name(&self, base: &str) -> String {
        let used: HashSet<_> = self.names.iter().map(|v| v.to_lowercase()).collect();
        if !used.contains(&base.to_lowercase()) {
            return base.into();
        }
        // Only fixed, short built-in titles are used here.
        let mut suffix = 2;
        loop {
            let candidate = format!("{base} ({suffix})");
            if !used.contains(&candidate.to_lowercase()) {
                return candidate;
            }
            suffix += 1;
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn check_new(mut self, name: &str) -> Checked<()> {
        self.names.push(name.trim().to_owned());
        self.validate()
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn add_prepared(
        root: &Path,
        name: &str,
        prepared: tempfile::TempDir,
    ) -> Checked<i64> {
        Self::commit(root, None, name, Some(prepared)).map(|(_, id)| id)
    }
    fn commit(
        root: &Path,
        rename: Option<(i64, &str)>,
        name: &str,
        prepared: Option<tempfile::TempDir>,
    ) -> Checked<(Self, i64)> {
        let lock_path = root.join("rooms.lock");
        crate::profile::exists(&lock_path, false)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.try_lock()
            .map_err(|_| "其他窗口正在编辑房间目录，请稍后重试")?;
        let mut catalog = Self::read(root)?;
        let name = name.trim().to_owned();
        let id = if let Some((id, previous)) = rename {
            if catalog.name(id)? != previous {
                return Err("房间名已变更，请刷新列表".into());
            }
            catalog.names[id as usize - 1] = name;
            id
        } else {
            catalog.names.push(name);
            let id = catalog.names.len() as i64;
            if crate::profile::exists(&catalog.path(root, id)?, true)? {
                return Err("新房间目录已存在，请检查本机资料后重试".into());
            }
            id
        };
        catalog.validate()?;
        let data = serde_json::to_vec_pretty(&catalog)?;
        if data.len() as u64 > LIMIT {
            return Err("直播间目录过大".into());
        }
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        if let Some(staging) = prepared {
            // A reader must never see the new room until both its files are
            // ready. The catalog lock serializes normal and team creations.
            let folder = catalog.path(root, id)?;
            let parent = root.join("rooms");
            if !crate::profile::exists(&parent, true)? {
                fs::create_dir(&parent)?;
            }
            fs::rename(staging.path(), &folder)?;
            if let Err(err) = file.persist(root.join(FILE)) {
                fs::rename(&folder, staging.path())?;
                return Err(err.into());
            }
        } else {
            file.persist(root.join(FILE))?;
        }
        Ok((catalog, id))
    }
}

pub(super) fn requested() -> Result<i64> {
    let mut args = std::env::args_os().skip(1);
    let mut id = None;
    while let Some(arg) = args.next() {
        if arg == "--studio-room" {
            if id.is_some() {
                return Err("房间编号重复".into());
            }
            id = Some(
                args.next()
                    .and_then(|v| v.to_str()?.parse::<i64>().ok())
                    .filter(|v| *v > 0)
                    .ok_or("房间编号无效")?,
            );
        }
    }
    Ok(id.unwrap_or(1))
}

#[derive(Default)]
struct Activity {
    rows: std::collections::BTreeMap<i64, orange_sessions::RunningRoom>,
    pending: Option<mpsc::Receiver<Checked<Vec<orange_sessions::RunningRoom>>>>,
    last: Option<std::time::Instant>,
    failed: bool,
}
impl Activity {
    fn tick(&mut self, ctx: &egui::Context, root: &Path) {
        use std::time::{Duration, Instant};
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                result => {
                    self.pending = None;
                    self.last = Some(Instant::now());
                    self.rows.clear();
                    self.failed = true;
                    if let Ok(Ok(rows)) = result {
                        self.rows.extend(rows.into_iter().map(|r| (r.id, r)));
                        self.failed = false;
                    }
                }
            }
        }
        if self
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let ctx = ctx.clone();
            let dir = root.to_owned();
            std::thread::spawn(move || {
                let result =
                    crate::profile::exists(&dir.join("studio.sqlite3"), false).and_then(|exists| {
                        if exists {
                            orange_sessions::running(&dir)
                        } else {
                            Ok(vec![])
                        }
                    });
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }
    fn status(&self, ui: &mut egui::Ui, id: i64) {
        if let Some(live) = self.rows.get(&id) {
            if live.stale || self.last.is_none_or(|at| at.elapsed().as_secs() > 5) {
                ui.colored_label(ui.visuals().warn_fg_color, "状态待核对");
            } else {
                ui.label(format!(
                    "本场 {} 秒 · 发送 {}/{} 路 · 重试 {} 路",
                    live.elapsed_ms / 1000,
                    live.sending,
                    live.targets,
                    live.retrying
                ));
            }
        }
    }
}

pub(super) struct Panel {
    activity: Activity,
    pub root: PathBuf,
    pub id: i64,
    catalog: Catalog,
    visible: bool,
    proposed: String,
    rename: String,
    confirm: Option<i64>,
    message: String,
    title_changed: bool,
    #[cfg(any(windows, target_os = "macos"))]
    examples: bool,
}
impl Panel {
    pub fn open(root: &Path, id: i64) -> Result<(Self, PathBuf)> {
        let catalog = Catalog::read(root).map_err(|e| e.to_string())?;
        let path = catalog.path(root, id).map_err(|e| e.to_string())?;
        let rename = catalog.name(id).unwrap().to_owned();
        Ok((
            Self {
                activity: Activity::default(),
                root: root.into(),
                id,
                catalog,
                visible: false,
                proposed: String::new(),
                rename,
                confirm: None,
                message: String::new(),
                title_changed: true,
                #[cfg(any(windows, target_os = "macos"))]
                examples: false,
            },
            path,
        ))
    }
    pub(super) fn current(&self) -> &str {
        self.catalog.name(self.id).expect("opened room")
    }
    pub(super) fn refresh(&mut self) {
        self.activity.last = None;
        match Catalog::read(&self.root) {
            Ok(catalog) if catalog.ids().contains(&self.id) => {
                self.catalog = catalog;
                self.rename = self.current().to_owned();
                self.message.clear();
                self.title_changed = true;
                self.confirm = None;
            }
            _ => self.message = "房间目录不可用，当前房间保持打开。".into(),
        }
    }
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if self.title_changed {
            let title = if self.id == 1 && self.current() == DEFAULT {
                "Orange Streaming · 场景制作".into()
            } else {
                format!("Orange Streaming · 场景制作 · {}", self.current())
            };
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title));
            self.title_changed = false;
        }
        if ui.toggle_value(&mut self.visible, "房间管理").clicked() && self.visible {
            self.refresh();
        }
        ui.strong(self.current());
    }
    pub fn visible(&self) -> bool {
        self.visible
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn take_examples(&mut self) -> bool {
        if !std::mem::take(&mut self.examples) {
            return false;
        }
        self.closed();
        true
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn review(&mut self, id: i64) {
        self.refresh();
        self.visible = true;
        if self.catalog.ids().contains(&id) && id != self.id {
            self.confirm = Some(id);
        }
    }
    pub fn closed(&mut self) {
        self.visible = false;
        self.confirm = None;
    }
    pub fn error(&mut self, e: &str) {
        self.message = e.to_owned();
        self.confirm = None;
    }
    pub fn show(&mut self, ctx: &egui::Context, can_switch: bool) -> Option<i64> {
        if !self.visible {
            return None;
        }
        self.activity.tick(ctx, &self.root);
        let mut visible = true;
        let mut switch = None;
        egui::Window::new("独立工作台 · 房间管理").open(&mut visible)
        .default_width(500.).resizable(true).vscroll(true).show(ctx,|ui|{
            ui.label("各房间单独保存场景、轮播设置、信息卡、主持人节目单和场次记录。同一房间只能在一个窗口编辑。");
            ui.horizontal_wrapped(|ui|{
                ui.label("当前房间");
                ui.add(egui::TextEdit::singleline(&mut self.rename).char_limit(48).desired_width(210.));
                if ui.button("重命名").clicked(){
                    match Catalog::edit(&self.root,Some((self.id,self.current())),&self.rename){
                        Ok((catalog,_))=>{self.catalog=catalog; self.rename=self.current().into();self.title_changed=true;self.message.clear();}
                        Err(e)=>self.error(&e.to_string()),
                    }
                }
            });
            ui.horizontal_wrapped(|ui|{
                ui.label("新房间名");
                ui.add(egui::TextEdit::singleline(&mut self.proposed).char_limit(48).desired_width(210.));
                if ui.button("新建房间").clicked(){
                    match Catalog::edit(&self.root,None,&self.proposed){
                        Ok((catalog,_))=>{self.catalog=catalog;self.proposed.clear();self.message="已新建，可在下方选择打开方式。".into();self.confirm=None;}
                        Err(e)=>self.error(&e.to_string()),
                    }
                }
                #[cfg(any(windows,target_os="macos"))]
                if ui.button("从示例新建…").clicked(){self.examples=true;}
                if ui.button("刷新列表").clicked(){self.refresh();}
            });
            if !can_switch{
                self.confirm=None;
                ui.weak("请先结束输出并处理未保存的场景、轮播、信息卡或主持草稿，也可用新窗口打开其他房间。");
            }
            if !self.message.is_empty(){ui.colored_label(ui.visuals().warn_fg_color,&self.message);}
            if self.activity.failed{ui.weak("暂时无法读取其他房间的播出状态。");}
            ui.separator();
            for id in self.catalog.ids(){
                ui.push_id(id,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.strong(format!("#{} · {}",id,self.catalog.name(id).unwrap()));
                        self.activity.status(ui,id);
                        if id==self.id {ui.label("当前"); return;}
                        let active=self.activity.rows.contains_key(&id);
                        if ui.add_enabled(can_switch && !active,egui::Button::new("本窗口切换")).clicked(){self.confirm=Some(id);}
                        if ui.button(if active{"接回后台"}else{"新窗口打开"}).on_hover_text("用新窗口打开本房间。若原窗口仍在使用，请回到原窗口操作。").clicked(){
                            let child=std::env::current_exe().and_then(|exe|{
                                let mut command=std::process::Command::new(exe);
                                command.args(["--scene-studio","--studio-room",&id.to_string()]);
                                if std::env::args_os().any(|arg|arg=="--opengl"){command.arg("--opengl");}
                                command.spawn()
                            });
                            match child {
                                Ok(mut c)=>{std::thread::spawn(move||{let _=c.wait();});self.message="已请求打开新窗口。".into();}
                                Err(_)=>self.error("无法启动工作台窗口"),
                            }
                        }
                    });
                    if self.confirm==Some(id) && !self.activity.rows.contains_key(&id){
                        ui.label("切换将释放当前预览，清空本窗口的设备绑定、推流目标、临时输出设置及未另存的提词稿。");
                        ui.horizontal(|ui|{
                            if ui.button("确认切换").clicked(){switch=Some(id);}
                            if ui.button("取消切换").clicked(){self.confirm=None;}
                        });
                    }
                });
            }
        });
        if !visible {
            self.closed();
        }
        switch
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::interact;
    use super::*;

    #[test]
    fn names_are_not_paths_and_stale_edits_do_not_overwrite_other_rooms() -> Checked<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path();
        let original = Catalog::read(base)?;
        assert_eq!(original.path(base, 1)?, base);
        assert!(!base.join(FILE).exists());
        let (catalog, id) = Catalog::edit(base, None, "  A/B 测试  ")?;
        assert_eq!(catalog.name(id)?, "A/B 测试");
        assert_eq!(catalog.path(base, id)?, base.join("rooms/2"));
        assert!(catalog.path(base, 0).is_err());
        assert!(catalog.path(base, i64::MAX).is_err());
        let before = fs::read(base.join(FILE))?;
        for invalid in ["a/b 测试", "  ", "有\n换行", &"播".repeat(49)] {
            assert!(Catalog::edit(base, None, invalid).is_err());
        }
        assert_eq!(fs::read(base.join(FILE))?, before);
        let lock = File::options()
            .read(true)
            .write(true)
            .open(base.join("rooms.lock"))?;
        lock.try_lock()?;
        assert!(Catalog::edit(base, None, "竞争写入").is_err());
        drop(lock);
        Catalog::edit(base, None, "第三间")?;
        let (catalog, _) = Catalog::edit(base, Some((id, "A/B 测试")), "新名")?;
        assert_eq!(catalog.name(3)?, "第三间");
        assert!(Catalog::edit(base, Some((id, "A/B 测试")), "旧窗口").is_err());
        assert_eq!(Catalog::read(base)?.name(id)?, "新名");
        fs::write(base.join(FILE), b"broken")?;
        assert!(Catalog::edit(base, None, "覆盖").is_err());
        assert_eq!(fs::read(base.join(FILE))?, b"broken");
        Ok(())
    }

    #[test]
    fn current_room_stays_open_when_another_is_locked_or_corrupt() {
        let root = tempfile::tempdir().unwrap();
        let mut desk = Studio::new(root.path()).unwrap();
        let (_, id) = Catalog::edit(root.path(), None, "演示间").unwrap();
        let mut second = Studio::in_room(root.path(), id).unwrap();
        assert!(desk.switch_room(id).is_err());
        assert_eq!(desk.rooms.id, 1);
        assert!(Studio::new(root.path()).is_err());
        let ctx = egui::Context::default();
        interact(&ctx, &mut second, &["新建场景"], "场景草稿");
        interact(
            &ctx,
            &mut second,
            &["虚拟主持", "本场启用主持", "使用示例节目"],
            "播报台词",
        );
        assert!(root.path().join("rooms/2/presenter.json").is_file());
        assert!(!root.path().join("presenter.json").exists());
        drop(second);
        desk.switch_room(id).unwrap();
        assert_eq!(desk.editor.saved_scenes().len(), 3);
        assert_ne!(desk.draft.path, root.path().join("draft.json"));
        desk.switch_room(1).unwrap();
        assert_eq!(desk.editor.saved_scenes().len(), 2);
        fs::write(root.path().join("rooms/2/draft.json"), b"{").unwrap();
        assert!(desk.switch_room(id).is_err());
        assert_eq!(desk.rooms.id, 1);
        assert!(Studio::new(root.path()).is_err());
        assert_eq!(
            fs::read(root.path().join("rooms/2/draft.json")).unwrap(),
            b"{"
        );
    }
    #[test]
    fn room_manager_confirms_switch_and_blocks_unsaved_trials() {
        let dir = tempfile::tempdir().unwrap();
        let mut desk = Studio::new(dir.path()).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        interact(&ctx, &mut desk, &["房间管理"], "新建房间");
        desk.rooms.proposed = "晚间直播".into();
        interact(&ctx, &mut desk, &["新建房间"], "#2 · 晚间直播");
        assert_eq!(desk.rooms.id, 1);
        interact(&ctx, &mut desk, &["本窗口切换"], "确认切换");
        interact(&ctx, &mut desk, &["确认切换"], "晚间直播");
        assert_eq!(desk.rooms.id, 2);
        interact(
            &ctx,
            &mut desk,
            &["调音台", "测试音 440 Hz", "试录 10 秒"],
            "停止试录",
        );
        assert!(desk.switch_room(1).is_err());
        assert_eq!(desk.rooms.id, 2);
    }

    #[test]
    fn card_edits_block_switches_and_the_library_stays_in_the_original_room() {
        use crate::production::card_deck::storage;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/templates/PetStreet.orange-cards");
        fs::copy(example, root.join(storage::FILE)).unwrap();
        let (_, second) = Catalog::edit(root, None, "other room").unwrap();
        let mut studio = Studio::new(root).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        interact(
            &ctx,
            &mut studio,
            &["录制与推流", "信息卡编排 · 4 张", "复制选中卡"],
            "保存本房间卡组",
        );
        assert!(studio.production.unsaved_cards());
        assert!(studio.switch_room(second).is_err());
        interact(
            &ctx,
            &mut studio,
            &["保存本房间卡组"],
            "已保存。下场仍须确认上屏。",
        );
        assert!(!studio.production.busy() && !studio.production.unsaved_cards());
        let saved = storage::read(&root.join(storage::FILE)).unwrap();
        assert_eq!(saved.cards.len(), 5);
        assert_eq!(saved.cards[0], saved.cards[1]);
        interact(
            &ctx,
            &mut studio,
            &["下移卡片", "撤销卡组修改"],
            "信息卡编排 · 5 张",
        );
        assert!(studio.can_switch());
        studio.switch_room(second).unwrap();
        assert!(!root.join("rooms/2").join(storage::FILE).exists());
        studio.switch_room(1).unwrap();
        assert!(studio.can_switch());
        assert_eq!(storage::read(&root.join(storage::FILE)).unwrap(), saved);
    }

    #[test]
    fn saved_playlists_reopen_only_in_their_own_room_and_edits_require_a_choice() {
        use crate::production::playlist::preset::{Preset, ROOM_FILE};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (_, second) = Catalog::edit(root, None, "另一个房间").unwrap();
        let mut studio = Studio::new(root).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        interact(
            &ctx,
            &mut studio,
            &["录制与推流", "场景轮播", "按场景顺序填入", "持续循环"],
            "保存本房间轮播",
        );
        assert!(studio.production.unsaved_playlist());
        assert!(!root.join(ROOM_FILE).exists());
        assert!(studio.switch_room(second).is_err());
        interact(
            &ctx,
            &mut studio,
            &["保存本房间轮播"],
            "已保存到本房间，重开后仍需确认轮播。",
        );
        let preset = Preset::read_room(root).unwrap().unwrap();
        assert_eq!(preset.len(), 2);
        assert_eq!(preset.rounds(), 0);
        assert!(studio.can_switch());
        interact(&ctx, &mut studio, &["持续循环"], "撤销轮播修改");
        assert!(studio.production.unsaved_playlist());
        interact(
            &ctx,
            &mut studio,
            &["撤销轮播修改"],
            "房间已保存 · 场景轮播 · 2 项 · 持续循环",
        );
        assert!(studio.can_switch());
        studio.switch_room(second).unwrap();
        assert!(Preset::read_room(&root.join("rooms/2")).unwrap().is_none());
        studio.switch_room(1).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        interact(
            &ctx,
            &mut studio,
            &["录制与推流", "场景轮播"],
            "房间已保存 · 场景轮播 · 2 项 · 持续循环",
        );
        assert!(!studio.production.busy() && !studio.production.unsaved_playlist());
        interact(
            &ctx,
            &mut studio,
            &["清除已保存轮播…", "保留轮播"],
            "清除已保存轮播…",
        );
        assert_eq!(Preset::read_room(root).unwrap(), Some(preset));
        interact(
            &ctx,
            &mut studio,
            &["清除已保存轮播…", "确认清除轮播"],
            "已清除本房间轮播。",
        );
        assert!(!root.join(ROOM_FILE).exists());
        assert!(studio.can_switch());
    }
}
