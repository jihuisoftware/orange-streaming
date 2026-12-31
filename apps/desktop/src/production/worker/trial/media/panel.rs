use super::{AtomicBool, Issue, Ordering, Report, run};
use eframe::egui;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

enum Event {
    Started(&'static str),
    Done(Report),
}

pub(in crate::production::worker::trial) struct Panel {
    stop: Arc<AtomicBool>,
    events: mpsc::Receiver<Event>,
    active: Option<&'static str>,
    report: Option<Report>,
    note: String,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn describe(issue: Issue) -> &'static str {
    match issue {
        Issue::Storage => "无法写入临时目录，请检查权限和剩余空间",
        Issue::Import => "无法导入内置样本，请检查本机素材库",
        Issue::Prepare => "无法预加载，请检查系统解码器并关闭高负载程序后重试",
        Issue::Timeout => "读取超时，请在空闲时重试",
        Issue::Decode => "读取中断，请检查系统媒体组件",
        Issue::Picture => "画面尺寸、颜色或输出帧异常",
        Issue::Audio => "音轨缺失或混音结果异常",
        Issue::Restart => "无法从头播放",
        Issue::Release => "临时文件未能及时释放",
        Issue::Cancelled => "已取消素材检查",
    }
}
impl Panel {
    pub(in crate::production::worker::trial) fn start(ctx: &egui::Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (send, events) = mpsc::channel();
        let signal = stop.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("media-check".into())
            .spawn(move || {
                let report = run(&signal, |format| {
                    let _ = send.send(Event::Started(format));
                    ctx.request_repaint();
                });
                let _ = send.send(Event::Done(report));
                ctx.request_repaint();
            });
        Self {
            stop,
            events,
            active: Some(""),
            report: None,
            note: String::new(),
        }
    }

    pub(in crate::production::worker::trial) fn running(&self) -> bool {
        self.active.is_some()
    }
    pub(in crate::production::worker::trial) fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub(in crate::production::worker::trial) fn poll(&mut self, ctx: &egui::Context) {
        while self.running() {
            match self.events.try_recv() {
                Ok(Event::Started(format)) => self.active = Some(format),
                Ok(Event::Done(report)) => {
                    self.active = None;
                    if self.stop.load(Ordering::Acquire) {
                        self.note = describe(Issue::Cancelled).into();
                    } else {
                        self.report = Some(report);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.active = None;
                    self.note = "检查任务中断，请重新打开素材检查".into();
                }
            }
        }
    }
    pub(in crate::production::worker::trial) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        ui.heading("素材解码检查");
        ui.weak("仅使用内置合成样本，静音运行。不会读取草稿或启动录制、推流。");
        if let Some(format) = self.active {
            ui.horizontal(|ui| {
                ui.spinner();
                if self.stop.load(Ordering::Acquire) {
                    ui.label("正在等待解码器释放…");
                } else {
                    ui.label(format!("正在检查 {}", format.to_ascii_uppercase()));
                    if ui.button("取消检查").clicked() {
                        self.cancel();
                    }
                }
            });
            return true;
        }
        if let Some(report) = &self.report {
            if report.passed() {
                ui.strong("四种内置样本均已通过");
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, "部分检查未通过");
            }
            if let Some(issue) = report.issue {
                ui.label(describe(issue));
            }
            egui::Grid::new("media-decoder-check")
                .striped(true)
                .show(ui, |ui| {
                    for row in &report.rows {
                        ui.strong(row.format.to_ascii_uppercase());
                        ui.label(row.issue.map(describe).unwrap_or("解码及重播通过"));
                        ui.weak(format!("{} ms", row.elapsed_ms))
                            .on_hover_text(format!(
                                "画面块 {} · 音频采样 {} · 峰值 {}",
                                row.pictures, row.samples, row.peak
                            ));
                        ui.end_row();
                    }
                });
            ui.weak("同一扩展名可以包含不同编码。开播前仍需预览自己的文件，检查画面和声音。");
            if ui.button("保存解码报告").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .set_file_name("media-check.json")
                    .save_file()
            {
                self.note = report
                    .save(&path)
                    .map_or_else(|e| e, |()| "解码报告已保存".into());
            }
        }
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
        ui.separator();
        !ui.button("返回试录设置").clicked()
    }
}
