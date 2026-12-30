//! Two isolated RTMP sinks for the opt-in native trial. No saved targets,
//! provider accounts or supplied URLs can enter this path.
use super::*;
use orange_program::recording::recovery;
use std::sync::atomic::Ordering;

pub(super) struct Receiver {
    canvas: Canvas,
    folder: PathBuf,
    session: String,
    control: super::super::Connection,
    child: Process,
}

pub(super) struct Capture {
    pub(super) canvas: Canvas,
    pub(super) files: Vec<PathBuf>,
    pub(super) report: Value,
    pub(super) passed: bool,
}

fn route(canvas: Canvas) -> &'static str {
    match canvas {
        Canvas::Landscape => "target-1",
        Canvas::Portrait => "target-2",
    }
}

pub(super) fn start(
    exe: &Path,
    root: &Path,
    config: &mut Value,
    stop: &AtomicBool,
) -> Result<Vec<Receiver>> {
    let mut receivers = Vec::new();
    let mut targets = Vec::new();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        cancelled(stop)?;
        let folder = root.join(canvas.key());
        fs::create_dir(&folder).map_err(|_| "无法创建回环试录目录")?;
        let home = folder.join("profile");
        let session = nonce()?;
        let mut recording = default_recording(folder.clone());
        recording.canvas = None;
        let key = nonce()?;
        let input = json!({
            "session":{"id":session,"room_id":1,"revision":1,"title":"回环试录","actor_key":"external"},
            "app":"live","listen":"127.0.0.1:0","stream_key":key,
            "control_listen":"127.0.0.1:0","control_token":nonce()?,
            "destinations":[],"recording":recording
        });
        let mut child = Process::owned(
            isolated_worker(exe, &home)
                .arg("--studio-output")
                .spawn()
                .map_err(|_| "无法启动本机回环接收器")?,
        );
        let control = connect(&mut child, &input)?;
        // Use the port the child actually bound. Never probe a free port,
        // drop it and then ask the child to bind that number.
        let addr = control.input;
        if addr.ip() != std::net::Ipv4Addr::LOCALHOST || addr.port() == 0 {
            return Err("本机回环接收地址异常".into());
        }
        targets.push(json!({"id":route(canvas),"canvas":canvas,
            "server":format!("rtmp://{addr}/live"),"stream_key":key}));
        receivers.push(Receiver {
            canvas,
            folder,
            session,
            child,
            control,
        });
    }
    config["destinations"] = Value::Array(targets);
    Ok(receivers)
}

impl Receiver {
    pub(super) fn seal(&mut self, options: Options, stop: &AtomicBool) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            cancelled(stop)?;
            let s = self.control.call(json!({"command":"snapshot"}))?;
            if s["recording"]["state"] == "failed" || s["source"] == "failed" {
                return Err(format!(
                    "{}本机收流录像失败，请检查磁盘。",
                    self.canvas.label()
                ));
            }
            if s["source"] == "idle" && s["ingest"]["connections"].as_u64().is_some_and(|n| n > 0) {
                let expected = if options.reconnect == Some(self.canvas) {
                    2
                } else {
                    1
                };
                if s["ingest"]["connections"] != expected {
                    return Err(format!("{}本机接收连接次数异常", self.canvas.label()));
                }
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!("{}未收到完整的本机推流。", self.canvas.label()));
            }
            thread::sleep(Duration::from_millis(40));
        }
        self.child.0.stdin.take();
        self.child.wait(Duration::from_secs(15))?;
        Ok(())
    }

    pub(super) fn inspect(
        self,
        options: Options,
        outputs: &[orange_sessions::Stats],
        request: Option<i64>,
        stop: &AtomicBool,
        mut progress: impl FnMut(u8),
    ) -> Result<Capture> {
        cancelled(stop)?;
        let history = read_history(&self.folder.join("profile"), &self.session)?;
        if !history.outputs.is_empty() || history.lost != 0 {
            return Err("回环接收记录异常".into());
        }
        let restart = options.reconnect == Some(self.canvas);
        let count = if restart { 2 } else { 1 };
        if history.recordings.len() != count {
            return Err(format!(
                "{}应有 {count} 段完整的本机收流录像",
                self.canvas.label()
            ));
        }
        let output = outputs
            .iter()
            .find(|d| d.id == route(self.canvas))
            .ok_or("缺少回环推流记录")?;
        let skipped = output.minutes.iter().map(|m| m.skipped_frames).sum::<u64>();
        let lagged = output.minutes.iter().map(|m| m.lagged_packets).sum::<u64>();
        let mut passed = output.connections.total == count as u64
            && output.retries == 0
            && !output.minutes.is_empty()
            && lagged == 0
            && output.bytes > 0;
        let mut report = json!({
            "canvas":self.canvas,"connections":output.connections.total,"retries":output.retries,
            "skipped_frames":skipped,"lagged_packets":lagged,
        });
        if restart {
            let old = request.ok_or("未触发重连演练")?;
            let gap = resumed(output, old).ok_or("无法核对本机单路重连与恢复记录")?;
            // The counter includes the intentional wait for the next IDR.
            passed &= skipped <= u64::from(options.rate.fps()) + 2 && gap <= 1500;
            report["gap_ms"] = json!(gap);
        } else {
            passed &= skipped == 0 && output.interruptions.is_empty();
        }
        let mut files = Vec::new();
        let mut segments = Vec::new();
        for (i, item) in history.recordings.iter().enumerate() {
            let file = checked_movie(item, &self.folder)?;
            if files.contains(&file) {
                return Err("本机收流录像分段重复".into());
            }
            cancelled(stop)?;
            let portrait = orientation(&file)?;
            let sync = orange_capture::player::measure_sync_span(&file, Span::Full, |n| {
                progress(((i * 100 + usize::from(n.min(100))) / count) as u8);
                !stop.load(Ordering::Acquire)
            })?;
            let mut data = inspect_movie(
                &file,
                options,
                &sync,
                options.duration_ms() / count as u64,
                stop,
            )?;
            data["decoded_portrait"] = json!(portrait);
            let ok = data["passed"] == true && portrait == (self.canvas == Canvas::Portrait);
            passed &= ok;
            if restart {
                data["passed"] = json!(ok);
                segments.push(data);
            } else {
                report
                    .as_object_mut()
                    .unwrap()
                    .extend(data.as_object().unwrap().clone());
            }
            files.push(file);
        }
        if restart {
            report["segments"] = Value::Array(segments);
        }
        report["passed"] = json!(passed);
        Ok(Capture {
            canvas: self.canvas,
            files,
            report,
            passed,
        })
    }
}

fn offer(snapshot: &Value, canvas: Canvas) -> Option<i64> {
    let routes = snapshot["destinations"].as_array()?;
    let d = routes.iter().find(|d| d["destination"] == route(canvas))?;
    let current = crate::production::watch::connection(d)?;
    (d["reconnect_for"] == current).then_some(current)
}

pub(super) fn restart(
    control: &super::super::Connection,
    snapshot: &Value,
    canvas: Canvas,
) -> Result<i64> {
    let old = offer(snapshot, canvas).ok_or("本机试推尚未稳定，无法进行重连演练")?;
    let reply =
        control.call(json!({"command":"reconnect_output","id":route(canvas),"connection":old}))?;
    if reply["reconnecting"] != old {
        return Err("本机重连请求未得到确认".into());
    }
    Ok(old)
}

fn resumed(output: &orange_sessions::Stats, old: i64) -> Option<u64> {
    let [after, before] = output.connections.recent.as_slice() else {
        return None;
    };
    let [gap] = output.interruptions.as_slice() else {
        return None;
    };
    if before.connection != old
        || after.connection <= old
        || before.media_bytes == 0
        || after.media_bytes == 0
        || before.closed_ms? > after.first_report_ms?
        || gap.operator_connection != Some(old)
        || !gap.was_sending
        || gap.retries != 0
        || gap.outcome != orange_sessions::timeline::Outcome::Resumed
    {
        return None;
    }
    gap.end_ms?.checked_sub(gap.start_ms)
}

pub(super) fn check_master(
    file: &Path,
    options: Options,
    sync: &Report,
    stop: &AtomicBool,
) -> Result<Value> {
    let mut data = inspect_movie(file, options, sync, options.duration_ms(), stop)?;
    let portrait = orientation(file)?;
    data["decoded_portrait"] = json!(portrait);
    if portrait != (options.canvas == Canvas::Portrait) {
        data["passed"] = json!(false);
    }
    Ok(data)
}

fn inspect_movie(
    file: &Path,
    options: Options,
    sync: &Report,
    target: u64,
    stop: &AtomicBool,
) -> Result<Value> {
    cancelled(stop)?;
    let info = recovery::inspect_cancellable(file, || stop.load(Ordering::Acquire))
        .map_err(|_| "无法检查试录样片的时间戳")?;
    cancelled(stop)?;
    let timing = &info.timing;
    let passed = info.indexed
        && info.discarded() == 0
        && valid(sync, timing, info.frames, options.rate, target);
    Ok(json!({
        "passed":passed,"frames":info.frames,
        "audio_packets":info.audio_packets,"recording_bytes":info.file_bytes,
        "longest_video_interval_us":timing.video.longest_interval_us,
        "longest_audio_interval_us":timing.audio.longest_interval_us,
        "duration_ms":sync.duration_ms,"pairs":sync.pairs.len(),"missing":sync.missing,
        "abs_p95_ms":sync.abs_p95_ms
    }))
}

fn orientation(file: &Path) -> Result<bool> {
    let mut movie = orange_capture::player::Review::open(file, 0)?;
    for _ in 0..25 {
        if let Some(image) = movie.read()?.and_then(|frame| frame.image) {
            if image.width() == image.height() {
                break;
            }
            return Ok(image.height() > image.width());
        }
    }
    Err("无法核对本机收流画幅".into())
}

fn valid(sync: &Report, timing: &recovery::Timing, frames: u64, rate: Rate, target: u64) -> bool {
    let fps = u64::from(rate.fps());
    let seconds = target / 1000;
    // One initial GOP may elapse before a receiver obtains its first IDR.
    !sync.truncated
        && sync.duration_ms.abs_diff(target) <= 1000
        && sync.missing == 0
        && sync.pairs.len() + 2 >= seconds as usize
        && (0.0..=100.).contains(&sync.abs_p95_ms)
        && frames >= fps * (seconds - 1)
        && frames <= fps * (seconds + 1)
        && timing.audio_rate == Some(48000)
        && [&timing.video, &timing.audio]
            .iter()
            .all(|t| t.duplicates == 0 && t.reversals == 0 && t.large_intervals == 0)
        && (1..=1_000_000 / fps + 2000).contains(&timing.video.longest_interval_us)
        && (1..=24000).contains(&timing.audio.longest_interval_us)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_only_targets_a_current_publishing_connection() {
        let mut s = json!({"destinations":[
            {"destination":"target-2","enabled":true,"state":"sending","connection":3,"reconnect_for":3,"progress_age_ms":0},
            {"destination":"target-1","enabled":true,"state":"sending","connection":6,"reconnect_for":6,"progress_age_ms":0}
        ]});
        assert_eq!(offer(&s, Canvas::Landscape), Some(6));
        assert_eq!(offer(&s, Canvas::Portrait), Some(3));
        for (field, invalid) in [
            ("enabled", json!(false)),
            ("state", json!("retrying")),
            ("reconnect_for", json!(2)),
            ("progress_age_ms", json!(90000)),
            ("connection", Value::Null),
        ] {
            let orig = s["destinations"][0][field].take();
            s["destinations"][0][field] = invalid;
            assert!(offer(&s, Canvas::Portrait).is_none());
            assert_eq!(offer(&s, Canvas::Landscape), Some(6));
            s["destinations"][0][field] = orig;
        }
    }

    #[test]
    fn timing_gate_fails_on_irregular_or_incomplete_receiver_tracks() {
        use recovery::{Timing, TrackTiming};
        let mut report = Report {
            minutes: vec![],
            duration_ms: 10016,
            truncated: false,
            flashes: 10,
            tones: 10,
            pairs: (1..=9)
                .map(|i| orange_program::calibration::Measurement {
                    flash_sample: i * 48000,
                    offset_ms: 1.,
                })
                .collect(),
            median_ms: 1.,
            abs_p95_ms: 100.,
            change_ms: Some(0.),
            missing: 0,
        };
        let mut timing = Timing {
            video: TrackTiming {
                longest_interval_us: 40000,
                ..Default::default()
            },
            audio: TrackTiming {
                longest_interval_us: 22000,
                ..Default::default()
            },
            audio_rate: Some(48000),
            ..Default::default()
        };
        assert!(valid(&report, &timing, 250, Rate::Fps25, TARGET_MS));
        assert!(!valid(&report, &timing, 250, Rate::Fps30, TARGET_MS));
        assert!(!valid(&report, &timing, 150, Rate::Fps25, TARGET_MS));
        // Neither a good half nor a short peer file proves continuity.
        assert!(!valid(&report, &timing, 250, Rate::Fps25, HALF_MS * 2));
        assert!(valid(&report, &timing, 250, Rate::Fps25, HALF_MS));
        report.missing = 1;
        assert!(!valid(&report, &timing, 250, Rate::Fps25, TARGET_MS));
        report.missing = 0;
        timing.video.longest_interval_us = 80000;
        assert!(!valid(&report, &timing, 250, Rate::Fps25, TARGET_MS));
        timing.video.longest_interval_us = 34000;
        assert!(valid(&report, &timing, 300, Rate::Fps30, TARGET_MS));
        timing.audio.reversals = 1;
        assert!(!valid(&report, &timing, 300, Rate::Fps30, TARGET_MS));
        timing.audio.reversals = 0;
        timing.audio.longest_interval_us = 44000;
        assert!(!valid(&report, &timing, 300, Rate::Fps30, TARGET_MS));
    }
}
