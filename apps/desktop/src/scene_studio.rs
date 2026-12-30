//! Room-independent scene production. The same Editor and .orange-scene codec
//! serve both the live Windows desk and the offline desktop on macOS.
pub(crate) mod rooms;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod team;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod transfer;
use crate::relay::scenes::Editor;
use eframe::egui;
use orange_avatar::{Asset, Pack};
use orange_program::scene::{Deck, ImageStore};
use std::{
    error::Error,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub(crate) const MAX_DRAFT: u64 = 2 * 1024 * 1024;

pub(crate) fn profile_root() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = orange_sessions::user_data().map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let root = {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("找不到用户主目录")?;
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support/Orange Streaming")
        } else {
            home.join(".local/share/orange-streaming")
        }
    };
    Ok(root)
}
fn profile() -> Result<PathBuf> {
    Ok(profile_root()?.join("SceneStudio"))
}

struct Draft {
    path: PathBuf,
    _lock: File,
}
impl Draft {
    fn open(root: &Path) -> Result<(Self, Deck)> {
        fs::create_dir_all(root)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("draft.lock"))?;
        lock.try_lock().map_err(|e| {
            format!("无法独占场景草稿，请关闭另一个场景制作窗口并检查目录权限。{e}")
        })?;
        let path = root.join("draft.json");
        let deck = Self::read(&path)?;
        Ok((Self { path, _lock: lock }, deck))
    }
    fn read(path: &Path) -> Result<Deck> {
        let deck: Deck = match File::open(path) {
            Ok(file) => {
                if file.metadata()?.len() > MAX_DRAFT {
                    return Err("草稿超出大小限制，未修改原文件".into());
                }
                serde_json::from_reader(io::BufReader::new(file))?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Deck::default(),
            Err(e) => return Err(e.into()),
        };
        deck.validate()?;
        Ok(deck)
    }
    fn save(&self, deck: &Deck) -> Result<()> {
        deck.validate()?;
        let bytes = serde_json::to_vec(deck)?;
        if bytes.len() as u64 > MAX_DRAFT {
            return Err("草稿超出大小限制，未修改原文件".into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path)?;
        Ok(())
    }
}

struct Studio {
    rooms: rooms::Panel,
    draft: Draft,
    #[cfg(any(windows, target_os = "macos"))]
    team: Option<Box<team::Window>>,
    #[cfg(any(windows, target_os = "macos"))]
    handoff: transfer::Panel,
    #[cfg(any(windows, target_os = "macos"))]
    quick: crate::production::worker::trial::Panel,
    #[cfg(any(windows, target_os = "macos"))]
    notices: crate::notices::Panel,
    window_probe: crate::window_probe::Panel,
    sound_probe: crate::production::worker::audio_check::Panel,
    production: crate::production::Panel,
    #[cfg(any(windows, target_os = "macos"))]
    calibration: crate::history::calibration::Panel,
    #[cfg(any(windows, target_os = "macos"))]
    archive: crate::history::Archive,
    editor: Editor,
    actor: String,
    loading: Option<mpsc::Receiver<std::result::Result<Asset, String>>>,
    message: String,
    closing: bool,
    keep_consent: bool,
    keep_error: Option<&'static str>,
    discard: bool,
}
const BUILTINS: [(&str, &str); 4] = [
    ("orange-duck", "小橘 · 2D"),
    ("copper-fox", "赤栗 · 3D"),
    ("studio-fox", "榛果 · 3D"),
    ("seed-san", "Seed-san · VRM"),
];

impl Studio {
    #[cfg(test)]
    fn new(root: &Path) -> Result<Self> {
        Self::in_room(root, 1)
    }
    fn in_room(root: &Path, id: i64) -> Result<Self> {
        let (rooms, folder) = rooms::Panel::open(root, id)?;
        for file in ["draft.lock", "draft.json", "presenter.json"] {
            crate::profile::exists(&folder.join(file), false).map_err(|e| e.to_string())?;
        }
        let (draft, deck) = Draft::open(&folder)?;
        let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(root))).independent();
        let mut production = crate::production::Panel::new(&mut editor)?;
        production.bind_room(id, &folder);
        Ok(Self {
            rooms,
            draft,
            #[cfg(any(windows, target_os = "macos"))]
            team: None,
            #[cfg(any(windows, target_os = "macos"))]
            handoff: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            quick: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            notices: Default::default(),
            window_probe: Default::default(),
            sound_probe: Default::default(),
            production,
            #[cfg(any(windows, target_os = "macos"))]
            calibration: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            archive: crate::history::Archive::new(root, id),
            editor,
            actor: String::from("未选角色"),
            loading: None,
            message: String::new(),
            closing: false,
            keep_consent: false,
            keep_error: None,
            discard: false,
        })
    }
    fn actor_picker(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Ok(asset)) => {
                    self.actor = match &asset {
                        Asset::Builtin { id } => BUILTINS
                            .iter()
                            .find(|(key, _)| key == id)
                            .map_or("内置角色", |(_, name)| *name),
                        _ => "本地角色包",
                    }
                    .into();
                    self.editor.select_actor(&asset, &self.actor);
                    self.loading = None;
                }
                Ok(Err(e)) => {
                    self.message = e;
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.message = "读取角色中断".into();
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.label("正在验证本地角色包…");
                    return;
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("预览角色");
            egui::ComboBox::from_id_salt("actor")
                .selected_text(&self.actor)
                .show_ui(ui, |ui| {
                    for (id, name) in BUILTINS {
                        if ui.selectable_label(self.actor == name, name).clicked() {
                            self.editor
                                .select_actor(&Asset::Builtin { id: id.into() }, name);
                            self.actor = name.into();
                            self.message.clear();
                        }
                    }
                });
            #[cfg(any(windows, target_os = "macos"))]
            if let Some(digest) = self
                .editor
                .scene_actor_digest()
                .or_else(|| self.production.preferred_actor())
                && self
                    .editor
                    .programme_host()
                    .and_then(|a| a.content_digest().ok())
                    != Some(digest)
                && ui.button("匹配场景角色").clicked()
            {
                let digest = digest.to_owned();
                let root = self.rooms.root.clone();
                let ctx = ui.ctx().clone();
                let (tx, rx) = mpsc::channel();
                self.message.clear();
                self.loading = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(team::matched(&root, &digest));
                    ctx.request_repaint();
                });
            }
            if ui.button("选择本地角色包目录").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.message.clear();
                let (tx, rx) = mpsc::channel();
                self.loading = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = Pack::from_directory(&path)
                        .map(|pack| Asset::Directory {
                            path,
                            digest: pack.digest(),
                        })
                        .map_err(|e| e.to_string());
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
            }
            ui.weak("选择后再添加或替换图层。导出时只保留角色版本。");
        });
        if !self.message.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.message);
        }
    }

    fn can_switch(&self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if self.team.is_some()
            || self.handoff.visible()
            || self.quick.visible()
            || self.notices.visible()
        {
            return false;
        }
        !self.closing
            && !self.production.busy()
            && !self.editor.pending()
            && !self.production.unsaved_host()
            && !self.production.unsaved_playlist()
            && !self.production.unsaved_cards()
            && self.loading.is_none()
    }
    fn switch_room(&mut self, id: i64) -> Result<()> {
        if !self.can_switch() {
            return Err("请先结束输出并处理未保存内容".into());
        }
        // Acquire the next lock and validate its data before releasing the old room.
        let mut next = Self::in_room(&self.rooms.root, id)?;
        // These synthetic diagnostics belong to the window, not a room.
        std::mem::swap(&mut next.window_probe, &mut self.window_probe);
        std::mem::swap(&mut next.sound_probe, &mut self.sound_probe);
        *self = next;
        Ok(())
    }
    fn draw(&mut self, ctx: &egui::Context) {
        self.draw_with_capture_notice(ctx, cfg!(target_os = "macos"));
    }
    fn draw_with_capture_notice(&mut self, ctx: &egui::Context, show_notice: bool) {
        self.production
            .find_background(&self.rooms.root, ctx, &mut self.editor);
        if self.production.background_exit().1 {
            self.discard = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        egui::TopBottomPanel::top("heading").show(ctx,|ui|{
            ui.add_space(7.);
            ui.horizontal_wrapped(|ui|{
                ui.label(egui::RichText::new("ORANGE").color(egui::Color32::from_rgb(255,157,82)).strong().size(18.));
                ui.heading("场景制作");
                #[cfg(any(windows,target_os="macos"))]
                if ui.add_enabled(!self.closing,egui::Button::new("本机试录 10 秒")).clicked(){ self.quick.open(); }
                self.rooms.toolbar(ui);
                #[cfg(any(windows,target_os="macos"))]
                if ui.add_enabled(self.team.is_none() && !self.closing,egui::Button::new("团队工作台")).clicked(){
                    self.team=Some(Box::default());
                }
                #[cfg(any(windows,target_os="macos"))]
                if ui.add_enabled(!self.handoff.visible() && !self.closing,egui::Button::new("房间移交")).clicked(){
                    self.handoff.open();
                }
                #[cfg(any(windows,target_os="macos"))]
                self.notices.button(ui);
                #[cfg(any(windows,target_os="macos"))]
                if ui.button("资料管理").on_hover_text("在独立窗口备份、校验或还原本机资料").clicked()
                    && let Err(e)=crate::profile::manager::launch(){self.message=format!("无法打开资料管理。{e}");}
                ui.weak("独立草稿 · 自动保存到本机");
            });
            if show_notice {
                ui.label("Mac 场景制作 · 选择采集来源时才请求系统授权。关闭或移交场景后请在使用的电脑上重新绑定。");
            }
            self.actor_picker(ui);
            ui.horizontal_wrapped(|ui|{
                self.production.toolbar(ui);
                #[cfg(any(windows,target_os="macos"))]
                self.archive.toolbar(ui);
                self.editor.sound_toolbar(ui);
                self.window_probe.show(ui);
                self.sound_probe.show(ui);
            });
            ui.add_space(5.);
        });
        #[cfg(any(windows, target_os = "macos"))]
        let allow_take = !self.closing
            && !self.archive.visible()
            && !self.rooms.visible()
            && self.team.is_none()
            && !self.handoff.visible()
            && !self.quick.visible()
            && !self.notices.visible();
        #[cfg(not(any(windows, target_os = "macos")))]
        let allow_take = !self.closing;
        let docked = self.production.dock(ctx, &mut self.editor, allow_take);
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("studio", self.rooms.id, docked))
                .show(ui, |ui| {
                    if !docked {
                        self.production.show(ui, &mut self.editor, allow_take);
                    }
                    self.editor.edit(ui, |deck| self.draft.save(deck));
                    #[cfg(any(windows, target_os = "macos"))]
                    ui.collapsing("检测 MP4 音画同步", |ui| self.calibration.tools(ui));
                });
        });
        #[cfg(any(windows, target_os = "macos"))]
        self.archive.show(ctx, self.production.busy());
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(review) = self.archive.take_review() {
            self.production.review_script(review);
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.quick.show(ctx);
            self.notices.show(ctx);
            self.team_window(ctx);
            let mut panel = std::mem::take(&mut self.handoff);
            panel.show(ctx, Some(self));
            self.handoff = panel;
            if self.handoff.busy() && ctx.input(|i| i.viewport().close_requested()) {
                return;
            }
            if self.team.as_ref().is_some_and(|t| t.busy())
                && ctx.input(|i| i.viewport().close_requested())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                return;
            }
        }
        if !self.closing
            && let Some(id) = self.rooms.show(ctx, self.can_switch())
        {
            if let Err(e) = self.switch_room(id) {
                self.rooms.error(&e.to_string());
            } else {
                ctx.data_mut(|d| d.clear());
                ctx.request_repaint();
                return;
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.rooms.take_examples() && !self.handoff.visible() && !self.closing {
            self.handoff.open();
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.discard
            && (self.editor.pending()
                || self.production.unsaved_host()
                || self.production.unsaved_playlist()
                || self.production.unsaved_cards()
                || self.loading.is_some()
                || self.production.busy())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.closing {
                self.keep_consent = false;
                self.keep_error = None;
            }
            self.closing = true;
        }
        if self.closing {
            egui::Modal::new("leave".into()).show(ctx, |ui| {
                ui.heading("关闭场景制作？");
                let (pending,done,note)=self.production.background_exit();
                if pending || done{
                    ui.spinner();
                    ui.label("正在确认后台继续播出…");
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                if self.production.busy() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "选择结束本场将停止录像和所有推流，等待录像收尾。",
                    );
                }
                if self.production.unsaved_cards(){
                    ui.colored_label(ui.visuals().warn_fg_color,"信息卡编排尚未保存，请返回「本机场景 → 信息卡编排」保存。");
                }
                if self.production.unsaved_playlist(){
                    ui.colored_label(ui.visuals().warn_fg_color,"轮播设置尚未保存到本房间。可返回「本机场景 → 场景轮播」保存。");
                }
                if self.editor.pending()
                    || self.production.unsaved_host()
                    || self.production.unsaved_playlist()
                || self.production.unsaved_cards()
                    || self.loading.is_some()
                {
                    ui.label(
                        "仍有未保存的修改、混音试录或正在处理的文件。退出后未保存的内容将丢失。",
                    );
                } else if !self.production.busy() {
                    ui.label("处理已完成，可以退出。");
                }
                ui.horizontal(|ui| {
                    if ui.button("返回编辑").clicked() {
                        self.closing = false;
                    }
                    if ui.button(if self.production.busy(){"结束本场并退出"}else{"确认退出"}).clicked() {
                        self.discard = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                if self.production.may_keep(){
                    ui.separator();
                    ui.label("后台继续会保留已启用的摄像头、窗口、屏幕、麦克风和系统声音采集，录像、推流、已确认的自动切场、场景轮播和定时结束继续执行。轮播准备下一项时可能提前接入该项的采集设备。未确认的预载会释放，信息卡和卡组将撤下，评论连接和监听会断开。请用原用户重新打开本房间接管或下播。");
                    ui.checkbox(&mut self.keep_consent,"我确认关闭窗口后继续采集和输出");
                    if ui.add_enabled(self.keep_consent,egui::Button::new("后台继续并关闭窗口")).clicked(){
                        self.keep_consent=false;
                        self.keep_error=self.production.keep_running(ctx).err();
                        ctx.request_repaint();
                    }
                    if let Some(message)=self.keep_error.or(note){
                        ui.colored_label(ui.visuals().warn_fg_color,message);
                    }
                }
            });
        }
    }
}
impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
}
struct OpenError(String);
impl eframe::App for OpenError {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("无法打开独立场景草稿");
            ui.label(&self.0);
            ui.weak("原草稿未被替换。请确认其他编辑窗口已经退出，或备份并检查草稿文件后重新打开。");
            #[cfg(any(windows,target_os="macos"))]
            {
                ui.label("若已授权后台继续，采集、录像和推流可能仍在运行。可到「资料管理 → 管理后台播出」紧急遮挡或结束本场。");
                if ui.button("打开资料管理").clicked() && crate::profile::manager::launch().is_err(){
                    self.0="无法打开资料管理，请单独启动程序并使用 --profile-manager 参数。".into();
                }
            }
            if ui.button("关闭").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}
pub fn open() -> eframe::Result {
    let options = eframe::NativeOptions {
        #[cfg(any(windows, target_os = "macos"))]
        renderer: crate::renderer(),
        viewport: egui::ViewportBuilder::default()
            .with_title("Orange Streaming · 场景制作")
            .with_inner_size([1120., 740.])
            .with_min_inner_size([720., 530.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orange Streaming · 场景制作",
        options,
        Box::new(|cc| {
            crate::install_fonts(&cc.egui_ctx);
            let ctx = &cc.egui_ctx;
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::from_rgb(20, 26, 37);
            visuals.override_text_color = Some(egui::Color32::from_rgb(228, 235, 245));
            visuals.selection.bg_fill = egui::Color32::from_rgb(26, 94, 113);
            visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(49, 61, 79);
            visuals.widgets.inactive.weak_bg_fill = visuals.widgets.inactive.bg_fill;
            ctx.set_theme(egui::Theme::Dark);
            ctx.set_visuals_of(egui::Theme::Dark, visuals);
            ctx.style_mut_of(egui::Theme::Dark, |s| {
                s.spacing.item_spacing = egui::vec2(8., 7.);
                s.spacing.button_padding = egui::vec2(6., 3.);
                s.spacing.interact_size.y = 24.;
                s.spacing.window_margin = egui::Margin::same(12);
            });
            match profile().and_then(|root| Studio::in_room(&root, rooms::requested()?)) {
                Ok(mut studio) => {
                    if std::env::args_os().any(|a| a == "--mix-demo") {
                        studio.editor.demo_audio();
                    }
                    Ok(Box::new(studio))
                }
                Err(e) => Ok(Box::new(OpenError(e.to_string()))),
            }
        }),
    )
}
