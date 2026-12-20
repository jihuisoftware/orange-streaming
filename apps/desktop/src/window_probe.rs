//! Exercise the native window capture path with an isolated colour-bar window.
//! Never open a room, output device, camera or user document.
use crate::production::{monitor, worker::Run};
use eframe::egui;
use orange_capture::{Inputs, Scope};
use orange_program::scene::capture::Target;
use orange_program::{canvas::Canvas, signal::TestPattern};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Report {
    version: String,
    os: String,
    arch: String,
    before: Option<[u32; 2]>,
    after: Option<[u32; 2]>,
    motion_px: [u32; 2],
    samples: [u32; 2],
    elapsed_ms: u64,
    shared: bool,
    detached_ms: u64,
    background_frames: u32,
    reattached: bool,
    released: bool,
    error: Option<String>,
}
impl Report {
    fn passed(&self) -> bool {
        self.released
            && self.shared
            && self.reattached
            && self.detached_ms >= 700
            && self.background_frames >= 2
            && self.error.is_none()
            && self.before.zip(self.after).is_some_and(|(first, last)| {
                resized(first, last)
                    && [first, last]
                        .iter()
                        .enumerate()
                        .all(|(i, size)| self.samples[i] >= 3 && self.motion_px[i] >= size[0] / 5)
            })
    }
    fn summary(&self) -> String {
        if self.passed() {
            let [w, h] = self.before.unwrap();
            let [x, y] = self.after.unwrap();
            format!("自检通过 · {w} × {h} → {x} × {y} · 共享、重接及释放正常")
        } else {
            format!(
                "自检未通过 · {}",
                self.error.as_deref().unwrap_or("窗口画面或尺寸不符合预期")
            )
        }
    }
}
fn resized(before: [u32; 2], after: [u32; 2]) -> bool {
    after[0] > before[0] + before[0] / 8 && after[1] > before[1] + before[1] / 8
}
fn marker(frame: &image::RgbaImage) -> Option<u32> {
    let (w, h) = frame.dimensions();
    if w < 160 || h < 90 {
        return None;
    }
    let bars = [
        [225, 225, 225],
        [225, 225, 16],
        [16, 225, 225],
        [16, 225, 16],
        [225, 16, 225],
        [225, 16, 16],
        [16, 16, 225],
        [16, 16, 16],
    ];
    for (n, expected) in bars.into_iter().enumerate() {
        let sample = frame.get_pixel((2 * n as u32 + 1) * w / 16, h / 2).0;
        if sample
            .iter()
            .zip(expected)
            .any(|(&a, b)| a.abs_diff(b) > 62)
        {
            return None;
        }
    }
    // Sample the sweep band at multiple heights to tolerate title bars and
    // shadows. Reject an incomplete or implausibly wide patch.
    for y in (h * 3 / 4..h * 94 / 100).step_by(4) {
        let mut count = 0u32;
        let mut sum = 0u64;
        for x in 0..w {
            let [r, g, b, _] = frame.get_pixel(x, y).0;
            if r > 195 && (60..165).contains(&g) && b < 60 {
                count += 1;
                sum += u64::from(x);
            }
        }
        if (w / 100..=w / 16).contains(&count) {
            return Some((sum / u64::from(count)) as u32);
        }
    }
    None
}

#[derive(Default)]
struct Sweep {
    size: Option<[u32; 2]>,
    last: Option<u32>,
    travel: u32,
    samples: u32,
}
impl Sweep {
    fn observe(&mut self, size: [u32; 2], x: u32) -> bool {
        if self.size != Some(size) {
            *self = Self {
                size: Some(size),
                ..Default::default()
            };
        }
        if self.last != Some(x) {
            if let Some(prev) = self.last {
                // The cursor wraps to zero every second. A jump over the seam
                // cannot be counted as a sweep across almost the entire window.
                let step = (size[0] - prev + x) % size[0];
                if step > size[0] / 2 {
                    self.samples = 0;
                    self.travel = 0;
                } else {
                    self.travel = self.travel.saturating_add(step);
                }
            }
            self.last = Some(x);
            self.samples += 1;
        }
        self.samples >= 3 && self.travel >= size[0] / 5
    }
}

type Scan = mpsc::Receiver<Result<orange_program::scene::capture::Target, &'static str>>;
struct Check {
    run: Run,
    scope: Scope,
    target: Target,
    origin: Option<u64>,
    remote_clock: Option<u64>,
    remote_marker: Option<u32>,
    detached: Option<(Instant, u64)>,
    detached_ms: u64,
    background_frames: u32,
    joined: bool,
}
impl Check {
    fn start(
        target: Target,
        input: &mut Inputs,
        ctx: &egui::Context,
    ) -> Result<Self, &'static str> {
        let exe = std::env::current_exe()
            .map_err(|_| "找不到采集程序")?
            .with_file_name(format!(
                "orange-media-worker{}",
                std::env::consts::EXE_SUFFIX
            ));
        let token = crate::production::nonce()?;
        let scope = Scope::new(&token, exe.clone());
        let run = Run::probe(exe, &token, &target, ctx.clone())?;
        input.sync_in([(1, target.clone())].into(), Some(&scope));
        Ok(Self {
            run,
            scope,
            target,
            origin: None,
            remote_clock: None,
            remote_marker: None,
            detached: None,
            detached_ms: 0,
            background_frames: 0,
            joined: false,
        })
    }
    fn observe(&mut self, local: Option<u64>) -> Result<bool, &'static str> {
        let state = self.run.state();
        if state.result.is_some() {
            return Err("后台节目进程已退出");
        }
        let s = &state.snapshot;
        let Some(remote) = s["scene"]["capture_instances"]["1"].as_u64() else {
            return Ok(false);
        };
        if s["source"] != "previewing"
            || !s["scene"]["capture_issues"]
                .as_object()
                .is_some_and(|v| v.is_empty())
        {
            return Ok(false);
        }
        if let Some(origin) = self.origin {
            if origin != remote || local.is_some_and(|id| id != origin) {
                return Err("预览和后台节目使用了不同的采集实例");
            }
        } else if let Some(local) = local {
            if local != remote {
                return Err("预览和后台没有共享同一来源");
            }
            self.origin = Some(local);
        }
        if let Some(at) = monitor::valid_sample(s, Canvas::Landscape, monitor::now())
            && self.remote_clock.is_none_or(|last| at > last)
            && let Some(frame) = monitor::image(s, Canvas::Landscape)
            && let Some(x) = marker(&frame)
        {
            if let Some((_, start)) = self.detached
                && at > start
                && self.remote_marker != Some(x)
            {
                self.background_frames += 1;
            }
            self.remote_marker = Some(x);
            self.remote_clock = Some(at);
        }
        Ok(self.origin.is_some() && self.remote_clock.is_some())
    }
    fn disconnect(&mut self, input: &mut Inputs) {
        *input = Inputs::default();
        self.detached = Some((Instant::now(), self.remote_clock.unwrap()));
    }
    fn reattach(&mut self, input: &mut Inputs) {
        if let Some((when, clock)) = self.detached
            && when.elapsed() >= Duration::from_millis(700)
            && self.background_frames >= 2
            && self.remote_clock.is_some_and(|at| at >= clock + 33600)
        {
            self.detached_ms = when.elapsed().as_millis() as u64;
            self.detached = None;
            input.sync_in([(1, self.target.clone())].into(), Some(&self.scope));
        }
    }
    fn release(self) -> Result<(), &'static str> {
        self.run.stop_and_wait()?;
        orange_capture::wait_for_video_shutdown(Duration::from_secs(4))?;
        self.scope
            .wait_released(&self.target, Duration::from_secs(5))
            .map_err(|_| "共享采集进程未及时释放")
    }
}
struct Completion {
    report: Report,
    check: Option<Check>,
}
struct Probe {
    title: String,
    start: Instant,
    input: Inputs,
    scan: Option<Scan>,
    bound: Option<Instant>,
    views: [Sweep; 2],
    resized: bool,
    texture: Option<egui::TextureHandle>,
    check: Option<Check>,
    done: Arc<Mutex<Option<Completion>>>,
    last_problem: Option<&'static str>,
    finished: bool,
}
impl Probe {
    fn finish(&mut self, ctx: &egui::Context, error: Option<&str>) {
        self.input = Inputs::default();
        self.finished = true;
        let check = self.check.take();
        if let Some(check) = &check {
            check.run.stop();
        }
        let report = Report {
            shared: check.as_ref().is_some_and(|c| c.origin.is_some()),
            detached_ms: check.as_ref().map_or(0, |c| c.detached_ms),
            background_frames: check.as_ref().map_or(0, |c| c.background_frames),
            reattached: check.as_ref().is_some_and(|c| c.joined),
            version: env!("CARGO_PKG_VERSION").into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            before: self.views[0].size,
            after: self.views[1].size,
            motion_px: self.views.each_ref().map(|v| v.travel),
            samples: self.views.each_ref().map(|v| v.samples),
            elapsed_ms: self.start.elapsed().as_millis() as u64,
            released: false,
            error: error.map(str::to_owned),
        };
        *self.done.lock().unwrap() = Some(Completion { report, check });
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    fn inspect(&mut self, ctx: &egui::Context) {
        if self.start.elapsed() < Duration::from_millis(600) {
            return;
        }
        if self.bound.is_none() {
            if self.scan.is_none() {
                let title = self.title.clone();
                let (tx, rx) = mpsc::channel();
                self.scan = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(orange_capture::own_test_window(&title));
                });
                return;
            }
            match self.scan.as_ref().unwrap().try_recv() {
                Ok(Ok(target)) => {
                    self.check = match Check::start(target, &mut self.input, ctx) {
                        Ok(check) => Some(check),
                        Err(e) => return self.finish(ctx, Some(e)),
                    };
                    self.bound = Some(Instant::now());
                    self.scan = None;
                }
                Ok(Err(e)) => return self.finish(ctx, Some(e)),
                Err(mpsc::TryRecvError::Empty)
                    if self.start.elapsed() < Duration::from_secs(75) =>
                {
                    return;
                }
                Err(_) => return self.finish(ctx, Some("等待授权或查询窗口超时")),
            }
        }
        let snap = self.input.sample();
        self.last_problem = snap.issues.get(&1).copied();
        if self
            .bound
            .is_some_and(|t| t.elapsed() > Duration::from_secs(18))
        {
            return self.finish(
                ctx,
                Some(
                    self.last_problem
                        .unwrap_or("未观察到完整色条、移动和缩放，请保持窗口可见再试"),
                ),
            );
        }
        let local = snap
            .frames
            .contains_key(&1)
            .then(|| snap.instances.get(&1).copied())
            .flatten();
        let Some(check) = &mut self.check else { return };
        match check.observe(local) {
            Err(e) => return self.finish(ctx, Some(e)),
            Ok(false) => return,
            Ok(true) => {}
        }
        if check.detached.is_some() {
            check.reattach(&mut self.input);
            return;
        }
        if local.is_none() {
            return;
        }
        if let Some(image) = snap.frames.get(&1)
            && let Some(x) = marker(image)
        {
            let size = [image.width(), image.height()];
            if check.detached_ms == 0 {
                if self.views[0].observe(size, x) {
                    check.disconnect(&mut self.input);
                }
            } else if !self.resized {
                check.joined = true;
                self.resized = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(800., 460.)));
            } else if self.views[0].size.is_some_and(|a| resized(a, size))
                && self.views[1].observe(size, x)
            {
                self.finish(ctx, None);
            }
        }
    }
}
impl eframe::App for Probe {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.finished {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
            self.finish(ctx, Some("已取消窗口自检"));
            return;
        }
        let pixels = TestPattern::default().preview(
            Canvas::Landscape,
            self.start.elapsed().as_millis() as u64 / 40 * 1920,
        );
        let image = egui::ColorImage::from_rgba_unmultiplied([320, 180], &pixels);
        let handle = match &mut self.texture {
            Some(tex) => {
                tex.set(image, egui::TextureOptions::NEAREST);
                tex
            }
            None => {
                self.texture
                    .insert(ctx.load_texture("probe", image, egui::TextureOptions::NEAREST))
            }
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.painter().image(
                    handle.id(),
                    r,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
                let mut banner = r;
                banner.max.y = banner.min.y + 34.;
                ui.painter()
                    .rect_filled(banner, 0., egui::Color32::from_rgb(21, 30, 44));
                let phase = if self.bound.is_none() {
                    "准备自检"
                } else if self.resized {
                    "3/3 · 重新接入后检查缩放"
                } else if self.check.as_ref().is_some_and(|c| c.detached.is_some()) {
                    "2/3 · 暂停预览，检查后台画面"
                } else {
                    "1/3 · 检查预览与节目共享"
                };
                ui.painter().text(
                    banner.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{phase}    仅采集此窗口 · Esc 取消"),
                    egui::FontId::proportional(15.),
                    egui::Color32::WHITE,
                );
            });
        self.inspect(ctx);
        ctx.request_repaint_after(Duration::from_millis(20));
    }
}

pub fn run(path: &Path) -> eframe::Result {
    if path.exists() {
        return Err(eframe::Error::AppCreation(
            "请使用新的自检报告文件名".into(),
        ));
    }
    let title = format!("Orange Streaming · 采集自检 · {}", std::process::id());
    let done = Arc::new(Mutex::new(None));
    let target = done.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(&title)
            .with_inner_size([580., 326.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orange Capture Check",
        options,
        Box::new(move |cc| {
            crate::install_fonts(&cc.egui_ctx);
            Ok(Box::new(Probe {
                title,
                start: Instant::now(),
                input: Default::default(),
                scan: None,
                bound: None,
                views: Default::default(),
                resized: false,
                texture: None,
                check: None,
                done: target,
                last_problem: None,
                finished: false,
            }))
        }),
    )?;
    let Completion { mut report, check } = done
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| eframe::Error::AppCreation("窗口未完成自检".into()))?;
    let released = match check {
        Some(c) => c.release(),
        None => orange_capture::wait_for_video_shutdown(Duration::from_secs(4)),
    };
    match released {
        Ok(()) => report.released = true,
        Err(e) => report.error = Some(e.into()),
    }
    let bytes =
        serde_json::to_vec_pretty(&report).map_err(|e| eframe::Error::AppCreation(e.into()))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| eframe::Error::AppCreation(e.into()))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| eframe::Error::AppCreation(e.into()))?;
    if !report.passed() {
        return Err(eframe::Error::AppCreation(report.summary().into()));
    }
    Ok(())
}

struct Job {
    child: Child,
    dir: tempfile::TempDir,
}
impl Job {
    fn start() -> std::io::Result<Self> {
        let dir = tempfile::tempdir()?;
        let child = Command::new(std::env::current_exe()?)
            .arg("--check-window")
            .arg(dir.path().join("result.json"))
            .stdin(Stdio::null())
            .spawn()?;
        Ok(Self { child, dir })
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[derive(Default)]
pub(crate) struct Panel {
    job: Option<Job>,
    result: Option<Report>,
    message: Option<String>,
}
impl Panel {
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(job) = &mut self.job {
            match job.child.try_wait() {
                Ok(None) => ui.ctx().request_repaint_after(Duration::from_millis(180)),
                status => {
                    let report = fs::read(job.dir.path().join("result.json"))
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Report>(&b).ok());
                    let ok = status.is_ok_and(|s| s.is_some_and(|v| v.success()));
                    self.message = Some(match &report {
                        Some(r) if ok || !r.passed() => r.summary(),
                        _ => "自检进程异常结束，请检查窗口和图形系统。".into(),
                    });
                    self.result = report.map(|mut r| {
                        if !ok && r.error.is_none() {
                            r.error = Some("工作台未正常退出".into());
                        }
                        r
                    });
                    self.job = None;
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if self.job.is_some() {
                ui.label("正在检查色条窗口，请保持可见，按 Esc 可取消。");
            } else if ui
                .button("窗口采集自检")
                .on_hover_text("会打开一个色条窗口，只采集该测试窗口。Mac 可能请求录屏权限。")
                .clicked()
            {
                self.result = None;
                self.message = None;
                match Job::start() {
                    Ok(job) => self.job = Some(job),
                    Err(e) => self.message = Some(format!("无法打开自检窗口。{e}")),
                }
            }
            if let Some(msg) = &self.message {
                ui.label(msg);
            }
            if let Some(report) = &self.result
                && ui.small_button("保存自检报告").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("window-check.json")
                    .save_file()
            {
                let r = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(path)
                    .and_then(|mut f| f.write_all(&serde_json::to_vec_pretty(report)?));
                self.message = Some(match r {
                    Ok(()) => "已保存自检报告".into(),
                    Err(_) => "保存失败，请使用新文件名".into(),
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_wrap_does_not_inflate_motion_or_count_repeated_pixels() {
        let mut trace = Sweep::default();
        assert!(!trace.observe([500, 280], 470));
        assert!(!trace.observe([500, 280], 485));
        assert!(!trace.observe([500, 280], 10));
        assert_eq!(trace.travel, 40);
        assert!(!trace.observe([500, 280], 10));
        assert_eq!(trace.samples, 3);
        assert!(trace.observe([500, 280], 80));
        assert!(!trace.observe([500, 280], 75));
        assert_eq!(trace.samples, 1);
    }
    #[test]
    fn reject_blank_static_or_single_size_windows() {
        let mut captured = Sweep::default();
        assert!(marker(&image::RgbaImage::new(320, 180)).is_none());
        for sample in [0, 0, 0, 0, 4800, 14400] {
            let img = image::RgbaImage::from_raw(
                320,
                180,
                TestPattern::default().preview(Canvas::Landscape, sample),
            )
            .unwrap();
            assert_eq!(
                captured.observe([320, 180], marker(&img).unwrap()),
                sample == 14400
            );
        }
        assert!(!resized([320, 180], [320, 180]));
        assert!(!resized([320, 180], [420, 180]));
        assert!(resized([320, 180], [480, 270]));
    }
}
