//! Local, opt-in highlight export. The playback thread never reads or
//! writes clip data. A review change drops the worker's cancellation owner.
use super::{Path, PathBuf, Screen, egui};
use crate::timecode::{position, timestamp};
use orange_program::recording::recovery::clip::{self, Prepared, Revision};
use std::{
    io,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    time::Duration,
};
mod live;
#[cfg(test)]
mod tests;

enum Done {
    Checked(Box<Prepared>),
    Saved(PathBuf, u64),
}
#[derive(Default)]
struct Signal {
    stop: AtomicBool,
    percent: AtomicU8,
}
impl Signal {
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}
struct Task {
    result: mpsc::Receiver<io::Result<Done>>,
    signal: Arc<Signal>,
    saving: bool,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.signal.stop.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct Panel {
    range: Option<Range<u64>>,
    revision: Option<Revision>,
    prepared: Option<Box<Prepared>>,
    pending: Option<Task>,
    note: String,
    saved: Option<PathBuf>,
    pub(super) replay: Option<PathBuf>,
    preview: bool,
    silent: bool,
    pub(super) focus: Option<super::super::marks::Focus>,
}

impl Panel {
    fn change(&mut self, range: Range<u64>, revision: Revision) {
        self.range = Some(range);
        self.revision = Some(revision);
        self.prepared = None;
        self.note.clear();
        self.saved = None;
    }
    fn spawn(
        &mut self,
        ctx: &egui::Context,
        saving: bool,
        job: impl FnOnce(&Signal) -> io::Result<Done> + Send + 'static,
    ) {
        let signal = Arc::new(Signal::default());
        let (tx, result) = mpsc::channel();
        self.pending = Some(Task {
            result,
            signal: signal.clone(),
            saving,
        });
        self.note.clear();
        self.saved = None;
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("recording-highlight".into())
            .spawn(move || {
                let _ = tx.send(job(&signal));
                ctx.request_repaint();
            })
            .is_err()
        {
            self.pending = None;
            self.note = "无法启动片段任务".into();
        }
    }
    fn check(&mut self, ctx: &egui::Context, path: PathBuf) {
        let (Some(range), Some(revision)) = (self.range.clone(), self.revision) else {
            return;
        };
        self.prepared = None;
        self.spawn(ctx, false, move |signal| {
            let plan = clip::prepare(&path, range, || signal.cancelled())?;
            if plan.revision() != revision {
                return Err(io::Error::other("原录像已变化，请重新打开回放"));
            }
            Ok(Done::Checked(Box::new(plan)))
        });
    }
    fn export(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(plan) = self.prepared.take() else {
            return;
        };
        let silent = self.silent;
        self.spawn(ctx, true, move |signal| {
            let progress = |done: u64, total: u64| {
                signal
                    .percent
                    .store((done * 100 / total.max(1)) as u8, Ordering::Relaxed);
                signal.cancelled()
            };
            let bytes = if silent {
                plan.save_silent(&path, progress)?
            } else {
                plan.save(&path, progress)?
            };
            Ok(Done::Saved(path, bytes))
        });
    }
    fn poll(&mut self) {
        let Some(task) = &self.pending else {
            return;
        };
        let result = match task.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(io::Error::other("片段任务已中断，请重新检查")),
            Ok(v) => v,
        };
        match result {
            Ok(Done::Checked(plan)) if !task.signal.cancelled() => self.prepared = Some(plan),
            Ok(Done::Checked(_)) => self.note = "已取消检查".into(),
            Ok(Done::Saved(path, bytes)) => {
                self.note = format!("片段已保存 · {:.2} MiB", bytes as f64 / 1048576.);
                self.saved = Some(path);
            }
            Err(error) => {
                self.note = match error.kind() {
                    io::ErrorKind::Interrupted => "已取消，未创建片段".into(),
                    io::ErrorKind::AlreadyExists => "文件已存在，请重新检查并选择新的文件名".into(),
                    io::ErrorKind::StorageFull => "目标磁盘空间不足，未保存片段".into(),
                    _ => format!("片段处理失败 · {error}"),
                }
            }
        }
        self.pending = None;
    }

    pub(super) fn previewing(&self) -> bool {
        self.preview
    }
    pub(super) fn stop_preview(&mut self) {
        self.preview = false;
    }
    pub(super) fn preview(&mut self, ui: &mut egui::Ui, frame: &Screen) -> Option<u64> {
        let plan = self.prepared.as_ref()?;
        let info = plan.summary();
        let start = (info.start_90k * 48).div_ceil(90);
        let end = (info.end_90k * 48).div_ceil(90);
        let stop = ui
            .horizontal_wrapped(|ui| {
                ui.strong("片段试看 · 静音");
                ui.label(format!(
                    "{} / {}",
                    timestamp(frame.at.saturating_sub(start) / 48),
                    timestamp((end - start) / 48)
                ));
                ui.button("停止试看").clicked()
            })
            .inner;
        if frame.revision != self.revision || frame.error.is_some() {
            *self = Self::default();
            return None;
        }
        let at = if frame.ended || frame.at >= end {
            (info.last_picture_90k * 48).div_ceil(90)
        } else if stop {
            frame.at
        } else {
            return None;
        };
        self.stop_preview();
        Some(at.min(frame.duration.saturating_sub(1)))
    }

    pub(super) fn draw_selection(&self, ui: &egui::Ui, rect: egui::Rect, duration: u64) {
        if let Some(mark) = self.focus
            && duration > 0
        {
            let x = rect.left()
                + rect.width()
                    * ((mark.at_ms.saturating_mul(48)).min(duration) as f32 / duration as f32);
            ui.painter().vline(
                x,
                rect.y_range(),
                egui::Stroke::new(2.0_f32, ui.visuals().warn_fg_color),
            );
        }
        let Some(range) = &self.range else {
            return;
        };
        if range.is_empty() || duration == 0 {
            return;
        }
        let point = |ms: u64| {
            egui::pos2(
                rect.left() + rect.width() * (ms * 48).min(duration) as f32 / duration as f32,
                rect.bottom(),
            )
        };
        let color = ui.visuals().selection.bg_fill;
        ui.painter().line_segment(
            [point(range.start), point(range.end)],
            egui::Stroke::new(3.0_f32, color),
        );
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        frame: &Screen,
        view: super::View,
    ) -> Option<u64> {
        let live = matches!(view, super::View::LiveReplay(_));
        self.poll();
        let Some(revision) = frame.revision else {
            ui.weak("无法核对原录像，片段导出不可用");
            return None;
        };
        let end = frame.duration.div_ceil(48);
        let now = (frame.at / 48).min(end);
        if let Some(mark) = self.focus
            && self.range.is_none()
        {
            let Some(range) = mark.range(end) else {
                ui.weak("标记超出该文件的可回放范围，请核对原分段和恢复副本");
                self.focus = None;
                return None;
            };
            self.change(range, revision);
        }
        if self.range.is_none() {
            if ui
                .button(if live {
                    "截取静音高光…"
                } else {
                    "导出高光片段…"
                })
                .clicked()
            {
                let start = if live {
                    0
                } else if frame.ended {
                    end.saturating_sub(30000)
                } else {
                    now
                };
                let until = if live { end } else { (start + 30000).min(end) };
                self.change(start..until, revision);
                return Some(frame.at);
            }
            return None;
        }
        if self.revision != Some(revision) {
            *self = Self::default();
            return None;
        }
        let mut seek = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("高光片段 · MP4");
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        egui::Button::new("收起并清除选区").small(),
                    )
                    .clicked()
                {
                    *self = Self::default();
                }
            });
            if let Some(mark) = self.focus {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("标记 #{} · {}", mark.number, timestamp(mark.at_ms)));
                    if ui.small_button("返回标记").clicked() {
                        seek = Some(mark.at_ms * 48);
                    }
                    if self.pending.is_none()
                        && ui.small_button("恢复标记选区").clicked()
                        && let Some(r) = mark.range(end)
                    {
                        self.change(r, revision);
                    }
                });
            }
            let Some(mut range) = self.range.clone() else {
                return;
            };
            if let Some(task) = &self.pending {
                ui.horizontal_wrapped(|ui| {
                    if task.saving {
                        let pct = task.signal.percent.load(Ordering::Relaxed);
                        let label = if pct == 100 {
                            "核对片段…".into()
                        } else {
                            format!("正在导出 {pct}%")
                        };
                        ui.add(
                            egui::ProgressBar::new(f32::from(pct) / 100.)
                                .desired_width(210.)
                                .text(label),
                        );
                    } else {
                        ui.spinner();
                        ui.label("正在检查录像索引与音视频边界…");
                    }
                    if task.signal.cancelled() {
                        ui.weak("正在取消…");
                    } else if ui.button("取消片段任务").clicked() {
                        task.signal.stop.store(true, Ordering::Release);
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return;
            }
            for (title, value) in [("起点", &mut range.start), ("终点", &mut range.end)] {
                ui.push_id(title, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title);
                        ui.add(
                            egui::DragValue::new(value)
                                .range(0..=end)
                                .speed(40.)
                                .custom_formatter(|x, _| timestamp(x.round() as u64))
                                .custom_parser(|s| position(s).ok().flatten().map(|ms| ms as f64)),
                        )
                        .on_hover_text("双击输入 时:分:秒.毫秒，也可拖动数字");
                        if ui.button(format!("当前设为{title}")).clicked() {
                            *value = now;
                        }
                        if ui.small_button("定位").clicked() {
                            seek = Some(*value * 48);
                        }
                    })
                });
            }
            ui.horizontal_wrapped(|ui| {
                for seconds in [15, 30, 60] {
                    if ui
                        .add_enabled(now > 0, egui::Button::new(format!("此前 {seconds} 秒")))
                        .clicked()
                    {
                        range = now.saturating_sub(seconds * 1000)..now;
                    }
                }
                if ui.small_button("到片尾").clicked() {
                    range.end = end;
                }
            });
            if self.range.as_ref() != Some(&range) {
                self.change(range.clone(), revision);
            }
            if range.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, "终点须晚于起点");
                return;
            }
            if live {
                ui.weak("只导出静音副本，保存在回放目录。画面仍可能含未推流的内容。关闭或切换预览会取消未完成的任务。");
            } else {
                if ui.checkbox(&mut self.silent, "导出静音副本").changed() {
                    self.note.clear();
                    self.saved = None;
                }
                ui.weak(if self.silent {"将原声替换为静音，保留画面和时间轴。"} else {"保留原声音频包，包括仅录制的通路。回放静音和音量不会改变导出内容。"});
            }
            if let Some(plan) = &self.prepared {
                let s = plan.summary();
                let start = s.start_90k / 90;
                let until = s.end_90k / 90;
                ui.strong(format!(
                    "实际范围  {} – {} · {} 帧",
                    timestamp(start),
                    timestamp(until),
                    s.frames
                ));
                ui.weak(format!(
                    "时长 {} · 所选源数据 {:.2} MiB · 另存后请核对内容",
                    timestamp((s.end_90k - s.start_90k) / 90),
                    s.payload_bytes as f64 / 1048576.
                ));
                if let Some(m) = self.focus
                    && !(s.start_90k..s.end_90k).contains(&(m.at_ms * 90))
                {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "实际片段未包含该标记，请调整起止点或前移到上个关键帧。",
                    );
                }
                if s.start_90k > s.decode_start_90k {
                    ui.weak(format!(
                        "保留原录像的画面重排序时间，片头约 {} 毫秒后显示首帧。",
                        (s.start_90k - s.decode_start_90k) / 90
                    ));
                }
                if s.start_90k > range.start * 90 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "起点已向后对齐到范围内的首个关键帧。",
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("定位实际起点").clicked() {
                        seek = Some((s.start_90k * 48).div_ceil(90));
                    }
                    if ui.button("定位最后一帧").clicked() {
                        seek = Some((s.last_picture_90k * 48).div_ceil(90));
                    }
                    if ui.button("静音试看选段").clicked() {
                        self.preview = true;
                        seek = Some((s.start_90k * 48).div_ceil(90));
                    }
                    if let Some(prev) = s.previous_key_90k
                        && ui.button("前移到上个关键帧").clicked()
                    {
                        self.change(prev / 90..range.end, revision);
                        seek = Some((prev * 48).div_ceil(90));
                    } else if let super::View::LiveReplay(reserve) = view {
                        if let Some(mib) = reserve {
                            if ui.button("确认保存静音高光").clicked() {
                                self.export_live(ui.ctx(), path.to_owned(), mib);
                            }
                        } else {
                            ui.weak("无法确认录像预留空间，请在场次记录中导出。");
                        }
                    } else if ui.button(if self.silent {"确认另存静音 MP4…"} else {"确认另存 MP4…"}).clicked()
                        && let Some(dest) = rfd::FileDialog::new()
                            .add_filter("MP4", &["mp4"])
                            .set_file_name(format!("Orange-{}highlight-{start}-{until}.mp4", if self.silent { "silent-" } else { "" }))
                            .save_file()
                    {
                        self.export(ui.ctx(), dest);
                    }
                });
            } else if ui.button("检查可导出范围").clicked() {
                self.check(ui.ctx(), path.into());
            }
            if !self.note.is_empty() {
                ui.label(&self.note);
            }
            if let Some(path) = &self.saved {
                if !live { ui.label(path.display().to_string()); } else { ui.label("静音高光已保存到回放目录").on_hover_text(path.display().to_string()); }
                ui.horizontal_wrapped(|ui| {
                    if !live && ui.button("回放新片段").clicked() {
                        self.replay = Some(path.clone());
                    }
                    if ui.button("复制片段路径").clicked() {
                        ui.ctx().copy_text(path.display().to_string());
                    }
                });
            }
        });
        seek
    }
}
