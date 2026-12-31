use eframe::egui;
use orange_sessions::{Record, Summary};
use std::sync::mpsc;
pub(crate) mod calibration;
pub(crate) mod instant;
pub(crate) mod marks;
pub(crate) mod png;
mod recovery;
mod replays;
pub(crate) mod review;
#[cfg(test)]
pub(crate) mod tests;
mod timeline;
mod trial;
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
enum Library {
    #[default]
    Rooms,
    Studio(PathBuf),
}
impl Library {
    fn root(&self) -> orange_sessions::Result<PathBuf> {
        match self {
            Self::Rooms => orange_sessions::user_data(),
            Self::Studio(dir) => Ok(dir.clone()),
        }
    }
    fn studio(&self) -> bool {
        matches!(self, Self::Studio(_))
    }
    fn write_report(&self, room: i64, id: &str, path: &Path) -> orange_sessions::Result<()> {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
        {
            return Err("请选择 .jsonl 诊断文件".into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("缺少导出目录")?)?;
        {
            use std::io::Write;
            let mut writer = std::io::BufWriter::new(tmp.as_file_mut());
            orange_sessions::export(&self.root()?, room, id, &mut writer)?;
            writer.flush()?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)
            .map_err(|e| match e.error.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    std::io::Error::new(std::io::ErrorKind::AlreadyExists, "请使用新的诊断文件名")
                }
                _ => e.error,
            })?;
        Ok(())
    }
}
pub fn summary(o: &orange_program::viewing::Observation) -> String {
    let member = o
        .member
        .map(|id| format!("成员 #{id}"))
        .unwrap_or_else(|| "本机运营".into());
    format!(
        "{} UTC · {} · {} #{} · {} · {}",
        o.at_utc,
        member,
        o.check.destination,
        o.check.connection,
        o.check.receiver.label(),
        o.check.result()
    )
}

pub(crate) struct Archive {
    room: i64,
    history: History,
    visible: bool,
    active: bool,
}
impl Archive {
    pub(crate) fn new(root: &Path, room: i64) -> Self {
        Self {
            room,
            history: History {
                library: Library::Studio(root.to_owned()),
                ..Default::default()
            },
            visible: false,
            active: false,
        }
    }
    pub(crate) fn take_review(&mut self) -> Option<crate::programme::reuse::Review> {
        let picked = self.history.reuse.take()?;
        self.visible = false;
        self.history.stop_playback();
        Some(picked)
    }
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        if ui.toggle_value(&mut self.visible, "场次与录像").clicked() && self.visible {
            self.history.refresh(ui.ctx(), self.room);
        }
    }
    pub(crate) fn show(&mut self, ctx: &egui::Context, active: bool) {
        if self.active && !active && self.visible {
            self.history.refresh(ctx, self.room);
        }
        self.active = active;
        if self.visible {
            let shown = egui::Window::new("场次与录像")
                .id(egui::Id::new("studio-history"))
                .open(&mut self.visible)
                .default_size([690., 510.])
                .min_width(350.)
                .vscroll(true)
                .show(ctx, |ui| self.history.show(ui, self.room));
            if self.visible && shown.is_some_and(|s| s.inner.is_some()) {
                self.history.playback(ctx, active);
                return;
            }
        }
        self.history.stop_playback();
    }
}

#[derive(Default)]
pub struct History {
    pub(crate) reuse: Option<crate::programme::reuse::Review>,
    library: Library,
    search: String,
    recovery: recovery::Panel,
    replays: replays::Panel,
    marks: marks::Archive,
    instant: instant::Archive,
    replay_message: String,
    review: review::Panel,
    calibration: calibration::Panel,
    pub template: Option<(String, orange_program::rundown::Rundown, String)>,
    export_status: String,
    exporting: Option<mpsc::Receiver<orange_sessions::Result<std::path::PathBuf>>>,
    rows: Vec<Summary>,
    detail: Option<(String, Box<Record>)>,
    error: String,
    pending: Option<mpsc::Receiver<orange_sessions::Result<Loaded>>>,
}
enum Loaded {
    List(Vec<Summary>),
    Detail(String, Box<Record>, Option<i64>),
}
impl History {
    pub(crate) fn stop_playback(&mut self) {
        self.recovery.batch = Default::default();
        self.recovery.cancel();
        self.review = Default::default();
    }
    pub(crate) fn playback(&mut self, ctx: &egui::Context, active: bool) {
        self.review.window(
            ctx,
            !active && self.pending.is_none() && !self.rows.iter().any(|r| r.end.is_none()),
        );
    }
    fn export(&mut self, ctx: &egui::Context, room: i64, id: String, path: std::path::PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.exporting = Some(rx);
        self.export_status = "正在导出本场记录…".into();
        let ctx = ctx.clone();
        let library = self.library.clone();
        std::thread::spawn(move || {
            let r = library.write_report(room, &id, &path).map(|_| path);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }
    fn load(&mut self, ctx: &egui::Context, room: i64, id: Option<String>) {
        self.fetch(ctx, room, id, 0, None);
    }

    fn fetch(
        &mut self,
        ctx: &egui::Context,
        room: i64,
        id: Option<String>,
        page: u64,
        save: Option<orange_sessions::replay::Request>,
    ) {
        self.replays = Default::default();
        self.replay_message.clear();
        let (tx, rx) = mpsc::channel();
        self.stop_playback();
        self.pending = Some(rx);
        self.error.clear();
        self.detail = None;
        let library = self.library.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = library.root().and_then(|dir| match id {
                Some(id) => {
                    let sequence = if let Some(request) = save {
                        if request.key.session != id || request.key.room != room {
                            return Err("场次已经切换，请重新选择回答".into());
                        }
                        let receipt = orange_sessions::replay::save(&dir, &request)
                            .map_err(|_| "回看结果未确认，请刷新本场并核对最新记录")?;
                        Some(receipt.sequence)
                    } else {
                        None
                    };
                    orange_sessions::record_page(&dir, room, &id, page)
                        .map(|r| Loaded::Detail(id, Box::new(r), sequence))
                }
                None => orange_sessions::sessions(&dir, room).map(Loaded::List),
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn refresh(&mut self, ctx: &egui::Context, room: i64) {
        self.detail = None;
        self.rows.clear();
        self.load(ctx, room, None);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, room: i64) {
        if let Some(rx) = &self.exporting {
            match rx.try_recv() {
                Ok(result) => {
                    self.exporting = None;
                    self.export_status = match result {
                        Ok(path) => format!("已导出 {}", path.display()),
                        Err(e) => format!("导出失败 {e}"),
                    };
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.exporting = None;
                    self.export_status = "导出任务中断".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(Loaded::List(rows)) => {
                            self.rows = rows;
                            if self.library.studio()
                                && self.search.is_empty()
                                && let Some(row) = self.rows.first()
                            {
                                self.load(ui.ctx(), room, Some(row.id.clone()));
                            }
                        }
                        Ok(Loaded::Detail(id, r, sequence)) => {
                            self.detail = Some((id, r));
                            if let Some(n) = sequence {
                                self.replay_message = format!("回答回看记录 #{n} 已保存");
                            }
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.error = "场次读取任务中断".into();
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        ui.horizontal(|ui| {
            ui.heading("场次记录");
            if ui
                .add_enabled(self.pending.is_none(), egui::Button::new("刷新"))
                .clicked()
            {
                self.refresh(ui.ctx(), room);
            }
        });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if self.pending.is_some() {
            ui.spinner();
        }
        if !self.export_status.is_empty() {
            ui.label(&self.export_status);
        }
        if self.library.studio() {
            ui.weak("独立工作台最近 100 场 · 本机时间 · 不含原直播间记录");
        }
        self.recovery.tools(ui, &mut self.review);
        if let Some(id) = self.recovery.registered.take()
            && self.pending.is_none()
            && self
                .detail
                .as_ref()
                .is_some_and(|(active, _)| *active == id)
        {
            self.load(ui.ctx(), room, Some(id));
        }
        self.calibration.tools(ui);
        let mut pick = None;
        if !self.rows.is_empty() {
            ui.add(
                egui::TextEdit::singleline(&mut self.search).hint_text("搜索名称、日期或场次编号"),
            );
        }
        let query = self.search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("sessions")
            .max_height(142.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut found = false;
                for row in &self.rows {
                    if !row.title.to_lowercase().contains(&query)
                        && !row.start.contains(&query)
                        && !row.id.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    found = true;
                    let state = if row.end.is_none() {
                        "进行中"
                    } else {
                        label(&row.reason)
                    };
                    if ui
                        .selectable_label(
                            self.detail.as_ref().is_some_and(|(id, _)| *id == row.id),
                            format!(
                                "{}   {}   ·   {}   ·   {} 秒",
                                row.start,
                                row.title,
                                state,
                                row.duration_ms / 1000
                            ),
                        )
                        .clicked()
                        && self.pending.is_none()
                    {
                        pick = Some(row.id.clone());
                    }
                }
                if !found && !self.rows.is_empty() {
                    ui.label("没有匹配的场次");
                }
            });
        if self.rows.is_empty() && self.pending.is_none() && self.error.is_empty() {
            ui.label(if self.library.studio() {
                "尚无录制或推流记录。"
            } else {
                "这个房间还没有开播记录。"
            });
        }
        if let Some(id) = pick {
            self.load(ui.ctx(), room, Some(id));
        }
        let mut export_to = None;
        let mut replay_action = None;
        if let Some((id, r)) = &self.detail {
            ui.separator();
            if let Some(row) = self.rows.iter().find(|row| row.id == *id) {
                ui.heading(&row.title);
                ui.label(format!(
                    "{} 至 {} · {}",
                    row.start,
                    row.end.as_deref().unwrap_or("尚未结束"),
                    label(&row.reason)
                ));
            }
            ui.label(format!("场次 {id}"));
            ui.label(format!(
                "开播草稿版本 {}　节目源 {}",
                r.revision,
                label(&r.mode)
            ));
            if r.mode == "native"
                || (r.mode == "scene" && r.actor != "scene" && !r.actor.is_empty())
            {
                ui.label(format!("角色 {}", r.actor));
            }
            if !r.opening.is_empty() {
                ui.collapsing("本场开场词", |ui| {
                    ui.label(&r.opening);
                });
            }
            if r.mode == "native"
                || (r.mode == "scene"
                    && (!r.opening.trim().is_empty()
                        || !r.rundown.items.is_empty()
                        || !r.rundown.presenters.is_empty()
                        || !r.rundown.materials.cards.is_empty()))
            {
                let builtin = orange_avatar::Asset::Builtin {
                    id: r.actor.clone(),
                };
                let key = builtin.content_digest().unwrap_or(&r.actor);
                if let Some(host) = r.rundown.presenters.get(key) {
                    ui.collapsing("本场冻结的主持设置", |ui| {
                        if !host.persona.is_empty() {
                            ui.label(&host.persona);
                        }
                        if !host.background.is_empty() {
                            ui.label(&host.background);
                        }
                        let voice = if host.voice.id.is_empty() {
                            "执行端默认中文音色"
                        } else {
                            &host.voice.id
                        };
                        ui.label(format!(
                            "{} · 语速 {}% · 音高 {}%",
                            voice, host.voice.rate_percent, host.voice.pitch_percent
                        ));
                    });
                }
                if !r.rundown.materials.cards.is_empty() {
                    ui.collapsing(
                        format!("本场已审核资料 · {} 条", r.rundown.materials.cards.len()),
                        |ui| {
                            for card in &r.rundown.materials.cards {
                                ui.strong(format!("{}　{}", card.code, card.title));
                                ui.label(&card.facts);
                            }
                        },
                    );
                }
                ui.collapsing(
                    format!("冻结节目单 · {} 段", r.rundown.items.len()),
                    |ui| {
                        if !r.rundown.opening_gestures.is_empty() {
                            ui.strong("开场词形象动作");
                            crate::programme::gestures::summary(ui, &r.rundown.opening_gestures);
                        }
                        for (i, segment) in r.rundown.items.iter().enumerate() {
                            ui.strong(format!(
                                "{}　{}　{}",
                                i + 1,
                                segment.kind.label(),
                                segment.title
                            ));
                            ui.label(&segment.text);
                            crate::programme::gestures::summary(ui, &segment.gestures);
                        }
                    },
                );
                if (!r.opening.trim().is_empty() || !r.rundown.items.is_empty())
                    && ui.button("核对并复用本场台词和动作").clicked()
                {
                    let script =
                        orange_program::rundown::reuse::Script::capture(&r.opening, &r.rundown);
                    if script.valid_source() {
                        let start = self
                            .rows
                            .iter()
                            .find(|row| row.id == *id)
                            .map_or(id.as_str(), |row| row.start.as_str());
                        self.reuse = Some(crate::programme::reuse::Review::new(
                            format!("{start} · 版本 {}", r.revision),
                            script,
                        ));
                        ui.ctx().request_repaint();
                    } else {
                        self.error = "冻结的节目内容不完整，无法复用".into();
                    }
                }
                if r.mode == "native"
                    && !self.library.studio()
                    && ui
                        .button("用本场节目新建房间")
                        .on_hover_text("复制角色、开场词与冻结节目单，目的地留空。")
                        .clicked()
                {
                    self.template = Some((r.opening.clone(), r.rundown.clone(), r.actor.clone()));
                }
            }
            crate::resources::history(ui, &r.resources);
            if !r.outputs.is_empty() {
                ui.push_id(("trial", id), |ui| trial::show(ui, r.trial.as_ref()));
            }
            if r.unreadable_resources > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("有 {} 条媒体进程资源记录无法读取。", r.unreadable_resources),
                );
            }
            let capture = &r.capture;
            if capture.series > 0 || capture.unreadable > 0 {
                ui.collapsing(format!("视频采集复盘 · {} 段 · 中断 {} 次 · 恢复 {} 次",capture.series,capture.interruptions,capture.recoveries),|ui|{
                    ui.label(format!("最长观测中断 {} ms · 每次切入的每个采集图层分别统计",capture.longest_loss_ms));
                    if capture.unfinished>0 || capture.unreadable>0 || r.lost>0{
                        ui.colored_label(ui.visuals().warn_fg_color,format!("{} 段未收到结束汇总，{} 条不可读。正在播出或记录缺失时，合计只反映已保存的部分。",capture.unfinished,capture.unreadable));
                    }
                    if capture.series>capture.latest.len() as u64{
                        ui.weak("此处只显示最近 200 段。请导出诊断查看其余记录。");
                    }
                    for event in &capture.latest{
                        ui.group(|ui|{
                            ui.strong(event.reading.label());
                            ui.label(format!("节目 {:.2} 至 {:.2} 秒 · {}",event.start_48k as f64 /48000.,event.sample_48k as f64 /48000.,
                                if event.change==orange_program::scene::capture::health::Change::End{"已结束观察"}else{"最后读数"}));
                            ui.label(event.reading.summary());
                            if event.suppressed>0{ui.weak(format!("频繁变化中有 {} 次合并记录",event.suppressed));}
                        });
                    }
                });
            }
            if !r.recording_runs.is_empty() {
                ui.strong("录制与磁盘状态");
                for run in &r.recording_runs {
                    if run.clean {
                        ui.strong("净版录像");
                    }
                    ui.group(|ui|{
                        ui.label(format!("第 {} 次 · {} · {} 段 · {:.1} 秒 · {:.2} MiB",run.number,run.container.extension().to_ascii_uppercase(),run.parts,run.duration_ms as f64/1000.,run.bytes as f64/1048576.));
                        let last=run.last_free_mib.map_or("未读取".to_owned(),|n|format!("{n} MiB"));
                        ui.weak(format!("预留 {} MiB · 最近可用 {last} · 队列峰值 {} 包 / {:.1} KiB · 最慢写入 {} ms",
                             run.reserve_mib,run.peak_queued_packets,run.peak_queued_bytes as f64/1024.,run.max_write_ms));
                        if let Some(fault)=run.fault{
                            ui.colored_label(ui.visuals().error_fg_color,fault.label());
                        }
                        if !run.closed {ui.weak("还未收到本次写入结束记录，请核对分段状态。");}
                        if run.retention_failed {ui.weak("部分旧分段未能清理。");}
                    });
                }
            }
            if !r.saved_clips.is_empty() {
                let ended = self
                    .rows
                    .iter()
                    .any(|row| row.id == *id && row.end.is_some());
                self.instant
                    .show(ui, id, &r.saved_clips, ended, &mut self.review);
            }
            if !r.recordings.is_empty() {
                let ended = self
                    .rows
                    .iter()
                    .any(|row| row.id == *id && row.end.is_some());
                let total: u64 = r
                    .recordings
                    .iter()
                    .filter(|p| !p.expired)
                    .map(|p| p.bytes)
                    .sum();
                ui.strong(format!(
                    "本地录像 · {} 段 · {:.2} MiB",
                    r.recordings.len(),
                    total as f64 / 1048576.
                ));
                self.marks.show(ui, id, r, ended, &mut self.review);
                if ended {
                    self.recovery.inspect_session(ui, &r.recordings);
                }
                for (index, part) in r.recordings.iter().enumerate() {
                    if !self.recovery.batch.visible(index) {
                        continue;
                    }
                    if part.expired {
                        ui.weak(format!("第 {} 段 · 已按滚动保留设置清理", index + 1));
                        continue;
                    }
                    ui.push_id(index, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if part.kept {
                                ui.strong("已保留");
                            }
                            ui.label(format!(
                                "第 {} 段 · {} · {} · {:.1} 秒 · {:.2} MiB · {}",
                                index + 1,
                                if part.path.ends_with(".mp4") {
                                    "MP4"
                                } else {
                                    "FLV"
                                },
                                match part.canvas.as_str() {
                                    "portrait" => "竖屏",
                                    "landscape" => "横屏",
                                    _ => "原画幅",
                                },
                                part.duration_ms as f64 / 1000.,
                                part.bytes as f64 / 1048576.,
                                if part.complete {
                                    "已保存"
                                } else if !ended {
                                    "录制中或等待收尾"
                                } else {
                                    "未正常结束，需检查文件"
                                }
                            ));
                            if ui.small_button("复制录像路径").clicked() {
                                ui.ctx().copy_text(part.path.clone());
                            }
                            if ended && part.complete {
                                self.review.control(ui, Path::new(&part.path));
                            }
                            self.recovery
                                .controls(ui, &part.path, &self.library, room, id, ended);
                            if part.complete
                                && part.path.ends_with(".mp4")
                                && (r.mode == "test_pattern" || self.library.studio())
                            {
                                self.calibration.control(ui, &part.path);
                            }
                        });
                        ui.label(&part.path);
                        self.recovery.batch.result(
                            ui,
                            index,
                            Path::new(&part.path),
                            &mut self.review,
                        );
                        self.calibration.detail(ui, &part.path);
                        for copy in r.copies.iter().filter(|copy| copy.original == part.path) {
                            ui.push_id(&copy.path, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!(
                                        "录像副本 · {} 帧 · {:.2} MiB",
                                        copy.frames,
                                        copy.bytes as f64 / 1048576.
                                    ));
                                    self.review.control(ui, Path::new(&copy.path));
                                    if ui.small_button("复制副本路径").clicked() {
                                        ui.ctx().copy_text(copy.path.clone());
                                    }
                                    ui.label(&copy.path);
                                });
                            });
                        }
                    });
                }
            }
            for o in &r.outputs {
                ui.group(|ui| {
                    ui.strong(format!("{} · {}", o.id, o.host));
                    if let Some(t) = &o.transport {
                        ui.label(t.to_ascii_uppercase());
                    }
                    if let Some(hash) = &o.ca_sha256 {
                        ui.label("本场专用 CA · SHA-256");
                        ui.monospace(hash);
                    }
                    if let Some(p) = orange_program::output::Platform::ALL.into_iter().find(|p| {
                        p.key() == o.platform && *p != orange_program::output::Platform::Custom
                    }) {
                        ui.label(p.name());
                    }
                    ui.label(match o.canvas.as_str() {
                        "portrait" => "竖屏 9:16",
                        "landscape" => "横屏 16:9",
                        _ => "输入源画幅",
                    });
                    ui.label(format!(
                        "最后状态 {}　发送 {:.2} MiB　发送时长 {:.1} 秒　重试 {} 次",
                        label(&o.state),
                        o.bytes as f64 / 1048576.,
                        o.sending_ms as f64 / 1000.,
                        o.retries
                    ));
                    ui.push_id((&o.id, id), |ui| timeline::show(ui, o));
                });
            }
            if !self.replay_message.is_empty() {
                ui.label(&self.replay_message);
            }
            let closed = self
                .rows
                .iter()
                .any(|row| row.id == *id && row.end.is_some());
            if let Some(action) = self.replays.show(ui, r, room, id, closed) {
                replay_action = Some((id.clone(), r.answer_page, action));
            }
            if r.outputs.is_empty() {
                ui.label("本场仅录制，未推流。");
            } else if r.viewing.is_empty() {
                ui.label("观看端状态：待核验");
            } else {
                ui.collapsing("观看端人工记录（按连接）", |ui| {
                    for o in &r.viewing {
                        ui.label(summary(o));
                        if let Some(hash) = &o.check.evidence_sha256 {
                            ui.monospace(hash);
                        }
                    }
                });
            }
            if ui
                .add_enabled(self.exporting.is_none(), egui::Button::new("导出脱敏诊断"))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON Lines", &["jsonl"])
                    .set_file_name(format!("orange-session-{id}.jsonl"))
                    .save_file()
            {
                export_to = Some((id.clone(), path));
            }
            ui.weak("诊断含场次编号、视频采集统计、每分钟发送质量、断线与恢复、录像写入故障、分段统计、观看核验和选答回看结果。目标使用代号，省略服务器地址、密钥、录制路径与播报内容。");
            if r.lost > 0 {
                ui.label(format!("历史写入队列有 {} 条观测未能保留。", r.lost));
            }
            ui.strong("最近事件");
            for (time, destination, kind, detail) in &r.events {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(time);
                    if !destination.is_empty() {
                        ui.label(destination);
                    }
                    ui.label(label(kind));
                    if kind == "playlist" {
                        if let Ok(item) =
                            serde_json::from_str::<orange_program::scene::playlist::Event>(detail)
                            && item.valid()
                        {
                            ui.label(item.description());
                        } else {
                            ui.weak("轮播记录不可读");
                        }
                    } else if kind == "auto_scene" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::scene::automation::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("自动切场记录不可读");
                        }
                    } else if kind == "gesture_cue" {
                        if let Ok(cue) =
                            serde_json::from_str::<orange_program::gesture::script::Receipt>(detail)
                            && cue.valid()
                        {
                            ui.label(cue.description());
                        } else {
                            ui.weak("节目动作记录不可读");
                        }
                    } else if kind == "presenter_gesture" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::gesture::Event>(detail)
                            && event.valid()
                            && event.end_48k.is_some()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("形象动作记录不可读");
                        }
                    } else if kind == "media_cue" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::scene::media::cue::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("素材定位记录不可读");
                        }
                    } else if kind == "picture_watch" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::video::watch::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("画面提醒记录不可读");
                        }
                    } else if kind == "mix_loudness" {
                        if let Ok(report) =
                            serde_json::from_str::<orange_program::mix::loudness::Report>(detail)
                            && report.valid()
                        {
                            ui.label(report.description());
                        } else {
                            ui.weak("混音响度记录不可读");
                        }
                    } else if kind == "silence_watch" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::mix::silence::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("无声提醒记录不可读");
                        }
                    } else if kind == "recording_recovery" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::recording::split::RecoveryReport,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description())
                                .on_hover_text(event.cause.label());
                        } else {
                            ui.weak("录像续录记录不可读");
                        }
                    } else if kind == "mix_memory" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::mix::memory::Receipt>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("混音记忆记录不可读");
                        }
                    } else if kind == "output_mask" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::capture::curtain::regions::Event,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("节目遮挡记录不可读");
                        }
                    } else if kind == "capture_hold" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::capture::curtain::hold::Event,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("采集定格记录不可读");
                        }
                    } else if kind == "capture_cover" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::capture::curtain::Event,
                        >(detail)
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("采集遮挡记录不可读");
                        }
                    } else if kind == "input_mute" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::mix::input_mute::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("输入静音记录不可读");
                        }
                    } else if kind == "media_fade" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::mix::media_fade::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("素材淡变记录不可读");
                        }
                    } else if kind == "placement" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::live_layers::placement::Event,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("现场布局记录不可读");
                        }
                    } else if kind == "layer_mix" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::live_layers::Event,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("现场图层记录不可读");
                        }
                    } else if kind == "slideshow" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::scene::slideshow::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("图片轮播记录不可读");
                        }
                    } else if kind == "scene_text" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::scene::live_text::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("播出文字记录不可读");
                        }
                    } else if kind == "scene_timer" {
                        if let Ok(event) = serde_json::from_str::<
                            orange_program::scene::timer::live::Event,
                        >(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("计时器记录不可读");
                        }
                    } else if kind == "publication_schedule" {
                        if let Ok(timer) = serde_json::from_str::<
                            orange_program::end_timer::publication::Event,
                        >(detail)
                            && timer.valid()
                        {
                            ui.label(timer.description());
                        } else {
                            ui.weak("定时记录不可读");
                        }
                    } else if kind == "recording_start" {
                        if let Ok(event) =
                            serde_json::from_str::<orange_program::end_timer::start::Event>(detail)
                            && event.valid()
                        {
                            ui.label(event.description());
                        } else {
                            ui.weak("开录定时记录不可读");
                        }
                    } else if kind == "recording_timer" {
                        if let Ok(timer) = serde_json::from_str::<
                            orange_program::end_timer::RecordingEvent,
                        >(detail)
                            && timer.valid()
                        {
                            ui.label(timer.description());
                        } else {
                            ui.weak("录像定时记录不可读");
                        }
                    } else if kind == "end_timer" {
                        if let Ok(timer) =
                            serde_json::from_str::<orange_program::end_timer::Event>(detail)
                            && timer.valid()
                        {
                            ui.label(timer.description());
                        } else {
                            ui.weak("定时记录不可读");
                        }
                    } else if kind == "video_input" {
                        if let Ok(input) = serde_json::from_str::<
                            orange_program::scene::capture::health::Event,
                        >(detail)
                        {
                            ui.label(input.description());
                        } else {
                            ui.weak("无法读取本条采集记录");
                        }
                    } else {
                        ui.label(label(detail));
                    }
                });
            }
        }
        if let Some((id, current, action)) = replay_action {
            let (page, save) = match action {
                replays::Action::Page(page) => (page, None),
                replays::Action::Save(request) => (current, Some(request)),
            };
            self.fetch(ui.ctx(), room, Some(id), page, save);
        } else if let Some((id, path)) = export_to {
            self.export(ui.ctx(), room, id, path);
        }
    }
}

fn label(value: &str) -> &str {
    match value {
        "started" => "开播",
        "studio_handoff" => "后台交接",
        "detached" => "转入后台",
        "resumed" => "接回后台",
        "ended" => "结束",
        "operator_stop" => "手动下播",
        "timer_stop" => "定时结束",
        "playlist_stop" => "轮播结束后自动下播",
        "gesture_cue" => "编排动作",
        "presenter_gesture" => "形象动作",
        "media_cue" => "素材定位",
        "placement" => "现场布局",
        "layer_mix" => "现场图层",
        "picture_watch" => "画面提醒",
        "mix_loudness" => "混音响度",
        "silence_watch" => "无声提醒",
        "recording_recovery" => "备用录像",
        "mix_memory" => "混音记忆",
        "output_mask" => "节目局部遮挡",
        "capture_hold" => "采集定格",
        "capture_cover" => "采集遮挡",
        "input_mute" => "输入静音锁",
        "media_fade" => "素材淡变",
        "slideshow" => "图片轮播",
        "scene_text" => "播出文字",
        "scene_timer" => "画面计时器",
        "publication_schedule" => "定时推流",
        "recording_start" => "定时开录",
        "recording_timer" => "定时停录",
        "end_timer" => "本场倒计时",
        "process_stop" => "进程正常退出",
        "worker_lost" => "进程异常退出",
        "worker_error" => "后台错误",
        "source" => "节目源",
        "ingest_end" => "上游接流结束",
        "ingest_integrity" => "上游视频检查",
        "track_progress" => "音视频发送",
        "manual_reconnect" => "手动重连 · 原连接",
        "publish_end" => "推流收尾",
        "native" => "角色节目",
        "test_pattern" => "测试信号",
        "scene" => "场景节目",
        "scene_take" => "场景切换",
        "auto_scene" => "自动切场",
        "playlist" => "场景轮播",
        "live_card" => "直播信息卡",
        "scene_card" => "随场信息卡",
        "video_profile" => "视频输出",
        "encoder" => "视频编码",
        "audio_input" => "播出音频输入",
        "audio_clock" => "音频时钟",
        "video_input" => "视频采集",
        "handoff" => "主持交接",
        "backup_voice" => "备用录音",
        "caption_layout" => "本场字幕排版",
        "recording" => "本地录像",
        "recording_started" => "新建录像分段",
        "recording_split_requested" => "请求手动分段",
        "recording_move_requested" => "请求换目录续录",
        "recording_move_timed" => "已安排按录像时长换目录",
        "recording_move_space" => "已安排按剩余空间换目录",
        "recording_move_complete" => "已换目录续录",
        "recording_backup_armed" => "已启用录像备用目录",
        "recording_backup_directory" => "原目录不可用，尝试备用目录",
        "recording_backup_disk_full" => "录像磁盘已满，尝试备用目录",
        "recording_backup_reserve" => "录像空间低于预留，尝试备用目录",
        "recording_backup_unknown" => "无法核对原盘空间，尝试备用目录",
        "recording_backup_write" => "录像写入失败，尝试备用目录",
        "recording_backup_sync" => "录像收尾失败，尝试备用目录",
        "recording_backup_resumed" => "录像中断后已在备用目录续录",
        "recording_backup_failed" => "备用目录未能恢复录像",
        "recording_move_refused" => "换目录未成功，保留原目录",
        "recording_split_cancelled" => "取消手动分段",
        "recording_split_complete" => "手动分段已保存",
        "recording_split_superseded" => "已由自动分段处理",
        "recording_paused" => "暂停录制",
        "recording_resumed" => "恢复录制",
        "recording_stopped" => "录制结束",
        "recording_failed" => "录制失败",
        "recording_kept" => "分段已排除在滚动清理之外",
        "recording_expired" => "旧录像分段已清理",
        "retention_failed" => "旧录像分段清理失败",
        "external" => "外部输入",
        "output" => "目标状态",
        "output_error" => "发送错误",
        "operator" => "操作",
        "target_enabled" => "恢复单路",
        "target_disabled" => "单独停推",
        "waiting_source" => "等待输入",
        "stopped" => "已停止",
        "sending" => "发送中",
        "connecting" => "连接中",
        "retrying" => "等待重连",
        "waiting_keyframe" => "等待关键帧",
        "publishing" => "节目运行中",
        "idle" => "待机",
        "failed" => "失败",
        "preparing" => "准备中",
        "comment_selected" => "观众选答",
        "practice_question" => "模拟提问",
        "material_question" => "资料问答",
        "voice_stop" => "角色停声",
        "cue" => "播报",
        "script" => "节目单",
        "renderer" => "渲染器",
        "fallback" => "使用备用画面",
        other => other,
    }
}

#[cfg(windows)]
#[derive(Default)]
pub struct Overview {
    wall: crate::relay::multiview::Wall,
    live: Vec<orange_sessions::RunningRoom>,
    pending: Option<mpsc::Receiver<orange_sessions::Result<Vec<orange_sessions::RunningRoom>>>>,
    last: Option<std::time::Instant>,
    error: String,
}
#[cfg(windows)]
impl Overview {
    pub(crate) fn leave(&mut self) {
        // No polling or retained pictures when another workspace is open.
        *self = Self::default();
    }
    pub fn show(&mut self, ui: &mut egui::Ui, rooms: &[(i64, String)]) -> Option<(i64, bool)> {
        let mut refresh = false;
        let mut open = None;
        ui.horizontal(|ui| {
            ui.heading("直播间总览");
            refresh = ui.button("刷新状态").clicked();
        });
        ui.label(
            "在直播中控制作场景、接入外部节目或使用测试信号。使用 2D 或 3D 形象时，可先进入角色排练。",
        );
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.last = Some(std::time::Instant::now());
                    match result {
                        Ok(live) => {
                            self.live = live;
                            self.error.clear();
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.last = Some(std::time::Instant::now());
                    self.error = "状态读取中断".into();
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending.is_none()
            && (refresh
                || self
                    .last
                    .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2)))
        {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(
                    orange_sessions::user_data().and_then(|dir| orange_sessions::running(&dir)),
                );
                ctx.request_repaint();
            });
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(2));
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        let fresh = self.error.is_empty()
            && self
                .last
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10));
        if let Some(id) = self.wall.show(ui, rooms, &self.live, fresh) {
            open = Some((id, true));
        }
        for (id, name) in rooms {
            let live = self.live.iter().find(|r| r.id == *id);
            ui.group(|ui| {
                ui.strong(if name.is_empty() {
                    "未命名房间"
                } else {
                    name
                });
                if let Some(r) = live {
                    if r.targets == 0 {
                        ui.label(format!(
                            "本地场次进行中 · {} 秒 · 未推流",
                            r.elapsed_ms / 1000
                        ));
                    } else {
                        ui.label(format!(
                            "场次进行中 · {} 秒　发送 {}/{} 路　重试 {} 路",
                            r.elapsed_ms / 1000,
                            r.sending,
                            r.targets,
                            r.retrying
                        ));
                    }
                    if r.stale || !fresh {
                        ui.label("记录未刷新，请在中控查看实时状态。");
                    } else if let Some(plan) = &r.scene_plan {
                        ui.label(plan)
                            .on_hover_text("根据最近的切场记录显示。请进入直播中控确认实时进度。");
                    }
                } else if self.last.is_some() {
                    ui.label("待开播");
                } else {
                    ui.label("正在读取场次");
                }
                ui.horizontal(|ui| {
                    if ui.button("直播中控").clicked() {
                        open = Some((*id, true));
                    }
                    if ui.button("角色排练").clicked() {
                        open = Some((*id, false));
                    }
                });
            });
        }
        open
    }
}
