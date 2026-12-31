//! Session-only renewal of a local, moderated answer. Never copy the
//! source text or provider identifiers into a renewal or a receipt.
use super::{RowId, Source, connection, egui, now};
use serde_json::{Value, json};

pub(super) struct Owner {
    key: String,
    row: RowId,
    number: u64,
    link: i64,
    last_ms: u64,
}

impl Owner {
    pub(super) fn prepare(
        cmd: &mut Value,
        s: &Value,
        row: RowId,
        number: u64,
        link: i64,
    ) -> Result<Option<Self>, &'static str> {
        let watch = &s["comment_watch"];
        if watch.is_null() {
            return Ok(None);
        }
        if watch["version"] != 1 {
            return Err("选答保护版本已变化，请重新连接工作台");
        }
        let at = watch["now_ms"].as_u64().ok_or("请等待选答状态刷新")?;
        let key = cmd["request_id"].as_str().ok_or("缺少选答凭据")?.to_owned();
        cmd["watch_ms"] = at.into();
        Ok(Some(Self {
            key,
            row,
            number,
            link,
            last_ms: at,
        }))
    }

    pub(super) fn tick(
        &mut self,
        sources: &std::collections::BTreeMap<usize, Source>,
        s: &Value,
        send: &mut impl FnMut(Value) -> bool,
    ) -> bool {
        let Some(source) = sources.get(&self.row.target) else {
            return false;
        };
        if !source.connected()
            || !source.inbox.selected(self.number)
            || !source.inbox.available(self.row.serial, now())
        {
            return false;
        }
        let watch = &s["comment_watch"];
        if watch["version"] != 1
            || s["source"] != "publishing"
            || (self.row.target != 0 && !source.reading)
            || connection(s, self.row.target) != Some(self.link)
        {
            return true;
        }
        let Some(at) = watch["now_ms"].as_u64() else {
            return true;
        };
        let active = &watch["active"];
        let tag = &s["cue"]["comment"];
        if active["number"] != self.number || active["target"] != self.row.target {
            return watch["last"].as_u64().is_none_or(|n| n < self.number);
        }
        let Some(generation) = active["generation"].as_u64() else {
            return true;
        };
        if tag["number"] != self.number
            || tag["target"] != self.row.target
            || tag["connection"] != self.link
            || s["cue"]["generation"] != generation
            || active["remaining_ms"].as_u64().unwrap_or(0) == 0
            || at.saturating_sub(self.last_ms) < 1000
        {
            return true;
        }
        if send(
            json!({"command":"renew_comment","number":self.number,"request_id":self.key,
                        "generation":generation,"issued_ms":at}),
        ) {
            self.last_ms = at;
        }
        true
    }
}

fn label(watch: &Value) -> Option<(String, bool)> {
    if watch["version"] != 1 {
        return None;
    }
    let active = &watch["active"];
    if let Some(n) = active["number"].as_u64() {
        let ms = active["remaining_ms"].as_u64()?;
        return Some(if ms <= 2000 {
            (
                format!("选答 #{n} · 等待评论通路续期，失联后将停止选答"),
                true,
            )
        } else {
            (
                format!("选答 #{n} · 评论通路已连接，关闭工作台将取消本条回答"),
                false,
            )
        });
    }
    let stop = &watch["stop"];
    let n = stop["number"].as_u64()?;
    let cause = match stop["reason"].as_str()? {
        "withdrawn" => "评论已撤回",
        "connection" => "推流连接已变化",
        "expired" => "评论通路已超时",
        "interrupted" => "已打断",
        _ => return None,
    };
    let text = format!("选答 #{n} · {cause}");
    if let Some(sample) = stop["sample_48k"].as_u64() {
        let result = if stop["had_audio"] == true {
            "本机已停声"
        } else {
            "本机已取消，上一帧无角色语音"
        };
        Some((
            format!("{text} · {result} · 节目 {:.2} 秒", sample as f64 / 48000.),
            false,
        ))
    } else {
        Some((format!("{text} · 等待本机确认停声"), true))
    }
}

pub(super) fn show(ui: &mut egui::Ui, watch: &Value) {
    if let Some((text, warning)) = label(watch) {
        let colour = if warning {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().weak_text_color()
        };
        ui.colored_label(colour, text)
            .on_hover_text("本机确认只代表节目输出，平台和观看端可能仍有缓存。");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stop_request_needs_a_published_boundary_before_confirmation() {
        let mut watch =
            json!({"version":1,"stop":{"number":7,"reason":"expired","sample_48k":null}});
        assert!(label(&watch).unwrap().1);
        watch["stop"]["sample_48k"] = 96000.into();
        watch["stop"]["had_audio"] = true.into();
        let (message, warning) = label(&watch).unwrap();
        assert!(!warning && message.contains("本机已停声") && message.contains("2.00"));
        watch["active"] = json!({"number":8,"remaining_ms":1000});
        let (message, warning) = label(&watch).unwrap();
        assert!(warning && message.contains("#8") && !message.contains("#7"));
        assert!(label(&Value::Null).is_none());
    }
}
