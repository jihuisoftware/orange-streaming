//! Team-only diagnostics. The CSV is a full database snapshot even when
//! the UI shows just a subset of the execution and resource history.
use eframe::egui;
use orange_program::output_minutes::{Report, Summary};
use orange_program::{output_minutes::video::Video, viewing::SEND_PROGRESS_MS};
use std::{
    sync::mpsc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn peak(value: Option<i64>, age: Option<i64>) -> String {
    match (value, age) {
        (Some(n), Some(ms)) => format!("队列峰值 {n} 包 · 最长排队 {ms} ms"),
        _ => "无出队采样".into(),
    }
}
pub(super) fn summary(ui: &mut egui::Ui, s: Option<&Summary>) {
    let Some(s) = s else {
        ui.weak("本代没有可用的目标发送质量记录");
        return;
    };
    ui.label(format!(
        "发送质量 · {} 个分钟区间 · 跳过 {} 帧 · 队列溢出丢失 {} 包 · 重试 {} 次",
        s.minutes, s.skipped, s.lagged, s.retries
    ));
    ui.weak(peak(s.peak, s.oldest_ms));
    if let Some(rise) = s.longest_queue_rise {
        ui.weak(format!(
            "队列连续上升最长的一段 · 目标 {} · 第 {} 至 {} 分钟 · 平均 {:.3} → {:.3} 包",
            rise.destination,
            rise.first_minute + 1,
            rise.last_minute + 1,
            rise.initial_mean,
            rise.final_mean
        ));
    }
    if let Some(fps) = s.min_send_fps {
        ui.weak(format!(
            "最低区间发送帧率 {fps:.2} fps · 只计首尾视频帧相隔至少 5 秒的区间"
        ));
    }
    if let Some(ms) = s.max_video_gap_ms {
        let label = if s.video.is_empty() {
            "同一分钟内最长视频帧发送间隔"
        } else {
            "最长视频帧发送间隔"
        };
        ui.weak(format!("{label} {ms} ms"));
    }
    if !s.video.is_empty() {
        ui.collapsing("逐路视频帧间隔", |ui| {
            for v in &s.video {
                ui.label(format!(
                    "目标 {} · {}",
                    v.destination,
                    v.max_gap_ms
                        .map(|ms| format!("最长间隔 {ms} ms"))
                        .unwrap_or_else(|| "没有相邻帧记录".to_owned())
                ));
                if let Some(gap) = v.longest_boundary {
                    ui.weak(format!(
                        "最长跨分钟间隔 {} ms · 本代第 {:.3} 至 {:.3} 秒",
                        gap.duration_ms,
                        gap.from_ms as f64 / 1000.,
                        gap.to_ms as f64 / 1000.
                    ));
                }
                if v.quiet_ms > SEND_PROGRESS_MS {
                    ui.colored_label(ui.visuals().warn_fg_color, quiet(v));
                }
            }
            ui.weak("只连接同一执行代次内连续、已收尾的分钟与后续记录。未再收到视频帧的尾段单列。");
        });
    }
    if s.missing != 0 || s.open != 0 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "缺少 {} 个分钟区间 · {} 个区间尚未收尾，数据可能不完整",
                s.missing, s.open
            ),
        );
    }
}

fn quiet(video: &Video) -> String {
    if video.last_frame_ms.is_some() {
        format!(
            "目标 {} · 截至采样时已 {:.1} 秒没有新视频帧",
            video.destination,
            video.quiet_ms as f64 / 1000.
        )
    } else {
        format!(
            "目标 {} · 连续观测 {:.1} 秒尚未见视频帧",
            video.destination,
            video.quiet_ms as f64 / 1000.
        )
    }
}
pub(super) fn live(ui: &mut egui::Ui, report: Option<&Report>, video: &[Video]) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let Some(report) = report.filter(|r| r.fresh(now)) else {
        ui.weak("暂无新的发送质量读数");
        return;
    };
    let m = &report.current;
    for v in video.iter().filter(|v| v.quiet_ms > SEND_PROGRESS_MS) {
        ui.colored_label(ui.visuals().warn_fg_color, quiet(v));
    }
    ui.collapsing("本分钟各路发送质量", |ui| {
        ui.weak(format!(
            "本代第 {} 分钟 · 已记录 {:.1} 秒 · 仅反映节点发送情况",
            m.minute + 1,
            m.duration_ms as f64 / 1000.
        ));
        for (i, l) in m.lanes.iter().enumerate() {
            ui.label(format!(
                "目标 {} · {} · {} 帧 · {} 字节",
                i + 1,
                l.id,
                l.frames,
                l.bytes
            ));
            if let Some(fps) = l.send_fps() {
                ui.weak(format!(
                    "发送 {fps:.2} fps · 目标 {} fps · 距末帧 {} ms",
                    l.target_fps,
                    m.duration_ms.saturating_sub(l.last_video_ms.unwrap_or(0))
                ));
            }
            if let Some(gap) = video.get(i).and_then(|v| v.longest_boundary)
                && gap.duration_ms > SEND_PROGRESS_MS
            {
                ui.weak(format!("本代最长跨分钟视频帧间隔 {} ms", gap.duration_ms));
            }
            if let Some(mean) = l.mean_queue() {
                ui.weak(format!(
                    "队列平均 {mean:.2} 包 · 峰值 {} 包 · 最长排队 {} ms",
                    l.queue_peak, l.max_age_ms
                ));
            } else {
                ui.weak("无出队采样");
            }
            let colour = if l.skipped_frames > 0 || l.lagged_packets > 0 || l.retries > 0 {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(
                colour,
                format!(
                    "跳过 {} 帧 · 队列溢出丢失 {} 包 · 重试 {} 次",
                    l.skipped_frames, l.lagged_packets, l.retries
                ),
            );
        }
    });
}

#[derive(Default)]
pub(super) struct Export {
    job: Option<mpsc::Receiver<Result<(), String>>>,
    show: Option<i64>,
    notice: String,
}
impl Export {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, base: &str, token: &str, id: i64) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(300))
                }
                result => {
                    self.job = None;
                    self.notice = match result {
                        Ok(Ok(())) => "本场发送质量与媒体进程资源已导出".into(),
                        Ok(Err(e)) => e,
                        Err(_) => "导出中断".into(),
                    };
                }
            }
        }
        if ui
            .add_enabled(
                self.job.is_none(),
                egui::Button::new("导出本场逐分钟质量 CSV"),
            )
            .clicked()
            && let Some(file) = rfd::FileDialog::new()
                .set_file_name(format!("orange-quality-{id}.csv"))
                .save_file()
        {
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            self.show = Some(id);
            self.notice = "正在导出…".into();
            let (base, token, ctx) = (base.to_owned(), token.to_owned(), ui.ctx().clone());
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "无法启动导出".to_string())
                    .and_then(|rt| rt.block_on(download(&base, &token, id, &file)));
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if self.show == Some(id) {
            ui.label(&self.notice);
        }
        ui.weak("含本场所有执行代次。目标编号按线路配置顺序排列。同一分钟的进程资源只计一次。");
    }
}

pub(super) async fn download(
    base: &str,
    token: &str,
    id: i64,
    path: &std::path::Path,
) -> Result<(), String> {
    super::billing::csv(
        base,
        token,
        "/v1/team/quality.csv",
        serde_json::json!({"show":id}),
        path,
        Some(id),
    )
    .await
}

#[test]
fn live_warning_expires_with_its_sample_and_distinguishes_startup() {
    use orange_program::output_minutes::Minute;
    let ctx = egui::Context::default();
    let mut video = Video {
        destination: 2,
        quiet_ms: 4700,
        ..Default::default()
    };
    let mut report = Report {
        observed_at_ms: 1,
        current: Minute {
            minute: 1,
            duration_ms: 700,
            closed: false,
            lanes: vec![],
        },
        previous: None,
    };
    let draw = |r: &Report, v: &Video| {
        ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| live(ui, Some(r), std::slice::from_ref(v)));
        })
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
    };
    let stale = draw(&report, &video);
    assert!(stale.contains("暂无新的发送质量读数") && !stale.contains("4.7"));
    report.observed_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(draw(&report, &video).contains("尚未见视频帧"));
    video.last_frame_ms = Some(56000);
    assert!(draw(&report, &video).contains("4.7 秒没有新视频帧"));
    video.quiet_ms = 23;
    assert!(!draw(&report, &video).contains("没有新视频帧"));
}
#[test]
fn missing_queue_is_not_a_measured_zero() {
    assert!(peak(None, None).contains("无出队"));
    assert!(peak(Some(0), Some(0)).contains("峰值 0"));
}
