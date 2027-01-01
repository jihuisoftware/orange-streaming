//! Standalone synthetic check. Never inherits a room, a device, playback
//! settings or destinations. Only the random test token is sent to the mixer.
use super::{Process, command};
use eframe::egui;
use orange_capture::{Scope, audio::Track};
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
mod protection;
type Result<T> = std::result::Result<T, &'static str>;

fn check_preview(track: &Track) -> Result<u64> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        let block = track.read();
        if block[0] > 0
            && block.windows(2).all(|p| p[1] == p[0] % 30000 + 1)
            && let Some(id) = track.health().instance
        {
            return Ok(id);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err("没有收到连续的预览音频")
}
// Keep only numeric counters. Never include the worker token or device
// metadata in either a successful or a failed diagnostic.
fn programme_metrics(message: &Value) -> Value {
    let mut result = json!({});
    for field in [
        "verified_samples",
        "gaps",
        "dropped",
        "space_waits",
        "split_packets",
        "prefix_samples",
        "space_timeouts",
        "max_space_wait_us",
        "timeout_dropped",
        "min_queued_ms",
        "first_queued_ms",
        "max_queued_ms",
        "max_read_gap_us",
        "max_late_us",
        "max_delivery_gap_us",
    ] {
        if let Some(v) = message["metrics"][field].as_u64() {
            result[field] = json!(v);
        }
    }
    result
}
// A mixer can reject the very first block, before it reports an instance.
// Whitelist both the numeric counters and the reasons exposed to the UI.
fn worker_message(message: &Value, metrics: &mut Value) -> Result<()> {
    *metrics = programme_metrics(message);
    match message["error"].as_str() {
        Some("mix") if metrics["gaps"].as_u64().unwrap_or(0) > 0 => {
            Err("节目出现音频缺口，请查看已核对的采样数与调度延迟")
        }
        Some("mix") if metrics["timeout_dropped"].as_u64().unwrap_or(0) > 0 => {
            Err("等待混音读取超时并丢弃采样，请查看最长等待和超时丢弃点数")
        }
        Some("mix") if metrics["dropped"].as_u64().unwrap_or(0) > 0 => {
            Err("节目音频缓冲发生丢弃，请查看采样数和送达间隔")
        }
        Some("instance") => Err("节目采集实例在自检期间发生变化"),
        Some("mix") => Err("节目混音、录制或监听路由异常"),
        Some("sample") => Err("节目采样点不连续"),
        Some("switch") => Err("节目音频切换未通过"),
        _ if message.get("error").is_some() => Err("节目音频自检失败"),
        _ => Ok(()),
    }
}

fn check_ready(message: &Value, id: u64, metrics: &mut Value) -> Result<()> {
    worker_message(message, metrics)?;
    if message["ready"] != true || !message["instance"].is_u64() {
        return Err("节目端没有返回有效的采集就绪信息");
    }
    if message["instance"].as_u64() != Some(id) {
        return Err("预览与节目没有共用音频采集实例");
    }
    Ok(())
}

fn exercise(metrics: &mut Value) -> Result<Value> {
    let exe = std::env::current_exe()
        .map_err(|_| "无法定位工作台")?
        .with_file_name(format!(
            "orange-media-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
    let token = crate::production::nonce()?;
    let scope = Scope::new(&token, exe.clone());
    let preview = Track::probe(&scope)?;
    let id = check_preview(&preview)?;
    let mut child = Process::owned(
        command(&exe)
            .arg("--check-audio")
            .spawn()
            .map_err(|_| "无法启动媒体进程")?,
    );
    let mut stdin = child.0.stdin.take().ok_or("无法开始音频自检")?;
    writeln!(stdin, "{token}").map_err(|_| "发送自检设置失败")?;
    drop(stdin);
    let out = child.0.stdout.take().ok_or("无法接收音频自检结果")?;
    let (tx, rx) = mpsc::sync_channel(2);
    thread::spawn(move || {
        for line in BufReader::new(out.take(2048)).lines().take(2) {
            let Some(message) = line
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            else {
                break;
            };
            if tx.send(message).is_err() {
                break;
            }
        }
    });
    let ready = rx
        .recv_timeout(Duration::from_secs(7))
        .map_err(|_| "节目端未收到测试音频")?;
    check_ready(&ready, id, metrics)?;
    let stall = Instant::now();
    thread::sleep(Duration::from_millis(400));
    let stalled = stall.elapsed().as_millis();
    let dropped = preview.health().dropped;
    if dropped == 0 {
        return Err("未观察到预览缓冲区丢弃旧数据");
    }
    preview.clear();
    if preview.read().iter().any(|n| *n != 0) {
        return Err("清空后仍有旧音频");
    }
    if check_preview(&preview)? != id {
        return Err("预览清空后实例发生变化");
    }
    drop(preview);
    let detach = Instant::now();
    thread::sleep(Duration::from_millis(700));
    let elapsed = detach.elapsed().as_millis();
    if let Ok(info) = rx.try_recv() {
        worker_message(&info, metrics)?;
        return Err("重接前节目已退出或路由异常");
    }
    let preview = Track::probe(&scope)?;
    if check_preview(&preview)? != id {
        return Err("重新接入时采集实例已改变");
    }
    let report = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "节目采样不连续或调音路由异常")?;
    worker_message(&report, metrics)?;
    child.wait(Duration::from_secs(4))?;
    let switched = report["switch_sample"]
        .as_u64()
        .ok_or("缺少节目音频切换回执")?;
    if switched < 96000
        || !switched.is_multiple_of(1600)
        || report["cancelled"] != true
        || report["stale_rejected"] != true
        || report["samples"] != 96000
        || metrics["verified_samples"] != 96000
        || metrics["gaps"] != 0
        || metrics["dropped"] != 0
        || report["disconnected"] != true
        || report["monitor_silent"] != true
    {
        return Err("节目采样、静音或断开验证失败");
    }
    preview.clear();
    if check_preview(&preview)? != id {
        return Err("节目退出后预览未能继续采集");
    }
    drop(preview);
    scope
        .wait_audio_probe_released(Duration::from_secs(5))
        .map_err(|_| "共享音频未按时释放")?;
    Ok(
        json!({"shared":true,"switch_sample":switched,"cancelled":true,"stale_rejected":true,"preview_stall_ms":stalled,"preview_dropped_samples":dropped,
        "preview_detached_ms":elapsed,"rejoined":true,"stream_samples":96000,"recording_samples":96000,
        "monitor_silent":true,"programme_disconnected":true,"preview_continued":true,"released":true}),
    )
}
fn report() -> Value {
    let start = Instant::now();
    let mut metrics = Value::Null;
    let mut data = match exercise(&mut metrics) {
        Ok(v) => v,
        Err(e) => json!({"error":e}),
    };
    if data.get("error").is_none() {
        match orange_capture::audio::check_clocks() {
            Ok(rows) => {
                data["simulated_clocks"] = json!(rows.map(|row| json!({
                    "fps":row.fps,"device_rate":row.device_rate,"pulses":row.pulses,
                    "abs_p95_samples":row.abs_p95_samples,"peak_samples":row.peak_samples,
                    "final_samples":row.final_samples,"adjusted_samples":row.adjusted_samples,
                    "peak_ppm":row.peak_ppm
                })))
            }
            Err(reason) => data["error"] = json!(reason),
        }
    }
    data["source"] = json!("synthetic_counter");
    data["programme"] = metrics;
    data["rate"] = json!(48000);
    data["version"] = json!(env!("CARGO_PKG_VERSION"));
    data["os"] = json!(std::env::consts::OS);
    data["arch"] = json!(std::env::consts::ARCH);
    data["elapsed_ms"] = json!(start.elapsed().as_millis());
    data
}
fn save(path: &Path, report: &Value) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&serde_json::to_vec_pretty(report)?)?;
    file.sync_all()
}
pub(crate) fn run(path: &Path, microphone: bool) -> eframe::Result {
    if path.exists() {
        return Err(eframe::Error::AppCreation("请使用新文件名".into()));
    }
    let data = if microphone {
        protection::report()
    } else {
        report()
    };
    save(path, &data).map_err(|e| eframe::Error::AppCreation(e.into()))?;
    if let Some(reason) = data["error"].as_str() {
        return Err(eframe::Error::AppCreation(reason.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_block_failure_keeps_counters_and_never_exposes_raw_worker_data() {
        let mut counters = Value::Null;
        let message = json!({"error":"mix","metrics":{"verified_samples":0,"dropped":480,"gaps":0,
            "max_delivery_gap_us":95400,"split_packets":1,"prefix_samples":2400,"max_late_us":-1,"first_queued_ms":"private",
            "token":"private","instance":42}});
        assert!(
            check_ready(&message, 42, &mut counters)
                .unwrap_err()
                .contains("丢弃")
        );
        assert_eq!(
            counters,
            json!({"verified_samples":0,"dropped":480,"gaps":0,"max_delivery_gap_us":95400,"split_packets":1,"prefix_samples":2400})
        );
        let private = json!({"error":"private","metrics":{"token":"private"}});
        assert_eq!(
            worker_message(&private, &mut counters),
            Err("节目音频自检失败")
        );
        assert_eq!(counters, json!({}));
    }

    #[test]
    fn distinguishes_space_timeout_loss_from_other_discarded_samples() {
        let mut metrics = Value::Null;
        let mut message = json!({"error":"mix","metrics":{
            "verified_samples":17600,"gaps":0,"dropped":640,"space_timeouts":1,
            "max_space_wait_us":42387,"timeout_dropped":640
        }});
        let text = worker_message(&message, &mut metrics).unwrap_err();
        assert!(text.contains("读取超时"));
        assert_eq!(metrics["max_space_wait_us"], 42387);
        assert_eq!(metrics["timeout_dropped"], 640);
        message["metrics"]["timeout_dropped"] = json!(0);
        assert_ne!(worker_message(&message, &mut metrics).unwrap_err(), text);
    }

    #[test]
    fn only_a_ready_reply_with_a_different_instance_reports_mismatched_capture() {
        let mut counters = Value::Null;
        let mut ready = json!({"ready":true,"instance":9,"metrics":{"verified_samples":0}});
        check_ready(&ready, 9, &mut counters).unwrap();
        assert_eq!(counters["verified_samples"], 0);
        let mismatch = check_ready(&ready, 8, &mut counters).unwrap_err();
        assert!(mismatch.contains("没有共用"));
        ready["instance"] = Value::Null;
        assert_ne!(check_ready(&ready, 8, &mut counters).unwrap_err(), mismatch);
        for kind in ["sample", "switch", "instance", "mix"] {
            let error = json!({"error":kind,"metrics":{"verified_samples":1600,"gaps":1}});
            assert_ne!(check_ready(&error, 8, &mut counters).unwrap_err(), mismatch);
            assert_eq!(counters["verified_samples"], 1600);
        }
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    running: Option<mpsc::Receiver<Value>>,
    microphone: bool,
    result: Option<Value>,
    note: String,
}
impl Panel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(r) => {
                    self.running = None;
                    self.note = r["error"]
                        .as_str()
                        .unwrap_or(if self.microphone {
                            "静音保护通过 · 25 和 30 fps 均已重新锁定，旧确认失效，重新确认后恢复"
                        } else {
                            "合成音频通过 · 节目连续 96,000 点 · 切换和双路时钟校正通过"
                        })
                        .into();
                    self.result = Some(r);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.label(if self.microphone {
                        "正在模拟麦克风中断和重新确认…"
                    } else {
                        "正在检查预览和节目音频…"
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(150));
                    return;
                }
                Err(_) => {
                    self.running = None;
                    self.note = "音频自检中断".into();
                }
            }
        }
        let mut choice = None;
        if ui.button("音频共享自检").on_hover_text("仅使用合成信号，检查慢预览、断开、重接、节目连续性和模拟声卡时钟偏差。不会启用设备、播放声音、录像或推流。").clicked() {
                choice=Some(false);
            }
        if ui.button("麦克风静音保护自检").on_hover_text("仅用合成信号模拟限时发言期间的中断。核对推流、录像和监听三路静音及重新确认。不打开麦克风，不影响当前节目。").clicked() {
                choice=Some(true);
            }
        if let Some(microphone) = choice {
            let (tx, rx) = mpsc::channel();
            self.microphone = microphone;
            self.running = Some(rx);
            self.note.clear();
            self.result = None;
            thread::spawn(move || {
                let _ = tx.send(if microphone {
                    protection::report()
                } else {
                    report()
                });
            });
        }
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
        if self.microphone
            && let Some(data) = &self.result
        {
            protection::show(ui, data);
        }
        if let Some(result) = &self.result
            && ui.small_button("保存音频报告").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name(if self.microphone {
                    "microphone-check.json"
                } else {
                    "audio-check.json"
                })
                .save_file()
        {
            self.note = if save(&path, result).is_ok() {
                "已保存音频自检报告"
            } else {
                "保存失败，请使用新文件名"
            }
            .into();
        }
    }
}
