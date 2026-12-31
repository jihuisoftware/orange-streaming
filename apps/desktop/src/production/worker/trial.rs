//! A local programme trial. The check does not accept a room ID,
//! a device, an external source, a user draft or a user-chosen destination.
mod dual;
pub(crate) mod media;
mod panel;
pub(crate) use panel::Panel;
#[cfg(test)]
mod tests;
use super::{Process, command, connect, inspect_with};
use crate::production::{default_recording, nonce};
use orange_program::{
    calibration::{Report, Span},
    canvas::Canvas,
    preflight::Status,
    scene::{Input, Scene},
    video::{FrameWork, Profile, Rate, Resolution},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const TARGET_MS: u64 = 10000;
const HALF_MS: u64 = 11000;
const CANCELLED: &str = "已取消本机试录";
#[derive(Default, Clone, Copy)]
struct Options {
    dual: bool,
    reconnect: Option<Canvas>,
    canvas: Canvas,
    resolution: Resolution,
    rate: Rate,
}
impl Options {
    fn duration_ms(self) -> u64 {
        if self.reconnect.is_some() {
            2 * HALF_MS
        } else {
            TARGET_MS
        }
    }
    fn validate(self) -> Result<()> {
        if self.reconnect.is_some() && !self.dual {
            return Err("单路重连演练需要启用双路本机试推 (--dual-loopback)".into());
        }
        Ok(())
    }
    fn profile(self) -> Profile {
        Profile {
            resolution: self.resolution,
            rate: self.rate,
            bitrate_kbps: match self.resolution {
                Resolution::P540 => 1600,
                Resolution::P720 => 2500,
                Resolution::P1080 => 5000,
            },
            encoder: None,
        }
    }
    fn config(self, dir: &Path, session: &str) -> Result<Value> {
        self.validate()?;
        if !dir.is_absolute() || dir.to_str().is_none() {
            return Err("请选择有效的本机试录目录".into());
        }
        let mut scene = Scene::new(1, "本机试录".into());
        scene.add(Input::Pattern)?;
        scene.tone = true;
        let mut recording = default_recording(dir.into());
        recording.canvas = Some(self.canvas);
        Ok(json!({
            "session":{"id":session,"room_id":1,"revision":1,"title":"本机试录","actor_key":"scene"},
            "listen":"127.0.0.1:0","app":"studio","stream_key":nonce()?,
            "control_listen":"127.0.0.1:0","control_token":nonce()?,
            "video":self.profile(),"scene":scene,"destinations":[],"recording":recording
        }))
    }
}
fn isolated_worker(exe: &Path, home: &Path) -> Command {
    let mut cmd = command(exe);
    cmd.env("LOCALAPPDATA", home).env("HOME", home);
    cmd
}
fn executable() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(worker) = std::env::var_os("ORANGE_TEST_MEDIA_WORKER") {
        return Ok(worker.into());
    }
    Ok(std::env::current_exe()
        .map_err(|_| "无法定位程序")?
        .with_file_name(format!(
            "orange-media-worker{}",
            std::env::consts::EXE_SUFFIX
        )))
}
fn cancelled(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}
#[derive(Default)]
struct Metrics {
    fps: Vec<f64>,
    work: Option<FrameWork>,
    peak: Option<orange_program::video::PeakFrame>,
    last_frame: Option<u64>,
    last_preview: Option<u64>,
    pictures: u64,
    peak_bytes: u64,
    max_write_ms: u64,
}
impl Metrics {
    fn observe(&mut self, s: &Value) -> Result<u64> {
        let rec = &s["recording"];
        if s["source"] == "failed" {
            return Err("节目编码中断，请检查程序安装并降低分辨率重试".into());
        }
        if rec["state"] == "failed" {
            return Err("录像写入中断，请检查目录权限和可用空间".into());
        }
        let video = &s["programme"];
        if let (Some(n), Some(fps)) = (video["frame"].as_u64(), video["actual_fps"].as_f64())
            && self.last_frame.is_none_or(|prev| n > prev)
        {
            self.last_frame = Some(n);
            self.fps.push(fps);
            // Snapshots are cumulative. Repeated polling of the same frame
            // must not multiply either the elapsed time or the frame count.
            self.work = serde_json::from_value::<FrameWork>(video["frame_work"].clone())
                .ok()
                .filter(|work| {
                    work.frames.checked_sub(1) == Some(n) && work.over_budget <= work.frames
                });
            self.peak = serde_json::from_value::<orange_program::video::PeakFrame>(
                video["peak_frame"].clone(),
            )
            .ok()
            .filter(|p| self.work.is_some_and(|work| p.matches(&work)));
        }
        self.peak_bytes = self
            .peak_bytes
            .max(rec["peak_queued_bytes"].as_u64().unwrap_or(0));
        self.max_write_ms = self
            .max_write_ms
            .max(rec["max_write_ms"].as_u64().unwrap_or(0));
        Ok(rec["duration_ms"].as_u64().unwrap_or(0))
    }
    fn preview(&mut self, s: &Value, canvas: Canvas) -> Option<image::RgbaImage> {
        let sample =
            crate::production::monitor::valid_sample(s, canvas, crate::production::monitor::now())?;
        if self.last_preview.is_some_and(|old| sample <= old) {
            return None;
        }
        let pixels = crate::production::monitor::image(s, canvas)?;
        let [r, g, b, _] = pixels
            .get_pixel(pixels.width() * 3 / 16, pixels.height() / 3)
            .0;
        if r < 165 || g < 165 || b > 85 {
            return None;
        }
        self.pictures += 1;
        self.last_preview = Some(sample);
        Some(pixels)
    }
    fn average(&self) -> f64 {
        self.fps.iter().sum::<f64>() / self.fps.len().max(1) as f64
    }
    fn verdict(&self, options: Options, sync: &Report) -> Option<&'static str> {
        let seconds = options.duration_ms() / 1000;
        if self.pictures < 5
            || self
                .last_preview
                .is_none_or(|at| at < (seconds - 2) * 48000)
        {
            Some("未取得足够的实时测试画面，请检查媒体进程并重试")
        } else if sync.truncated
            || sync.duration_ms.abs_diff(options.duration_ms()) > 1000
            || sync.pairs.len() + 1 < seconds as usize
            || sync.missing != 0
        {
            Some("未取得完整的音画同步测试，检查磁盘和编码负载后重试")
        } else if !sync.abs_p95_ms.is_finite() || sync.abs_p95_ms > 100. {
            Some("音画偏差超过 100 ms，请降低视频规格后重试")
        } else if self.fps.len() + 3 < seconds as usize
            || !self.average().is_finite()
            || self.average() < f64::from(options.rate.fps()) * 0.95
        {
            Some("本机节目帧率偏低，请降低视频规格或关闭高负载程序后重试")
        } else {
            None
        }
    }
}

struct Sample {
    _dir: tempfile::TempDir,
    movie: PathBuf,
    received: Vec<dual::Capture>,
    report: Value,
    issue: Option<&'static str>,
}
impl Sample {
    fn save_movie(&self, dest: &Path) -> Result<()> {
        save(dest, |out| {
            io::copy(&mut File::open(&self.movie)?, out)?;
            Ok(())
        })
    }
}

fn save(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> Result<()> {
    if path.exists() {
        return Err("文件已存在，请换一个名字".into());
    }
    let abs = std::path::absolute(path).map_err(|_| "保存路径无效")?;
    let (mut tmp, destination) =
        orange_program::local_media::stage_for(&abs).map_err(|_| "无法写入目录")?;
    write(tmp.as_file_mut())
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|_| "保存失败，请检查磁盘空间")?;
    tmp.persist_noclobber(destination)
        .map_err(|_| "文件已存在或无法保存")?;
    Ok(())
}
fn save_report(path: &Path, data: &Value) -> Result<()> {
    save(path, |out| {
        serde_json::to_writer_pretty(&mut *out, data)?;
        writeln!(out)
    })
}
fn read_history(home: &Path, session: &str) -> Result<orange_sessions::Record> {
    let archive = home.join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    orange_sessions::record(&archive, 1, session).map_err(|_| "无法读取试录收尾记录".into())
}

fn complete_movie(record: &orange_sessions::Record, folder: &Path) -> Result<PathBuf> {
    let [item] = record.recordings.as_slice() else {
        return Err("试录没有生成单个完整的 MP4".into());
    };
    checked_movie(item, folder)
}
fn checked_movie(item: &orange_sessions::RecordingFile, folder: &Path) -> Result<PathBuf> {
    let movie = PathBuf::from(&item.path);
    if !item.complete
        || item.expired
        || item.bytes == 0
        || movie.parent() != Some(folder)
        || movie.extension().and_then(|s| s.to_str()) != Some("mp4")
        || !fs::symlink_metadata(&movie).is_ok_and(|m| m.is_file() && m.len() == item.bytes)
    {
        return Err("录像文件或收尾记录不完整".into());
    }
    Ok(movie)
}

fn received_path(report: &Path, canvas: Canvas, index: usize) -> PathBuf {
    let suffix = if index == 0 {
        String::new()
    } else {
        format!(".{}", index + 1)
    };
    report.with_extension(format!("{}{suffix}.mp4", canvas.key()))
}

fn run(
    exe: &Path,
    options: Options,
    base: &Path,
    stop: &AtomicBool,
    progress: impl Fn(u8, Option<image::RgbaImage>),
) -> Result<Sample> {
    cancelled(stop)?;
    let start = Instant::now();
    let base = std::path::absolute(base).map_err(|_| "试录目录无效")?;
    let dir = tempfile::Builder::new()
        .prefix("orange-trial-")
        .tempdir_in(&base)
        .map_err(|_| "无法创建临时试录目录，请检查权限")?;
    let home = dir.path().join("profile");
    let session = nonce()?;
    let mut config = options.config(dir.path(), &session)?;
    let mut receivers = if options.dual {
        dual::start(exe, dir.path(), &mut config, stop)?
    } else {
        Vec::new()
    };
    progress(2, None);
    let checks = inspect_with(isolated_worker(exe, &home), &config)?;
    if !checks.ready() {
        return Err(checks.failure().unwrap_or("本机输出检查失败").into());
    }
    cancelled(stop)?;
    progress(8, None);
    let mut child = Process::owned(
        isolated_worker(exe, &home)
            .arg("--studio-output")
            .spawn()
            .map_err(|_| "无法启动媒体进程，请检查安装")?,
    );
    let control = connect(&mut child, &config)?;
    let recording = Instant::now();
    let mut metrics = Metrics::default();
    let target = options.duration_ms();
    let mut request = None;
    loop {
        cancelled(stop)?;
        if recording.elapsed() > Duration::from_millis(target + 25000) {
            return Err("试录超时，请检查本机编码和磁盘写入速度".into());
        }
        let snapshot =
            control.call(json!({"command":"snapshot","preview":true,"canvas":options.canvas}))?;
        let ms = metrics.observe(&snapshot)?;
        if let Some(canvas) = options.reconnect
            && ms >= HALF_MS
            && request.is_none()
        {
            cancelled(stop)?;
            request = Some(dual::restart(&control, &snapshot, canvas)?);
        }
        progress(
            10 + (ms.min(target) * 70 / target) as u8,
            metrics.preview(&snapshot, options.canvas),
        );
        if ms >= target {
            cancelled(stop)?;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let wall_ms = recording.elapsed().as_millis();
    // Closing stdin requests the same graceful drain as ending an independent show.
    child.0.stdin.take();
    child.wait(Duration::from_secs(25))?;
    cancelled(stop)?;
    progress(82, None);
    for receiver in &mut receivers {
        receiver.seal(options, stop)?;
    }
    let record = read_history(&home, &session)?;
    if record.outputs.len() != receivers.len() || (options.dual && record.lost != 0) {
        return Err("试录线路数量或记录异常".into());
    }
    let movie = complete_movie(&record, dir.path())?;
    let item = &record.recordings[0];
    let span = if options.dual { 5 } else { 16 };
    let sync = orange_capture::player::measure_sync_span(&movie, Span::Full, |n| {
        progress(83 + ((u16::from(n.min(100)) * span / 100) as u8), None);
        !stop.load(Ordering::Acquire)
    })?;
    cancelled(stop)?;
    let mut issue = metrics.verdict(options, &sync);
    let continuity = if options.reconnect.is_some() {
        let summary = dual::check_master(&movie, options, &sync, stop)?;
        if summary["passed"] != true && issue.is_none() {
            issue = Some("重连演练期间主录像不连续，请检查编码和磁盘负载。");
        }
        Some(summary)
    } else {
        None
    };
    let mut received = Vec::new();
    for (i, receiver) in receivers.into_iter().enumerate() {
        let sample = receiver.inspect(options, &record.outputs, request, stop, |n| {
            progress(88 + i as u8 * 5 + n / 20, None);
        })?;
        if !sample.passed && issue.is_none() {
            issue = Some("本机回环收流未通过，请检查逐路数据和编码负载。");
        }
        received.push(sample);
    }
    let warnings: Vec<_> = checks
        .checks
        .iter()
        .filter(|i| i.status == Status::Warning)
        .map(|i| &i.label)
        .collect();
    let mut report = json!({
        "version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "source":"synthetic_bars_tone","target_count":received.len(),"external_target_count":0,
        "loopback":received.iter().map(|c|&c.report).collect::<Vec<_>>(),
        "canvas":options.canvas,"video":options.profile(),
        "checks":checks.checks.len(),"warnings":warnings,"recording_bytes":item.bytes,
        "recording_ms":item.duration_ms,"capture_wall_ms":wall_ms,"total_ms":start.elapsed().as_millis(),
        "preview_pictures":metrics.pictures,"last_preview_sample":metrics.last_preview,
        "fps_samples":metrics.fps,"mean_fps":metrics.average(),"frame_work":metrics.work,"peak_frame":metrics.peak,"peak_queued_bytes":metrics.peak_bytes,
        "max_write_ms":metrics.max_write_ms,"sync":sync,"passed":issue.is_none(),"issue":issue,
    });
    if let Some(continuity) = continuity {
        report["master_continuity"] = continuity;
        report["reconnect"] = json!(options.reconnect);
    }
    progress(100, None);
    Ok(Sample {
        _dir: dir,
        movie,
        received,
        report,
        issue,
    })
}

fn cli(args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let mut args = args;
    let path = PathBuf::from(
        args.next()
            .filter(|v| !v.is_empty())
            .ok_or("请指定新的 JSON 报告路径")?,
    );
    if path.exists()
        || path
            .extension()
            .is_none_or(|x| !x.eq_ignore_ascii_case("json"))
    {
        return Err("请指定未使用的 .json 文件名".into());
    }
    let mut options = Options::default();
    let mut keep = false;
    for arg in args {
        match arg.to_str(){
            Some("--portrait")=>options.canvas=Canvas::Portrait,
            Some("--30fps")=>options.rate=Rate::Fps30,
            Some("--1080p")=>options.resolution=Resolution::P1080,
            Some("--dual-loopback")=>options.dual=true,
            Some("--reconnect-landscape") if options.reconnect.is_none()=>options.reconnect=Some(Canvas::Landscape),
            Some("--reconnect-portrait") if options.reconnect.is_none()=>options.reconnect=Some(Canvas::Portrait),
            Some("--keep-sample")=>keep=true,
            _=>return Err("用法 orange-streaming --check-programme NEW.json [--portrait] [--30fps] [--1080p] [--dual-loopback [--reconnect-landscape | --reconnect-portrait]] [--keep-sample]".into())
        }
    }
    options.validate()?;
    let sample = path.with_extension("mp4");
    if keep
        && (sample.exists()
            || options.dual
                && [Canvas::Landscape, Canvas::Portrait].into_iter().any(|c| {
                    received_path(&path, c, 0).exists()
                        || (options.reconnect == Some(c) && received_path(&path, c, 1).exists())
                }))
    {
        return Err("同名 MP4 已存在".into());
    }
    let parent = std::path::absolute(&path).map_err(|_| "报告路径无效")?;
    let result = run(
        &executable()?,
        options,
        parent.parent().ok_or("请选择报告目录")?,
        &AtomicBool::new(false),
        |_, _| {},
    );
    match result {
        Ok(v) => {
            if keep {
                v.save_movie(&sample)?;
                for capture in &v.received {
                    for (i, file) in capture.files.iter().enumerate() {
                        save(&received_path(&path, capture.canvas, i), |out| {
                            io::copy(&mut File::open(file)?, out)?;
                            Ok(())
                        })?;
                    }
                }
            }
            save_report(&path, &v.report)?;
            if let Some(reason) = v.issue {
                return Err(reason.into());
            }
            Ok(())
        }
        Err(error) => {
            save_report(
                &path,
                &json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"passed":false,"issue":error}),
            )?;
            Err(error)
        }
    }
}
pub(crate) fn check(args: impl Iterator<Item = std::ffi::OsString>) -> eframe::Result {
    cli(args).map_err(|e| eframe::Error::AppCreation(e.into()))
}
