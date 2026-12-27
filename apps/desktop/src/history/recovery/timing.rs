//! Segment-local timing checks. Only explicit file selections or original
//! segments of the selected, finished session can enter the worker queue.
#[cfg(test)]
mod tests;
use super::super::review;
use super::{Container, Inspection, Path, PathBuf, egui, mpsc};
use orange_program::recording::recovery::{Timing, TrackTiming, inspect_cancellable};
use orange_sessions::RecordingFile;
use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn samples(us: u64) -> u64 {
    us.saturating_mul(48) / 1000
}

fn stamp(us: Option<i64>) -> String {
    match us {
        None => "未知".to_owned(),
        Some(n) => format!(
            "{}{}",
            if n < 0 { "−" } else { "" },
            review::clock(samples(n.unsigned_abs()))
        ),
    }
}

fn needs_review(info: &Inspection) -> bool {
    let t = &info.timing;
    info.discarded() != 0
        || (info.container == Container::Mp4 && !info.indexed)
        || t.video.first_irregular_us.is_some()
        || t.audio.first_irregular_us.is_some()
        || t.tail_us().is_none()
        || t.unusual_tail()
}

fn summary(info: &Inspection) -> String {
    let t = &info.timing;
    let mut notes = Vec::new();
    if info.discarded() != 0 {
        notes.push("尾部不完整");
    }
    if info.container == Container::Mp4 && !info.indexed {
        notes.push("缺少索引");
    }
    if t.video.first_irregular_us.is_some() {
        notes.push("视频时间戳异常");
    }
    if t.audio.first_irregular_us.is_some() {
        notes.push("音频时间戳异常");
    }
    match t.tail_us() {
        None if info.audio_packets == 0 => notes.push("无音频包"),
        None => notes.push("无法判断尾差"),
        Some(delta) if t.unusual_tail() => notes.push(if delta < 0 {
            "音频较早结束"
        } else {
            "音频较晚结束"
        }),
        _ => {}
    }
    if notes.is_empty() {
        "未发现明显时间戳异常".to_owned()
    } else {
        notes.join(" · ")
    }
}

fn navigation(t: &Timing) -> [(&'static str, Option<u64>); 3] {
    // Center the final window inside the common playable range.
    let tail = t
        .video
        .end_us
        .map(|v| v.min(t.audio.end_us.unwrap_or(v)))
        .filter(|n| *n > 0)
        .map(|n| (n as u64).saturating_sub(500_000));
    [
        ("定位视频异常", t.video.first_irregular_us),
        ("定位音频异常", t.audio.first_irregular_us),
        ("逐帧看结尾", tail),
    ]
}

fn track(ui: &mut egui::Ui, name: &str, t: &TrackTiming) {
    ui.label(format!(
        "{name}  {} → {} · 大间隔 {} · 重复 {} · 倒退 {}",
        stamp(t.first_pts_us),
        stamp(t.end_us),
        t.large_intervals,
        t.duplicates,
        t.reversals
    ));
    if let Some(at) = t.first_irregular_us {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("首次异常前的包 · {}", review::clock(samples(at))),
        );
    }
    if let Some(at) = t.longest_interval_at_us {
        ui.weak(format!(
            "最长包间隔 {:.2} ms · 起点 {}",
            t.longest_interval_us as f64 / 1000.,
            review::clock(samples(at))
        ));
    }
}

pub(super) fn detail(
    ui: &mut egui::Ui,
    review: &mut review::Panel,
    path: &Path,
    info: &Inspection,
) {
    let t = &info.timing;
    if needs_review(info) {
        ui.colored_label(ui.visuals().warn_fg_color, summary(info));
    }
    track(ui, "视频", &t.video);
    track(ui, "音频", &t.audio);
    ui.horizontal_wrapped(|ui| {
        if let Some(rate) = t.audio_rate {
            ui.label(format!("AAC {rate} Hz"));
        }
        if let Some(fps) = t.estimated_video_fps {
            ui.label(format!("视频按 {fps} fps 估算尾帧"));
        }
        if let Some(delta) = t.tail_us() {
            ui.strong(format!(
                "音频结束 − 视频结束 {:+.2} ms",
                delta as f64 / 1000.
            ));
        }
    });
    ui.weak("仅统计完整片段的时间戳。视频包间隔达到 100 ms，或音频包间隔比正常值多出 2 ms 以上时会提示。尾差允许一包 AAC 填充及 2 ms 取整误差，不能据此判断静音或口型同步。");
    ui.horizontal_wrapped(|ui| {
        if ui
            .small_button("复制时间戳报告")
            .on_hover_text("仅含格式、字节数、包数和时间数据")
            .clicked()
        {
            ui.ctx().copy_text(report(info));
        }
        if info.container == Container::Mp4 && info.indexed {
            for (label, at) in navigation(t) {
                if let Some(at) = at
                    && ui.small_button(label).clicked()
                {
                    review.open(ui.ctx(), path, Some(samples(at)));
                }
            }
        }
    });
}

fn report(info: &Inspection) -> String {
    serde_json::json!({"schema":"orange.recording-timing.v1","inspection":info,
        "tail_us":info.timing.tail_us(),"unusual_tail":info.timing.unusual_tail(),
        "needs_review":needs_review(info)})
    .to_string()
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    Expired,
    Unavailable,
    Inspected {
        inspection: Box<Inspection>,
        tail_us: Option<i64>,
        unusual_tail: bool,
        size_changed: bool,
    },
}

#[derive(Serialize)]
struct Row {
    segment: usize,
    closed: bool,
    needs_review: bool,
    #[serde(flatten)]
    outcome: Outcome,
}

struct Job {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Row>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(in crate::history) struct Batch {
    job: Option<Job>,
    rows: Vec<Row>,
    only_issues: bool,
    stopped: bool,
}

impl Batch {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, ctx: egui::Context, parts: &[RecordingFile]) {
        *self = Self::default();
        let sources: Vec<_> = parts
            .iter()
            .map(|p| {
                (
                    (!p.expired).then(|| PathBuf::from(&p.path)),
                    p.complete,
                    p.bytes,
                )
            })
            .collect();
        let (tx, rx) = mpsc::sync_channel(8);
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            cancel: cancel.clone(),
            rx,
        });
        std::thread::spawn(move || {
            let cancelled = || cancel.load(Ordering::Relaxed);
            for (index, (source, closed, expected)) in sources.into_iter().enumerate() {
                if cancelled() {
                    break;
                }
                let (outcome, needs_review) = match source {
                    None => (Outcome::Expired, false),
                    Some(path) => match inspect_cancellable(&path, cancelled) {
                        Err(_) => (Outcome::Unavailable, true),
                        Ok(info) => {
                            let size_changed = closed && expected != info.file_bytes;
                            let check = !closed || size_changed || needs_review(&info);
                            (
                                Outcome::Inspected {
                                    tail_us: info.timing.tail_us(),
                                    unusual_tail: info.timing.unusual_tail(),
                                    size_changed,
                                    inspection: Box::new(info),
                                },
                                check,
                            )
                        }
                    },
                };
                if cancelled()
                    || tx
                        .send(Row {
                            segment: index + 1,
                            closed,
                            needs_review,
                            outcome,
                        })
                        .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            }
            drop(tx);
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, total: usize) {
        let Some(job) = &self.job else { return };
        loop {
            match job.rx.try_recv() {
                Ok(row) => self.rows.push(row),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.stopped = self.rows.len() != total;
                    break;
                }
            }
        }
    }

    fn report(&self, total: usize) -> String {
        serde_json::json!({"schema":"orange.session-timing.v1","total":total,
            "complete":self.rows.len()==total,"segments":self.rows})
        .to_string()
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, parts: &[RecordingFile], enabled: bool) {
        let total = parts.len();
        self.poll(total);
        ui.horizontal_wrapped(|ui| {
            if self.running() {
                ui.spinner();
                ui.label(format!("本场检查 {}/{total}", self.rows.len()));
                if ui.small_button("取消检查").clicked() {
                    self.job = None;
                    self.stopped = true;
                }
            } else if ui
                .add_enabled(enabled, egui::Button::new("检查本场全部分段"))
                .on_hover_text("逐个读取本场原始录像，跳过已清理的分段，不改变录像文件。")
                .clicked()
            {
                self.start(ui.ctx().clone(), parts);
            }
            if self.stopped {
                ui.weak("检查中断，仅显示已完成的分段。");
            }
            if !self.rows.is_empty() {
                if !self.running() && ui.small_button("复制本场检查报告").clicked() {
                    ui.ctx().copy_text(self.report(total));
                }
                ui.checkbox(&mut self.only_issues, "只看需复查分段");
            }
        });
        if !self.rows.is_empty() {
            let expired = self
                .rows
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Expired))
                .count();
            let errors = self
                .rows
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Unavailable))
                .count();
            let issues = self.rows.iter().filter(|r| r.needs_review).count();
            ui.label(format!(
                "已读取 {} · 跳过已清理 {expired} · 需复查 {issues}（含无法读取 {errors}）",
                self.rows.len() - expired - errors
            ));
            ui.weak("每段独立计算，不把暂停、切段或重连之间的时间计为缺口。");
        }
    }

    pub fn visible(&self, index: usize) -> bool {
        !self.only_issues || self.rows.get(index).is_some_and(|r| r.needs_review)
    }

    pub fn result(&self, ui: &mut egui::Ui, index: usize, path: &Path, review: &mut review::Panel) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        match &row.outcome {
            Outcome::Expired => {}
            Outcome::Unavailable => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "无法读取，请确认录像已停止写入且文件仍在原处。",
                );
            }
            Outcome::Inspected {
                inspection,
                size_changed,
                ..
            } => {
                if *size_changed {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "文件大小与场次记录不符，请确认文件版本。",
                    );
                }
                let label = if row.needs_review {
                    "需复查"
                } else {
                    "查看时间戳"
                };
                ui.collapsing(format!("{label} · {}", summary(inspection)), |ui| {
                    ui.label(format!(
                        "视频 {} 帧 · 音频 {} 包 · 不完整尾部 {} 字节",
                        inspection.frames,
                        inspection.audio_packets,
                        inspection.discarded()
                    ));
                    detail(ui, review, path, inspection);
                });
            }
        }
    }
}
