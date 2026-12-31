use super::*;
use eframe::egui;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Default)]
struct Progress {
    percent: u8,
    frame: Option<egui::ColorImage>,
}
struct Job {
    stop: Arc<AtomicBool>,
    view: Arc<Mutex<Progress>>,
    done: mpsc::Receiver<Result<Sample>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(crate) struct Panel {
    visible: bool,
    dismiss: bool,
    folder: Option<PathBuf>,
    options: Options,
    job: Option<Job>,
    media: Option<media::Panel>,
    sample: Option<Sample>,
    picture: Option<egui::TextureHandle>,
    note: String,
}
impl Panel {
    pub(crate) fn open(&mut self) {
        self.visible = true;
    }
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }
    fn start(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        self.note.clear();
        self.sample = None;
        self.picture = None;
        let base = self.folder.clone().unwrap_or_else(std::env::temp_dir);
        let options = self.options;
        let (tx, done) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let view = Arc::new(Mutex::new(Progress::default()));
        self.job = Some(Job {
            stop: stop.clone(),
            view: view.clone(),
            done,
        });
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = executable().and_then(|exe| {
                run(&exe, options, &base, &stop, |percent, image| {
                    let mut state = view.lock().unwrap();
                    state.percent = percent;
                    if let Some(img) = image {
                        state.frame = Some(egui::ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            img.as_raw(),
                        ));
                    }
                    drop(state);
                    ctx.request_repaint();
                })
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, ctx: &egui::Context) -> u8 {
        let Some(job) = &self.job else { return 0 };
        let mut state = job.view.lock().unwrap();
        let percent = state.percent;
        if let Some(frame) = state.frame.take() {
            if let Some(tex) = &mut self.picture {
                tex.set(frame, egui::TextureOptions::LINEAR);
            } else {
                self.picture =
                    Some(ctx.load_texture("local-trial", frame, egui::TextureOptions::LINEAR));
            }
        }
        drop(state);
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                return percent;
            }
            Err(_) => Err("试录任务中断，请重新检查程序安装".into()),
        };
        let cancelled = job.stop.load(Ordering::Acquire);
        self.job = None;
        self.picture = None;
        if cancelled {
            self.note = CANCELLED.into();
        } else {
            match result {
                Ok(sample) => self.sample = Some(sample),
                Err(e) => self.note = e,
            }
        }
        if self.dismiss {
            *self = Self::default();
        }
        100
    }
    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.label(
            "用彩条画面和同步提示音录制 MP4，自动回读检测音画偏差。测试音只写入文件，不播放。",
        );
        ui.weak("不读取现有房间，不启用摄像头或麦克风，不连接平台或模型。试录会占用编码资源，请避开正式播出。");
        ui.checkbox(&mut self.options.dual, "同时试推横竖屏到本机");
        if self.options.dual {
            ui.weak("两路 RTMP 只发往本机。逐份检查收流录像的音画和时间戳。下方画幅用于主录像。");
            ui.horizontal_wrapped(|ui| {
                ui.label("重连演练");
                ui.selectable_value(&mut self.options.reconnect, None, "不重连");
                ui.selectable_value(
                    &mut self.options.reconnect,
                    Some(Canvas::Landscape),
                    "重连横屏",
                );
                ui.selectable_value(
                    &mut self.options.reconnect,
                    Some(Canvas::Portrait),
                    "重连竖屏",
                );
            });
            if self.options.reconnect.is_some() {
                ui.weak("试录延长到 22 秒。第 11 秒重连所选线路一次，检查另一路和主录像是否连续。共生成四份临时录像。");
            }
        } else {
            self.options.reconnect = None;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label("画幅");
            crate::production::canvas(ui, &mut self.options.canvas);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("分辨率");
            for r in Resolution::ALL {
                ui.selectable_value(
                    &mut self.options.resolution,
                    r,
                    format!("{}p", r.short_edge()),
                );
            }
            ui.separator();
            for r in [Rate::Fps25, Rate::Fps30] {
                ui.selectable_value(&mut self.options.rate, r, format!("{} fps", r.fps()));
            }
        });
        ui.weak(self.options.profile().description());
        ui.horizontal_wrapped(|ui| {
            if ui.button("选择试录目录").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.folder = Some(dir);
            }
            if self.folder.is_some() && ui.button("改用临时目录").clicked() {
                self.folder = None;
            }
        });
        if let Some(dir) = &self.folder {
            ui.label(dir.display().to_string());
        } else {
            ui.weak("当前使用系统临时目录。可选择计划使用的录像磁盘。");
        }
        ui.weak("试录不写入场次历史。需要保留时，请在关闭前另存样片或报告。");
        ui.horizontal_wrapped(|ui| {
            if ui.button("开始本机试录").clicked() {
                self.start(ui.ctx());
            }
            if ui
                .button("检查素材解码")
                .on_hover_text(
                    "单独检查内置 MP4、MP3、M4A 和 WAV 样本。不会打开设备、播放声音或启动录制。",
                )
                .clicked()
            {
                self.media = Some(media::Panel::start(ui.ctx()));
            }
        });
    }
    fn progress(&self, ui: &mut egui::Ui, percent: u8, job: &Job) {
        if let Some(tex) = &self.picture {
            ui.horizontal(|ui| {
                let size = tex.size_vec2();
                let scale = (ui.available_width() / size.x).min(210. / size.y).min(1.);
                ui.image((tex.id(), size * scale));
            });
        }
        let label = match percent {
            0..=7 => "检查目录和编码器",
            8..=9 => "启动本机媒体进程",
            45..=79 if self.options.reconnect.is_some() => "重连演练 · 继续录制两路信号",
            10..=79 => "试录测试信号",
            80..=82 => "完成录像分段",
            _ => "回读画面与声音",
        };
        ui.add(egui::ProgressBar::new(f32::from(percent) / 100.).text(label));
        if job.stop.load(Ordering::Acquire) {
            ui.label("正在停止并清理临时文件…");
        } else if ui.button("取消试录").clicked() {
            job.stop.store(true, Ordering::Release);
        }
    }
    fn summary(&mut self, ui: &mut egui::Ui) {
        let sample = self.sample.as_ref().unwrap();
        let r = &sample.report;
        let sync = &r["sync"];
        if let Some(reason) = sample.issue {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        } else {
            ui.heading("本机试录通过");
        }
        ui.label(format!(
            "{} · {}",
            self.options.canvas.label(),
            self.options.profile().description()
        ));
        let number = |v: &Value| v.as_f64().unwrap_or_default();
        egui::Grid::new("trial-summary")
            .striped(true)
            .show(ui, |ui| {
                for (label, value) in [
                    (
                        "样片",
                        format!(
                            "{:.2} 秒 · {:.2} MiB",
                            number(&sync["duration_ms"]) / 1000.,
                            number(&r["recording_bytes"]) / 1048576.
                        ),
                    ),
                    (
                        "节目平均帧率",
                        format!(
                            "{:.2} fps · {} 次采样",
                            number(&r["mean_fps"]),
                            r["fps_samples"].as_array().map_or(0, Vec::len)
                        ),
                    ),
                    (
                        "音画绝对偏差 P95",
                        format!("{:.2} ms", number(&sync["abs_p95_ms"])),
                    ),
                    (
                        "同步事件",
                        format!(
                            "{} 对 · 缺少 {} 对",
                            sync["pairs"].as_array().map_or(0, Vec::len),
                            sync["missing"]
                        ),
                    ),
                    ("最长单次写盘", format!("{} ms", r["max_write_ms"])),
                ] {
                    ui.label(label);
                    ui.strong(value);
                    ui.end_row();
                }
            });
        if let Ok(work) = serde_json::from_value::<FrameWork>(r["frame_work"].clone())
            && work.frames > 0
        {
            let average = |us: u64| us as f64 / work.frames as f64 / 1000.;
            ui.collapsing("每帧处理耗时", |ui| {
                ui.label(format!(
                    "统计 {} 帧 · 超出单帧时间 {} 帧 · 最长 {:.1} ms",
                    work.frames,
                    work.over_budget,
                    work.peak_us as f64 / 1000.
                ));
                ui.label(format!(
                    "平均输入与音频 {:.2} ms · 合成与预览 {:.2} ms · 编码与分发 {:.2} ms",
                    average(work.inputs_us),
                    average(work.composition_us),
                    average(work.publish_us)
                ));
                ui.weak(
                    "统计到最后一次帧率上报，不含等待下一帧的时间。耗时超出单帧预算不等于丢帧。",
                );
            });
        }
        if r["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "试写检查有提醒，正式录制前请复核磁盘空间和输出设置。",
            );
        }
        ui.weak("仅验证本机和合成信号。真实设备、公网、平台观看和长时间运行需另外检查。");
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            for movie in [true, false] {
                let (label, name, ext) = if movie {
                    ("另存样片", "Orange-test.mp4", "mp4")
                } else {
                    ("保存报告", "Orange-test.json", "json")
                };
                if ui.button(label).clicked()
                    && let Some(mut path) = rfd::FileDialog::new()
                        .add_filter(label, &[ext])
                        .set_file_name(name)
                        .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension(ext);
                    }
                    let result = if movie {
                        sample.save_movie(&path)
                    } else {
                        save_report(&path, r)
                    };
                    self.note =
                        result.map_or_else(|e| e, |()| format!("已保存 {}", path.display()));
                }
            }
            again = ui.button("重新选择规格").clicked();
        });
        if !sample.received.is_empty() {
            ui.separator();
            ui.strong("双路本机回环");
            for capture in &sample.received {
                let data = &capture.report;
                let state = if capture.passed {
                    "通过"
                } else {
                    "需检查"
                };
                ui.group(|ui| {
                    ui.label(format!(
                        "{} · {state} · 重试 {} · 跳帧 {} · 积压丢包 {}",
                        capture.canvas.label(),
                        data["retries"],
                        data["skipped_frames"],
                        data["lagged_packets"]
                    ));
                    if let Some(gap) = data["gap_ms"].as_u64() {
                        ui.label(format!("重连至恢复发送 {gap} ms · 跳帧含等待关键帧"));
                    }
                    for (i, file) in capture.files.iter().enumerate() {
                        let (part, tag) = if capture.files.len() == 1 {
                            (data, "")
                        } else {
                            (
                                &data["segments"][i],
                                if i == 0 { "重连前" } else { "重连后" },
                            )
                        };
                        ui.label(format!(
                            "{tag}{} 帧 · {} 对 · 缺失 {} 对 · P95 {:.2} ms",
                            part["frames"],
                            part["pairs"],
                            part["missing"],
                            number(&part["abs_p95_ms"])
                        ));
                        ui.weak(format!(
                            "最长包间隔 · 视频 {:.2} ms · 音频 {:.2} ms",
                            number(&part["longest_video_interval_us"]) / 1000.,
                            number(&part["longest_audio_interval_us"]) / 1000.
                        ));
                        let name = received_path(Path::new("Orange"), capture.canvas, i);
                        if ui
                            .button(format!("另存{}{tag}收流样片", capture.canvas.label()))
                            .clicked()
                            && let Some(mut path) = rfd::FileDialog::new()
                                .add_filter("MP4", &["mp4"])
                                .set_file_name(name.to_string_lossy())
                                .save_file()
                        {
                            if path.extension().is_none() {
                                path.set_extension("mp4");
                            }
                            let result = save(&path, |out| {
                                io::copy(&mut File::open(file)?, out)?;
                                Ok(())
                            });
                            self.note = result
                                .map_or_else(|e| e, |()| format!("已保存 {}", path.display()));
                        }
                    }
                });
            }
        }
        if again {
            self.sample = None;
            self.note.clear();
        }
    }
    fn content(&mut self, ui: &mut egui::Ui, percent: u8) {
        if let Some(media) = &mut self.media {
            if !media.show(ui) {
                self.media = None;
            }
            return;
        }
        if let Some(job) = &self.job {
            self.progress(ui, percent, job);
        } else if self.sample.is_some() {
            self.summary(ui);
        } else {
            self.settings(ui);
        }
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
        if self.job.is_none() {
            ui.separator();
            ui.strong("准备自己的节目");
            ui.label("在独立场景制作添加画面和声音，检查横竖屏预览。打开「录制与推流」，先只录制，再添加推流目标。");
            ui.weak("角色、对话模型和节目麦克风均可选。使用虚拟主持时，请先选好角色，在本场启用主持并检查监听设备。");
        }
    }
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        if let Some(media) = &mut self.media {
            media.poll(ctx);
            if self.dismiss && !media.running() {
                *self = Self::default();
                return;
            }
        }
        let percent = self.poll(ctx);
        if !self.visible {
            return;
        }
        let mut open = true;
        egui::Window::new("快速开始 · 本机试录")
            .open(&mut open)
            .collapsible(false)
            .default_width(485.)
            .vscroll(true)
            .show(ctx, |ui| self.content(ui, percent));
        let leave = ctx.input(|i| i.viewport().close_requested());
        if !open || leave {
            if let Some(media) = &self.media
                && media.running()
            {
                self.dismiss = true;
                media.cancel();
                if leave {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            } else if let Some(job) = &self.job {
                self.dismiss = true;
                job.stop.store(true, Ordering::Release);
                if leave {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            } else {
                *self = Default::default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, Pos2};
    fn draw(p: &mut Panel, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(860., 730.),
                )),
                ..Default::default()
            },
            |ctx| p.show(ctx),
        )
    }
    fn click(p: &mut Panel, ctx: &Context, label: &str) {
        draw(p, ctx, vec![]);
        let frame = draw(p, ctx, vec![]);
        let pos = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}: {}", p.note));
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(p, ctx, vec![Event::PointerMoved(pos), click(true)]);
        draw(p, ctx, vec![click(false)]);
    }
    #[test]
    fn media_check_runs_and_returns_without_starting_output() {
        let mut p = Panel::default();
        p.open();
        let ctx = Context::default();
        click(&mut p, &ctx, "检查素材解码");
        assert!(p.media.is_some());
        let until = Instant::now() + Duration::from_secs(65);
        loop {
            let output = draw(&mut p, &ctx, vec![]);
            assert!(p.sample.is_none() && p.job.is_none());
            if !p.media.as_ref().unwrap().running() {
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                        _ => None,
                    })
                    .collect();
                for title in [
                    "四种内置样本均已通过",
                    "MP4",
                    "MP3",
                    "M4A",
                    "WAV",
                    "保存解码报告",
                ] {
                    assert!(labels.contains(&title), "{labels:?}");
                }
                break;
            }
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(15));
        }
        click(&mut p, &ctx, "返回试录设置");
        assert!(p.media.is_none() && p.job.is_none() && p.sample.is_none());
    }

    #[test]
    fn opening_and_editing_preferences_never_starts_a_trial() {
        let mut p = Panel::default();
        p.open();
        let ctx = Context::default();
        click(&mut p, &ctx, Canvas::Portrait.label());
        click(&mut p, &ctx, "30 fps");
        assert_eq!(p.options.canvas, Canvas::Portrait);
        assert_eq!(p.options.rate, Rate::Fps30);
        assert!(!p.options.dual);
        click(&mut p, &ctx, "同时试推横竖屏到本机");
        assert!(p.options.dual);
        click(&mut p, &ctx, "重连横屏");
        assert_eq!(p.options.reconnect, Some(Canvas::Landscape));
        click(&mut p, &ctx, "同时试推横竖屏到本机");
        assert!(p.options.reconnect.is_none());
        assert!(p.job.is_none() && p.sample.is_none());
    }
    #[test]
    #[ignore = "release media worker, isolated trial folder, internal test bars only"]
    fn quick_start_records_reports_and_cancels() {
        exercise(false, false);
    }

    #[test]
    #[ignore = "packaged worker, two local RTMP receivers and temporary recordings"]
    fn dual_trial_runs_and_cancels_through_the_desk() {
        exercise(true, false);
    }

    #[test]
    #[ignore = "packaged worker and two loopback receivers, one controlled reconnect"]
    fn reconnect_trial_runs_and_cancels_through_the_desk() {
        exercise(true, true);
    }

    fn exercise(dual: bool, reconnect: bool) {
        assert!(std::env::var_os("ORANGE_TEST_MEDIA_WORKER").is_some());
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("本机测试 with spaces");
        fs::create_dir(&folder).unwrap();
        let ctx = Context::default();
        let mut p = Panel {
            visible: true,
            folder: Some(folder.clone()),
            ..Default::default()
        };
        for cancel in [true, false] {
            if p.options.dual != dual {
                click(&mut p, &ctx, "同时试推横竖屏到本机");
            }
            assert_eq!(p.options.dual, dual);
            if reconnect && p.options.reconnect.is_none() {
                click(&mut p, &ctx, "重连竖屏");
            }
            assert_eq!(p.options.reconnect, reconnect.then_some(Canvas::Portrait));
            click(&mut p, &ctx, "开始本机试录");
            assert!(p.job.is_some());
            let until = Instant::now() + Duration::from_secs(75);
            let mut live = false;
            while p.job.is_some() {
                draw(&mut p, &ctx, vec![]);
                if !live
                    && p.picture.is_some()
                    && (!reconnect || p.job.as_ref().unwrap().view.lock().unwrap().percent >= 50)
                {
                    live = true;
                    if cancel {
                        click(&mut p, &ctx, "取消试录");
                    }
                }
                assert!(Instant::now() < until, "trial hung");
                thread::sleep(Duration::from_millis(35));
            }
            assert!(live, "{}", p.note);
            if cancel {
                assert!(p.sample.is_none());
                assert_eq!(p.note, CANCELLED);
            } else {
                let sample = p
                    .sample
                    .as_ref()
                    .unwrap_or_else(|| panic!("missing recording: {}", p.note));
                assert_eq!(sample.received.len(), if dual { 2 } else { 0 });
                assert_eq!(sample.report["target_count"], sample.received.len());
                assert_eq!(sample.report["external_target_count"], 0);
                for capture in &sample.received {
                    assert!(
                        capture.passed && capture.files.iter().all(|f| f.is_file()),
                        "{}",
                        capture.report
                    );
                    let count = if reconnect && capture.canvas == Canvas::Portrait {
                        2
                    } else {
                        1
                    };
                    assert_eq!(capture.report["connections"], count);
                    assert_eq!(capture.files.len(), count);
                    assert_eq!(capture.report["retries"], 0);
                }
                if dual {
                    let text = sample.report.to_string();
                    for private in [
                        "127.0.0.1",
                        "stream_key",
                        "control_token",
                        "本机测试",
                        "target-1",
                        "session_id",
                    ] {
                        assert!(!text.contains(private));
                    }
                    eprintln!("Dual desktop evidence {}", sample.report["loopback"]);
                }
                assert!(sample.issue.is_none(), "{:?}", sample.issue);
                let saved = tmp.path().join("sample.mp4");
                sample.save_movie(&saved).unwrap();
                assert!(sample.save_movie(&saved).is_err());
                assert!(fs::metadata(&saved).unwrap().len() > 0);
                click(&mut p, &ctx, "重新选择规格");
            }
            assert!(folder.read_dir().unwrap().next().is_none());
        }
    }
}
