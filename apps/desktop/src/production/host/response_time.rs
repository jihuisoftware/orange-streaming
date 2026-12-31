//! Shared by the studio and room controls. Only a desk-typed question
//! gets this timestamp. A voice release already carries its own clock.
use eframe::egui;
use serde_json::{Value, json};

pub(crate) fn typed(model: &str, question: &str, independent: bool, capability: &Value) -> Value {
    let mut cmd =
        json!({"command":"ask","model":model,"question":question.trim(),"audience":independent});
    // Older workers reject unknown fields.
    if capability["version"] == 1
        && let Some(now) = orange_program::presenter::Dictation::now_ms()
    {
        cmd["typed_at_ms"] = now.into();
        if let Some(revision) = capability["context_revision"].as_u64() {
            cmd["context_revision"] = revision.into();
        }
    }
    cmd
}

fn breakdown(row: &Value) -> Option<String> {
    let delivery = row["delivery_ms"].as_u64()?;
    let synth = row["synthesis_ms"].as_u64()?;
    let playback = row["playback_ms"].as_u64()?;
    let first = row["first_clause_ms"].as_u64()?;
    let phase = if row["reviewed"] == true {
        match (
            row["draft_ms"].as_u64(),
            row["review_ms"].as_u64(),
            row["resume_ms"].as_u64(),
        ) {
            (Some(d), Some(r), Some(a)) if d.checked_add(r)?.checked_add(a)? == first => {
                format!("生成草稿 {d} ms · 等待审核 {r} ms · 批准后启动 {a} ms")
            }
            _ => format!("生成与审核 {first} ms"),
        }
    } else {
        format!("首句生成 {first} ms")
    };
    let total = row["transcription_ms"]
        .as_u64()
        .unwrap_or_default()
        .checked_add(delivery)?
        .checked_add(first)?
        .checked_add(synth)?
        .checked_add(playback)?;
    (row["onset_ms"] == total)
        .then(|| format!("传递 {delivery} ms · {phase} · 合成 {synth} ms · 等待播出 {playback} ms"))
}

fn percentiles(row: &Value) -> Option<String> {
    let n = row["direct_turns"].as_u64()?;
    let p50 = row["p50_ms"].as_u64()?;
    let p95 = row["p95_ms"].as_u64()?;
    if !(1..=30).contains(&n) || p50 > p95 {
        return None;
    }
    let note = if n < 30 { " · 不足 30 轮" } else { "" };
    Some(format!(
        "最近 {n} 次直接播出 · 首音 P50 {p50} ms · P95 {p95} ms{note}"
    ))
}

pub(crate) fn show(ui: &mut egui::Ui, typed: &Value, speech: &Value) {
    let mut rows = [(&typed["last"], false), (speech, true)];
    if typed["version"] != 1 {
        rows[0].0 = &Value::Null;
    }
    rows.sort_by_key(|(row, _)| std::cmp::Reverse(row["generation"].as_u64()));
    for (row, voice) in rows {
        let (Some(id), Some(total)) = (row["generation"].as_u64(), row["onset_ms"].as_u64()) else {
            continue;
        };
        let label = if voice {
            let Some(asr) = row["transcription_ms"].as_u64() else {
                continue;
            };
            format!("松键提问 #{id} · 转写 {asr} ms")
        } else {
            format!("文字提问 #{id}")
        };
        let suffix = if row["reviewed"] == true {
            "（含人工审核）"
        } else {
            ""
        };
        let count = row["context_turns"]
            .as_u64()
            .filter(|&n| n <= orange_program::presenter::HISTORY_LIMIT as u64)
            .map_or_else(String::new, |n| format!(" · 参考 {n} 轮"));
        ui.weak(format!("{label} · 节目首音 {total} ms{suffix}{count}"))
            .on_hover_text(
                "从点击提问或松键到本机提交角色首个有声片段。平台缓冲和观众端播放延迟需另测。",
            );
        if let Some(ms) = row["preparation_ms"].as_u64() {
            ui.weak(format!("提交前预备 {ms} ms · 单独计时，不计入节目首音"));
        }
        if let Some(text) = breakdown(row) {
            ui.weak(text);
        }
        if let Some(text) = percentiles(row) {
            let color = if voice && row["p95_ms"].as_u64().is_some_and(|v| v > 3000) {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.colored_label(color, text).on_hover_text(
                "本场同一模型、同一输入方式最近最多 30 次直接播出。人工审核、未出声的轮次不计入。",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_workers_get_no_unrecognized_clock_and_new_requests_preserve_review() {
        let older = typed("local", " 问题 ", true, &Value::Null);
        assert_eq!(
            older,
            json!({"command":"ask","question":"问题","model":"local","audience":true})
        );
        let current = typed("local", "问题", true, &json!({"version":1}));
        assert!(current["typed_at_ms"].as_u64().unwrap() > 0);
        assert_eq!(current["audience"], true);
        assert!(current.get("context_revision").is_none());
        let guarded = typed(
            "local",
            "问题",
            false,
            &json!({"version":1,"context_revision":4}),
        );
        assert_eq!(guarded["context_revision"], 4);
        assert!(current.get("dictation").is_none());
    }
    #[test]
    fn reviewed_totals_are_not_counted_twice_and_bad_samples_are_hidden() {
        let mut row = json!({"reviewed":true,"draft_ms":500,"review_ms":2000,"resume_ms":5,
            "delivery_ms":25,"first_clause_ms":2505,"synthesis_ms":500,"playback_ms":70,"onset_ms":3100,
            "direct_turns":2,"p50_ms":700,"p95_ms":1022});
        assert!(breakdown(&row).unwrap().contains("等待审核 2000 ms"));
        assert!(percentiles(&row).unwrap().contains("不足 30 轮"));
        row["review_ms"] = Value::Null;
        assert!(breakdown(&row).unwrap().contains("生成与审核 2505 ms"));
        row["transcription_ms"] = 5.into();
        assert_eq!(breakdown(&row), None);
        row["direct_turns"] = 31.into();
        assert_eq!(percentiles(&row), None);
    }
}
