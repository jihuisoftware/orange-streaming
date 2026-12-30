mod timing;
use eframe::egui;
use orange_program::recording::{
    Container,
    recovery::{Inspection, flv_to_mp4, inspect_cancellable, save_copy},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

struct Summary {
    session: Option<(super::Library, i64, String)>,
    source: PathBuf,
    info: Inspection,
    copy: Option<PathBuf>,
    message: Option<String>,
    registered: Option<String>,
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) registered: Option<String>,
    pub(super) batch: timing::Batch,
    cancel_scan: Option<Arc<AtomicBool>>,
    pending: Option<mpsc::Receiver<std::io::Result<Summary>>>,
    last: Option<std::io::Result<Summary>>,
}
impl Panel {
    pub(super) fn run(
        &mut self,
        ctx: egui::Context,
        source: PathBuf,
        folder: Option<PathBuf>,
        session: Option<(super::Library, i64, String)>,
    ) {
        self.start(ctx, source, folder, session, false);
    }
    pub(super) fn start(
        &mut self,
        ctx: egui::Context,
        source: PathBuf,
        folder: Option<PathBuf>,
        session: Option<(super::Library, i64, String)>,
        convert: bool,
    ) {
        self.cancel();
        let cancel = Arc::new(AtomicBool::new(false));
        if folder.is_none() {
            self.cancel_scan = Some(cancel.clone());
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.last = None;
        std::thread::spawn(move || {
            let result = (|| {
                if let Some(dir) = folder {
                    let copy = if convert {
                        flv_to_mp4(&source, &dir)?
                    } else {
                        save_copy(&source, &dir)?
                    };
                    let mut registered = None;
                    let message = session.and_then(|(library, room, id)| {
                        library
                            .root()
                            .and_then(|root| {
                                orange_sessions::register_copy(&root, room, &id, &source, &copy)?;
                                registered = Some(id);
                                Ok(())
                            })
                            .err()
                            .map(|_| "副本已保存，但未能关联到场次，请复制保存路径。".into())
                    });
                    Ok(Summary {
                        session: None,
                        source,
                        info: copy.source,
                        copy: Some(copy.path),
                        message,
                        registered,
                    })
                } else {
                    let info = inspect_cancellable(&source, || cancel.load(Ordering::Relaxed))?;
                    Ok(Summary {
                        session,
                        source,
                        info,
                        copy: None,
                        message: None,
                        registered: None,
                    })
                }
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub(super) fn cancel(&mut self) {
        if let Some(cancel) = self.cancel_scan.take() {
            cancel.store(true, Ordering::Relaxed);
            self.pending = None;
        }
    }

    pub fn tools(&mut self, ui: &mut egui::Ui, review: &mut super::review::Panel) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.registered = result.as_ref().ok().and_then(|out| out.registered.clone());
                    self.last = Some(result);
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.last = Some(Err(std::io::Error::other("录像检查任务中断")));
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending.is_none() {
            self.cancel_scan = None;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.pending.is_none() && !self.batch.running(),
                    egui::Button::new("选择录像文件检查"),
                )
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Orange Streaming 录像", &["mp4", "flv"])
                    .pick_file()
            {
                self.run(ui.ctx().clone(), path, None, None);
            }
            if self.pending.is_some() {
                ui.spinner();
                ui.label("正在处理录像，请保留原文件…");
                if self.cancel_scan.is_some() && ui.small_button("取消检查").clicked() {
                    self.cancel();
                }
            }
        });
        let mut recover = None;
        let mut convert = None;
        if let Some(result) = &self.last {
            match result {
                Err(e) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("无法处理录像，请确认文件已停止写入且目录可用。{e}"),
                    );
                }
                Ok(out) => {
                    ui.group(|ui| {
                        let info = &out.info;
                        ui.label(format!("原文件 · {}", out.source.display()));
                        ui.strong(format!(
                            "可识别 {} 帧视频 · {} 个音频包 · 不完整尾部 {} 字节",
                            info.frames,
                            info.audio_packets,
                            info.discarded()
                        ));
                        if info.container == Container::Mp4 && !info.indexed {
                            ui.label("缺少完整的 MP4 索引，保存副本时将重新生成。");
                        }
                        if info.legacy_aac_timing{
                            if out.copy.is_some(){
                                ui.label("副本已补充 AAC 时间信息。原文件保留，请回放核对音画。");
                            }else{
                                ui.label("旧版 MP4 未明确标记 AAC 起点，部分播放器可能提前播放声音。可另存副本补充时间信息，保留原文件。");
                            }
                        }
                        timing::detail(ui, review, &out.source, info);
                        ui.weak("检查无法修复已损坏的画面或补回未写入的数据。请回放核对音画。");
                        if let Some(copy) = &out.copy {
                            ui.label(format!("录像副本 · {}", copy.display()));
                            review.control(ui, copy);
                            if ui.button("复制副本路径").clicked() {
                                ui.ctx().copy_text(copy.to_string_lossy().into_owned());
                            }
                            if let Some(message) = &out.message {
                                ui.label(message);
                            }
                        } else if ui.button("选择目录并另存副本").clicked() {
                            recover = Some((out.source.clone(), out.session.clone()));
                        }
                        if info.container == Container::Mp4 && info.indexed && out.copy.is_none() {
                            review.control(ui, &out.source);
                        }
                        let flv = out.copy.as_ref().unwrap_or(&out.source);
                        if info.container == Container::Flv
                            && flv
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("flv"))
                            && ui.button("转存 MP4 回放副本").clicked()
                        {
                            convert = Some((flv.clone(), out.session.clone()));
                        }
                    });
                }
            }
        }
        if let Some((source, session)) = convert
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
        {
            self.start(ui.ctx().clone(), source, Some(dir), session, true);
        }
        if let Some((source, session)) = recover
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
        {
            self.run(ui.ctx().clone(), source, Some(dir), session);
        }
    }
    pub(super) fn inspect_session(
        &mut self,
        ui: &mut egui::Ui,
        parts: &[orange_sessions::RecordingFile],
    ) {
        self.batch.controls(ui, parts, self.pending.is_none());
    }
    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        path: &str,
        library: &super::Library,
        room: i64,
        id: &str,
        ended: bool,
    ) {
        let source = Path::new(path);
        ui.add_enabled_ui(
            self.pending.is_none() && !self.batch.running() && ended,
            |ui| {
                if source
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("flv"))
                && ui
                    .small_button("转存 MP4 回放副本")
                    .on_hover_text(
                        "另存完整 FLV 中的 H.264 和 AAC，不重新编码。中断的录像请先另存恢复副本。",
                    )
                    .clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.start(
                    ui.ctx().clone(),
                    source.into(),
                    Some(dir),
                    Some((library.clone(), room, id.to_owned())),
                    true,
                );
            }
                if ui.small_button("检查结构与时间戳").clicked() {
                    self.run(
                        ui.ctx().clone(),
                        source.into(),
                        None,
                        Some((library.clone(), room, id.to_owned())),
                    );
                }
                if ui
                    .small_button("另存恢复副本")
                    .on_hover_text("只复制完整的音视频片段，原文件保持不变。")
                    .clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    self.run(
                        ui.ctx().clone(),
                        source.into(),
                        Some(folder),
                        Some((library.clone(), room, id.to_owned())),
                    );
                }
            },
        );
    }
}
