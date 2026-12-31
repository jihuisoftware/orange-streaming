//! A separate process checks timed-microphone protection without touching
//! the current desk's audio graph, room token, model, devices or outputs.
use super::*;
use orange_program::mix::input_mute::check::{Report, Stage};

fn decode(bytes: &[u8]) -> Result<Report> {
    serde_json::from_slice::<Report>(bytes)
        .ok()
        .filter(Report::compatible)
        .ok_or("媒体进程返回的静音保护报告不匹配，请核对版本")
}

fn exercise() -> Result<(Report, bool)> {
    let exe = std::env::current_exe()
        .map_err(|_| "无法定位工作台")?
        .with_file_name(format!(
            "orange-media-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
    let token = crate::production::nonce()?;
    let mut child = Process::owned(
        command(&exe)
            .arg("--check-microphone")
            .spawn()
            .map_err(|_| "无法启动静音保护自检进程")?,
    );
    let mut input = child.0.stdin.take().ok_or("无法开始静音保护自检")?;
    writeln!(input, "{token}").map_err(|_| "发送自检设置失败")?;
    drop(input);
    let out = child.0.stdout.take().ok_or("无法读取静音保护报告")?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if out.take(4097).read_to_end(&mut bytes).is_ok() && bytes.len() <= 4096 {
            let _ = tx.send(decode(&bytes));
        }
    });
    let data = rx
        .recv_timeout(Duration::from_secs(40))
        .map_err(|_| "静音保护自检中断或超时")??;
    let exited = child.wait(Duration::from_secs(4)).is_ok();
    Ok((data, exited))
}

fn summary(result: Result<(Report, bool)>) -> Value {
    match result {
        Ok((report, exited)) => {
            let passed = report.passed();
            let mut data = json!(report);
            if !passed {
                data["error"] = json!("静音保护未通过，请保持麦克风锁定并查看下方结果");
            } else if !exited {
                data["error"] = json!("静音保护自检进程未正常退出");
            }
            data
        }
        Err(reason) => json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
            "arch":std::env::consts::ARCH,"error":reason}),
    }
}
pub(super) fn report() -> Value {
    let start = Instant::now();
    let mut data = summary(exercise());
    data["source"] = json!("synthetic_counter");
    data["rate"] = json!(48000);
    data["elapsed_ms"] = json!(start.elapsed().as_millis());
    data
}

fn label(stage: Stage) -> &'static str {
    match stage {
        Stage::Opening => "等待采集",
        Stage::Ready => "首次限时解锁",
        Stage::Priming => "等待解锁后的首段声音",
        Stage::Voiced => "等待模拟中断",
        Stage::Stalled => "读取中断后首块",
        Stage::Resumed => "核对三路静音",
        Stage::Protected => "核对旧确认失效",
        Stage::Rejected => "重新确认",
        Stage::Rearmed => "等待声音恢复",
        Stage::Returned => "释放测试进程",
        Stage::Released => "核对最终计数",
    }
}
fn timing(row: &orange_program::mix::input_mute::check::Check) -> String {
    let mut text = format!(
        "缺块 {} 次 · 等待空间 {} 次（超时 {} 次） · 调度最迟 {:.1} ms · 送达间隔最长 {:.1} ms",
        row.gaps,
        row.space_waits,
        row.space_timeouts,
        row.max_late_us as f64 / 1000.,
        row.max_delivery_gap_us as f64 / 1000.
    );
    if let Some((index, &gap)) = row
        .protected_gaps_us
        .iter()
        .enumerate()
        .max_by_key(|(_, us)| **us)
        && gap > 0
    {
        text.push_str(&format!(
            "\n保护期间最长读取间隔 {:.1} ms（第 {} 到 {} 块）",
            gap as f64 / 1000.,
            index + 1,
            index + 2
        ));
    }
    if let Some(index) = row.breaks_at_block.iter().position(|&n| n > 1) {
        text.push_str(&format!("\n第 {} 块已检测到额外中断", index + 1));
    }
    text
}

pub(super) fn show(ui: &mut egui::Ui, data: &Value) {
    if let Some(rows) = data["checks"].as_array() {
        for value in rows {
            if let Ok(row) = serde_json::from_value::<orange_program::mix::input_mute::check::Check>(
                value.clone(),
            ) {
                let outcome = if row.passed(row.fps) {
                    "通过"
                } else {
                    label(row.stage)
                };
                ui.weak(format!(
                    "{} fps · {outcome} · 中断 {} 次 · 静音保护 {}/9 块 · 重连 {} 次",
                    row.fps, row.new_breaks, row.protected_blocks, row.reconnects
                ))
                .on_hover_text(timing(&row));
            }
        }
        ui.weak("本次主动制造缓冲溢出，仅验证合成信号。实机请另做试录。");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::mix::input_mute::check::Check;
    #[test]
    fn timing_locates_the_first_additional_break_and_longest_read_gap() {
        let check = Check {
            protected_gaps_us: [
                40_000, 143_763, 40_000, 40_000, 40_000, 40_000, 40_000, 40_000,
            ],
            breaks_at_block: [1, 1, 2, 2, 3, 3, 3, 3, 3],
            ..Default::default()
        };
        let label = timing(&check);
        assert!(label.contains("143.8 ms（第 2 到 3 块）"));
        assert!(label.contains("第 3 块已检测到额外中断"));
        assert!(!timing(&Check::default()).contains("保护期间"));
    }
    fn sample() -> Value {
        json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "checks":[Check{fps:25,..Default::default()},Check{fps:30,..Default::default()}]})
    }
    fn parse(v: &Value) -> Result<Report> {
        decode(&serde_json::to_vec(v).unwrap())
    }
    #[test]
    fn reject_unexpected_identity_or_payload_before_saving() {
        for key in ["version", "arch", "os", "token"] {
            let mut data = sample();
            data[key] = json!("private");
            let result = summary(parse(&data).map(|r| (r, true)));
            assert!(result["error"].is_string() && result["checks"].is_null());
            assert!(!result.to_string().contains("private"));
        }
        for key in ["stage", "instance", "device", "fps"] {
            let mut data = sample();
            data["checks"][0][key] = json!("private");
            assert!(parse(&data).is_err());
        }
        let mut data = sample();
        data["checks"][0]["fps"] = json!(30);
        assert!(parse(&data).is_err());
    }
    #[test]
    fn partial_results_preserve_the_stage_but_never_report_success() {
        let mut data = sample();
        data["checks"][1]["stage"] = json!("rearmed");
        let result = summary(Ok((parse(&data).unwrap(), true)));
        assert!(result["error"].is_string());
        assert_eq!(result["checks"][1]["stage"], "rearmed");
    }
}
