//! Separate local utility. Only a transfer takes an exclusive profile lock.
//! The optional emergency controls hold a shared guard just while querying a
//! running worker or verifying shutdown. They never open a draft or start media.
use super::{
    exists,
    restore::{self, Outcome, Repair, Verified},
};
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

pub(crate) fn launch() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut child = crate::child_window(exe, "--profile-manager").spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

enum Task {
    Backup(PathBuf),
    Verify(PathBuf),
    Restore(Box<Verified>, bool),
    Repair(Repair),
}
enum Finished {
    Checked(Box<Verified>, bool),
    Applied(Outcome),
}
impl Task {
    fn label(&self) -> &'static str {
        match self {
            Self::Backup(_) => "正在备份并校验",
            Self::Verify(_) => "正在校验备份",
            Self::Restore(..) => "正在复核并还原",
            Self::Repair(_) => "正在处理上次的原件",
        }
    }
    fn perform(self, root: &Path) -> orange_sessions::Result<Finished> {
        let mut finished = match self {
            Self::Backup(parent) => {
                let folder = restore::unique(&parent, "Backup")?;
                super::run("--backup-profile", root, &folder)?;
                let checked = Verified::read(folder.clone()).map_err(|e| {
                    format!(
                        "已保存到 {}，但复核未通过，请保留原资料。{e}",
                        folder.display()
                    )
                })?;
                Finished::Checked(Box::new(checked), true)
            }
            Self::Verify(folder) => Finished::Checked(Box::new(Verified::read(folder)?), false),
            Self::Restore(backup, had_profile) => {
                Finished::Applied(restore::apply(root, &backup, had_profile)?)
            }
            Self::Repair(choice) => Finished::Applied(restore::repair(root, choice)?),
        };
        if let Finished::Checked(backup, _) = &mut finished {
            backup.available = root.parent().and_then(orange_sessions::storage::available);
        }
        Ok(finished)
    }
}
struct Job {
    label: &'static str,
    started: Instant,
    response: mpsc::Receiver<Result<Finished, String>>,
}
struct Manager {
    background: Option<crate::production::worker::rescue::Panel>,
    root: PathBuf,
    job: Option<Job>,
    backup: Option<Box<Verified>>,
    confirm: Option<bool>,
    trusted: bool,
    notice: String,
    error: String,
    saved: Option<PathBuf>,
    pending: Option<Repair>,
}
impl Manager {
    fn new(root: PathBuf) -> Self {
        let mut app = Self {
            background: None,
            root,
            job: None,
            backup: None,
            confirm: None,
            trusted: false,
            notice: String::new(),
            error: String::new(),
            saved: None,
            pending: None,
        };
        app.refresh();
        app
    }
    fn refresh(&mut self) {
        self.confirm = None;
        self.trusted = false;
        match restore::pending(&self.root) {
            Ok(action) => self.pending = action,
            Err(e) => self.error = format!("请先检查用户资料目录和保护目录。{e}"),
        }
    }
    fn start(&mut self, ctx: &egui::Context, task: Task) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let label = task.label();
        let root = self.root.clone();
        let ctx = ctx.clone();
        self.confirm = None;
        self.trusted = false;
        self.error.clear();
        self.notice.clear();
        if !matches!(task, Task::Restore(..)) {
            self.backup = None;
        }
        let thread = std::thread::Builder::new()
            .name("profile-transfer".into())
            .spawn(move || {
                let _ = tx.send(task.perform(&root).map_err(|e| e.to_string()));
                ctx.request_repaint();
            });
        match thread {
            Ok(_) => {
                self.job = Some(Job {
                    label,
                    started: Instant::now(),
                    response: rx,
                })
            }
            Err(e) => self.error = format!("无法启动资料操作。{e}"),
        }
    }
    fn poll(&mut self) {
        let Some(job) = self.job.as_ref() else { return };
        let result = match job.response.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("资料处理线程退出，请重新检查目录".into()),
        };
        self.job = None;
        match result {
            Ok(Finished::Checked(backup, created)) => {
                self.notice = if created {
                    "备份已保存并通过校验"
                } else {
                    "校验通过"
                }
                .into();
                self.backup = Some(backup);
            }
            Ok(Finished::Applied(result)) => {
                self.backup = None;
                self.notice = match result {
                    Outcome::Preserved(path) => {
                        self.saved = Some(path);
                        "还原后的资料已就位，原件已单独保留。请重新打开工作台核对房间与场次。"
                    }
                    Outcome::Restored => "资料已还原，请重新打开工作台核对房间与场次。",
                    Outcome::RolledBack => "原资料已放回。请核对原件后再决定是否重新还原。",
                }
                .into();
            }
            Err(e) => {
                self.error = e;
            }
        }
        self.refresh();
    }
    fn draw(&mut self, ui: &mut egui::Ui) {
        if let Some(panel) = &mut self.background {
            if ui
                .add_enabled(!panel.busy(), egui::Button::new("返回资料管理"))
                .clicked()
            {
                self.background = None;
                self.refresh();
                return;
            }
            ui.separator();
            panel.draw(ui, &self.root);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("ORANGE")
                    .strong()
                    .color(egui::Color32::from_rgb(255, 157, 82))
                    .size(18.),
            );
            ui.heading("本机资料管理");
        });
        ui.weak(concat!("Orange Streaming · ", env!("CARGO_PKG_VERSION")));
        ui.add_space(5.);
        ui.label("创建备份或还原前，请先保存草稿、结束全部播出并关闭工作台和独立房间，保留此窗口。可以在工作台打开时单独校验已有备份。");
        ui.label("保留房间、场次、已导入素材及独立工作台草稿。外部录像、原始模型文件和团队数据库需另行备份。");
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "备份可能含私人资料和系统加密的凭据。只在本机原用户下还原可信备份，请勿上传或分享。",
        );
        ui.separator();
        location(ui, "本机资料", &self.root);
        if let Some(job) = &self.job {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.strong(format!(
                    "{} · {} 秒",
                    job.label,
                    job.started.elapsed().as_secs()
                ));
            });
            ui.label("请等待操作完成，不要退出程序或拔出磁盘。");
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return;
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if !self.notice.is_empty() {
            ui.strong(&self.notice);
        }
        if let Some(path) = &self.saved {
            location(ui, "保留的原件", path);
        }
        if let Some(choice) = self.pending {
            ui.separator();
            ui.heading("上次还原尚未完成");
            location(
                ui,
                "保护目录",
                &orange_sessions::profile::previous(&self.root),
            );
            let label = match choice {
                Repair::ReturnOriginal => {
                    ui.label("未找到当前资料目录。请核实保护目录中的原件，然后放回原位。");
                    "放回原件"
                }
                Repair::KeepBoth => {
                    ui.label("本机资料已就位。将保护目录改为独立原件目录，保留两份内容。");
                    "保留两份资料"
                }
            };
            if ui.button(label).clicked() {
                self.start(ui.ctx(), Task::Repair(choice));
            }
            if ui.button("刷新目录状态").clicked() {
                self.error.clear();
                self.refresh();
            }
            return;
        }
        ui.add_space(8.);
        if self.confirm.is_none() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("管理后台播出").clicked() {
                    self.background = Some(Default::default());
                    self.trusted = false;
                    ui.ctx().request_repaint();
                }
                ui.weak("独立房间无法打开时，也可在这里遮挡或结束已转入后台的场次。");
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("新建备份…").clicked()
                    && let Some(parent) = rfd::FileDialog::new()
                        .set_title("选择存放位置，将创建新的备份子目录")
                        .pick_folder()
                {
                    self.start(ui.ctx(), Task::Backup(parent));
                }
                if ui.button("选择备份并校验…").clicked()
                    && let Some(folder) = rfd::FileDialog::new()
                        .set_title("选择包含 orange-profile.json 的备份目录")
                        .pick_folder()
                {
                    self.start(ui.ctx(), Task::Verify(folder));
                }
            });
            ui.weak("请预留足够的可用空间。每次新建独立目录，不会替换已有备份。");
        }
        let Some(backup) = self.backup.clone() else {
            return;
        };
        ui.separator();
        location(ui, "上次通过校验的备份", &backup.folder);
        let data = backup.contents;
        let mib = |n: u64| n as f64 / 1048576.;
        ui.label(format!(
            "来源版本 {} · {} 个清单条目 · 内容 {:.2} MiB",
            backup.release,
            data.entries,
            mib(data.payload_bytes)
        ));
        ui.group(|ui| {
            ui.strong("还原内容预览");
            ui.label(format!(
                "本机房间 {} · 独立房间 {} · 已保存场景 {}",
                data.local_rooms, data.studio_rooms, data.saved_scenes
            ));
            ui.label(format!(
                "场次 {} · 录像分段记录 {} · 副本记录 {}",
                data.sessions, data.recording_entries, data.recording_copies
            ));
            ui.label(format!(
                "图片 {} · 音视频素材 {} · 角色包 {}",
                data.image_files, data.media_files, data.character_packs
            ));
            ui.label(format!(
                "主持人设置 {} · 视频规格 {}",
                data.presenter_sheets, data.video_profiles
            ));
            ui.label(format!(
                "场景轮播 {} 份 · {} 项",
                data.playlists, data.playlist_entries
            ));
            if data.card_decks > 0 {
                ui.label(format!(
                    "信息卡组 {} 份 · {} 张，包含文字原文",
                    data.card_decks, data.prepared_cards
                ));
            }
            if data.stale_playlists > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{} 份轮播与场景或卡组版本不匹配，恢复后请先核对引用。",
                        data.stale_playlists
                    ),
                );
            }
            match backup.available {
                Some(free) if free < data.payload_bytes => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("校验时资料盘仅余 {:.2} MiB，请先释放空间。", mib(free)),
                    );
                }
                Some(free) => {
                    ui.weak(format!(
                        "校验时资料盘可用 {:.2} MiB。还原还需文件系统开销，未预占空间。",
                        mib(free)
                    ));
                }
                None => {
                    ui.weak("未能读取资料盘可用空间，请确认能再保存一份备份内容。");
                }
            }
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "录像记录只保留索引，录像文件请单独保管。独立工作台保存的推流目标不会还原。",
            );
            if ui.button("复制备份摘要").clicked()
                && let Ok(report) = super::report(&backup)
            {
                ui.ctx().copy_text(report);
                self.notice = "已复制备份版本和数量，不含路径、名称或推流码。".into();
            }
        });
        if backup.release != env!("CARGO_PKG_VERSION") {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "备份版本与当前程序不同，请核对升级和回退说明。旧版本可能无法打开新资料。",
            );
        }
        ui.collapsing("清单 SHA-256", |ui| {
            ui.monospace(&backup.identity);
        });
        if let Some(had_profile) = self.confirm {
            ui.separator();
            ui.strong("确认还原到本机资料目录");
            ui.label(if had_profile {
                "当前资料会整体改名保留在同级目录，备份作为新的工作资料。两个版本的内容不会合并。"
            } else {
                "当前没有本机资料，将从备份创建新的工作资料。"
            });
            ui.label("将重新校验所选备份和暂存内容。校验只能发现内容变化，不能证明来源可信。");
            ui.checkbox(
                &mut self.trusted,
                "我确认备份可信、属于本机原用户，并已关闭所有播出和工作台",
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.trusted, egui::Button::new("确认还原"))
                    .clicked()
                {
                    self.start(ui.ctx(), Task::Restore(backup, had_profile));
                }
                if ui.button("取消").clicked() {
                    self.confirm = None;
                    self.trusted = false;
                }
            });
        } else if ui.button("还原这份备份…").clicked() {
            self.error.clear();
            self.trusted = false;
            match exists(&self.root, true) {
                Ok(found) => self.confirm = Some(found),
                Err(e) => self.error = e.to_string(),
            }
        }
    }
}
fn location(ui: &mut egui::Ui, label: &str, path: &Path) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(label);
        if ui.small_button("复制路径").clicked() {
            ui.ctx().copy_text(path.to_string_lossy().into_owned());
        }
    });
    ui.add(
        egui::Label::new(path.to_string_lossy())
            .wrap()
            .selectable(true),
    );
}
impl eframe::App for Manager {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        if (self.job.is_some() || self.background.as_ref().is_some_and(|p| p.busy()))
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.draw(ui));
        });
    }
}
pub(crate) fn open(root: PathBuf) -> eframe::Result {
    eframe::run_native(
        "Orange Streaming · 资料管理",
        eframe::NativeOptions {
            renderer: crate::renderer(),
            viewport: egui::ViewportBuilder::default()
                .with_title("Orange Streaming · 资料管理")
                .with_inner_size([690., 590.])
                .with_min_inner_size([420., 360.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            crate::install_fonts(&cc.egui_ctx);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = egui::vec2(8., 9.);
                s.spacing.button_padding = egui::vec2(10., 6.);
            });
            Ok(Box::new(Manager::new(root)))
        }),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    fn settle(app: &mut Manager) {
        let started = Instant::now();
        while app.job.is_some() {
            assert!(started.elapsed() < Duration::from_secs(15));
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn draw(
        app: &mut Manager,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(860., 1100.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.draw(ui));
            },
        )
        .shapes
        .into_iter()
        .filter_map(|item| match item.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
            }
            _ => None,
        })
        .collect()
    }
    fn click(app: &mut Manager, ctx: &egui::Context, label: &str) {
        draw(app, ctx, vec![]);
        let labels = draw(app, ctx, vec![]);
        let pos = labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("missing control {label}"))
            .1;
        for pressed in [true, false] {
            draw(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }
    pub(crate) fn emergency_controls(root: &Path, session: &str, token: &str, external: bool) {
        let ctx = egui::Context::default();
        let mut app = Manager::new(root.to_owned());
        let wait_for = |app: &mut Manager, expected: &str| {
            let until = Instant::now() + Duration::from_secs(12);
            loop {
                let texts = draw(app, &ctx, vec![])
                    .into_iter()
                    .map(|(s, _)| s)
                    .collect::<Vec<_>>();
                assert!(!texts.iter().any(|s| s.contains(token)
                    || s.contains("studio-check")
                    || s.contains("127.0.0.1")
                    || s.contains("房间 #2 · 场次")));
                if texts.iter().any(|s| s.contains(expected)) {
                    return;
                }
                assert!(Instant::now() < until, "missing {expected} in {texts:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let label = format!("房间 #1 · 场次 {}", &session[..8]);
        click(&mut app, &ctx, "管理后台播出");
        wait_for(&mut app, &label);
        if external {
            wait_for(&mut app, "等待外部 RTMP");
            assert!(
                !draw(&mut app, &ctx, vec![])
                    .iter()
                    .any(|(label, _)| label == "紧急遮挡并静音")
            );
        } else {
            wait_for(&mut app, "发送 2/2");
        }
        click(&mut app, &ctx, "结束本场…");
        click(&mut app, &ctx, "取消下播");
        click(&mut app, &ctx, "返回资料管理");
        assert!(app.background.is_none());
        click(&mut app, &ctx, "管理后台播出");
        wait_for(&mut app, &label);
        if !external {
            click(&mut app, &ctx, "紧急遮挡并静音");
            wait_for(&mut app, "已切到静音备用");
            wait_for(&mut app, "静音备用中");
            std::thread::sleep(Duration::from_millis(1050));
        }
        click(&mut app, &ctx, "结束本场…");
        click(&mut app, &ctx, "确认结束本场");
        wait_for(&mut app, "已结束本场");
        wait_for(&mut app, "未检测到可连接的后台场次");
        click(&mut app, &ctx, "返回资料管理");
        assert!(app.background.is_none());
    }
    #[test]
    fn utility_confirms_trust_before_switch_and_keeps_original() -> orange_sessions::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("Orange Streaming");
        let studio = root.join("SceneStudio");
        fs::create_dir_all(&studio)?;
        let draft = studio.join("draft.json");
        let initial = serde_json::to_vec(&orange_program::scene::Deck::default())?;
        fs::write(&draft, &initial)?;
        let ctx = egui::Context::default();
        let mut app = Manager::new(root.clone());
        let lock = orange_sessions::profile::access(&root, false)?;
        app.start(&ctx, Task::Backup(tmp.path().into()));
        settle(&mut app);
        assert!(!app.error.is_empty() && app.backup.is_none());
        drop(lock);
        app.start(&ctx, Task::Backup(tmp.path().into()));
        settle(&mut app);
        assert!(app.error.is_empty(), "{}", app.error);
        let backup = app.backup.as_ref().unwrap().folder.clone();
        click(&mut app, &ctx, "复制备份摘要");
        assert!(app.notice.contains("已复制备份版本"));
        assert_eq!(app.backup.as_ref().unwrap().contents.studio_rooms, 1);
        assert!(app.confirm.is_none() && !app.trusted);
        fs::write(&draft, b"damaged draft")?;
        app.start(&ctx, Task::Verify(backup.clone()));
        settle(&mut app);
        click(&mut app, &ctx, "还原这份备份…");
        assert_eq!(app.confirm, Some(true));
        click(&mut app, &ctx, "确认还原");
        assert!(app.job.is_none() && !app.trusted);
        assert_eq!(fs::read(&draft)?, b"damaged draft");
        click(&mut app, &ctx, "取消");
        assert!(app.confirm.is_none() && !app.trusted);
        click(&mut app, &ctx, "还原这份备份…");
        click(
            &mut app,
            &ctx,
            "我确认备份可信、属于本机原用户，并已关闭所有播出和工作台",
        );
        assert!(app.trusted);
        click(&mut app, &ctx, "确认还原");
        assert!(app.job.is_some());
        settle(&mut app);
        assert!(app.error.is_empty(), "{}", app.error);
        let original = app.saved.unwrap();
        assert_eq!(
            fs::read(original.join("SceneStudio/draft.json"))?,
            b"damaged draft"
        );
        assert_eq!(fs::read(draft)?, initial);
        assert_eq!(fs::read(backup.join("SceneStudio/draft.json"))?, initial);
        Ok(())
    }
}
