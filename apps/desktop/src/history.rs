use eframe::egui;
use orange_sessions::{Record, Summary};
use std::sync::mpsc;

#[derive(Default)]
pub struct History {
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
    Detail(String, Box<Record>),
}
impl History {
    fn export(&mut self, ctx: &egui::Context, room: i64, id: String, path: std::path::PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.exporting = Some(rx);
        self.export_status = "正在导出本场记录…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = (|| -> orange_sessions::Result<_> {
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
                {
                    return Err("请选择 .jsonl 诊断文件".into());
                }
                let mut tmp =
                    tempfile::NamedTempFile::new_in(path.parent().ok_or("缺少导出目录")?)?;
                orange_sessions::export(
                    &orange_sessions::user_data()?,
                    room,
                    &id,
                    &mut std::io::BufWriter::new(tmp.as_file_mut()),
                )?;
                tmp.as_file().sync_all()?;
                tmp.persist(&path)?;
                Ok(path)
            })();
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }
    fn load(&mut self, ctx: &egui::Context, room: i64, id: Option<String>) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error.clear();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = orange_sessions::user_data().and_then(|dir| match id {
                Some(id) => orange_sessions::record(&dir, room, &id)
                    .map(|r| Loaded::Detail(id, Box::new(r))),
                None => orange_sessions::sessions(&dir, room).map(Loaded::List),
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn refresh(&mut self, ctx: &egui::Context, room: i64) {
        self.detail = None;
        self.load(ctx, room, None);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, room: i64) {
        if let Some(rx) = &self.exporting
            && let Ok(result) = rx.try_recv()
        {
            self.exporting = None;
            self.export_status = match result {
                Ok(path) => format!("已导出：{}", path.display()),
                Err(e) => format!("导出失败：{e}"),
            };
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(Loaded::List(rows)) => self.rows = rows,
                        Ok(Loaded::Detail(id, r)) => self.detail = Some((id, r)),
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
        let mut pick = None;
        for row in &self.rows {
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
            {
                pick = Some(row.id.clone());
            }
        }
        if self.rows.is_empty() && self.pending.is_none() {
            ui.label("这个房间还没有开播记录。");
        }
        if let Some(id) = pick {
            self.load(ui.ctx(), room, Some(id));
        }
        let mut export_to = None;
        if let Some((id, r)) = &self.detail {
            ui.separator();
            ui.label(format!("场次 {id}"));
            ui.label(format!(
                "开播草稿版本 {}　节目源 {}　角色 {}",
                r.revision,
                label(&r.mode),
                r.actor
            ));
            if !r.opening.is_empty() {
                ui.collapsing("本场开场词", |ui| {
                    ui.label(&r.opening);
                });
            }
            if r.mode == "native" {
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
                        for (i, segment) in r.rundown.items.iter().enumerate() {
                            ui.strong(format!(
                                "{}　{}　{}",
                                i + 1,
                                segment.kind.label(),
                                segment.title
                            ));
                            ui.label(&segment.text);
                        }
                    },
                );
                if ui
                    .button("用本场节目新建房间")
                    .on_hover_text("复制角色、开场词与冻结节目单，目的地留空。")
                    .clicked()
                {
                    self.template = Some((r.opening.clone(), r.rundown.clone(), r.actor.clone()));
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
                });
            }
            if r.viewing.is_empty() {
                ui.label("观看端状态：待核验");
            } else {
                ui.collapsing("观看端人工记录（按连接）", |ui| {
                    for o in &r.viewing {
                        ui.label(crate::viewing::summary(o));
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
            if !self.export_status.is_empty() {
                ui.label(&self.export_status);
            }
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
                    ui.label(label(detail));
                });
            }
        }
        if let Some((id, path)) = export_to {
            self.export(ui.ctx(), room, id, path);
        }
    }
}

fn label(value: &str) -> &str {
    match value {
        "started" => "开播",
        "ended" => "结束",
        "operator_stop" => "手动下播",
        "process_stop" => "进程正常退出",
        "worker_lost" => "进程异常退出",
        "worker_error" => "后台错误",
        "source" => "节目源",
        "native" => "角色节目",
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
        "cue" => "播报",
        "script" => "节目单",
        "renderer" => "渲染器",
        "fallback" => "使用备用画面",
        other => other,
    }
}

#[derive(Default)]
pub struct Overview {
    live: Vec<orange_sessions::RunningRoom>,
    pending: Option<mpsc::Receiver<orange_sessions::Result<Vec<orange_sessions::RunningRoom>>>>,
    last: Option<std::time::Instant>,
    error: String,
}
impl Overview {
    pub fn show(&mut self, ui: &mut egui::Ui, rooms: &[(i64, String)]) -> Option<(i64, bool)> {
        let mut refresh = false;
        let mut open = None;
        ui.horizontal(|ui| {
            ui.heading("直播间总览");
            refresh = ui.button("刷新状态").clicked();
        });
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
        for (id, name) in rooms {
            let live = self.live.iter().find(|r| r.id == *id);
            ui.group(|ui| {
                ui.strong(if name.is_empty() {
                    "未命名房间"
                } else {
                    name
                });
                if let Some(r) = live {
                    ui.label(format!(
                        "场次进行中 · {} 秒　发送 {}/{} 路　重试 {} 路",
                        r.elapsed_ms / 1000,
                        r.sending,
                        r.targets,
                        r.retrying
                    ));
                    if r.stale {
                        ui.label("最近一次记录超过 10 秒，请在中控查看实时状态。");
                    }
                } else if self.last.is_some() {
                    ui.label("待开播");
                } else {
                    ui.label("正在读取场次");
                }
                ui.horizontal(|ui| {
                    if ui.button("排练").clicked() {
                        open = Some((*id, false));
                    }
                    if ui.button("直播中控").clicked() {
                        open = Some((*id, true));
                    }
                });
            });
        }
        open
    }
}
