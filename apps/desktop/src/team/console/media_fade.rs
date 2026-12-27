//! The team desk owns only the public stream gain on the current node.
//! Keep unsent edits across polls of the same revision, never across a
//! replacement, standby switch, or another operator's confirmed change.
use eframe::egui;
use orange_program::{
    mix::media_fade::percent,
    team::{Console, media_fade::Edit},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    selection: Option<Edit>,
}
impl Panel {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(super) fn reconcile(&mut self, c: &Console) {
        let Some(status) = c.media_fade else {
            self.reset();
            return;
        };
        if self.selection.is_some_and(|edit| {
            edit.revision != status.reading.revision
                || edit.scene_revision != status.reading.scene_revision
                || !status.fresh
                || status.pending
                || status.reading.pending
        }) {
            self.selection = None;
        }
    }
    pub(super) fn poll(&self, c: &Console) -> Option<Duration> {
        let status = c.media_fade?;
        if status.pending || status.reading.pending || status.reading.remaining_ms > 0 {
            Some(Duration::from_millis(450))
        } else if self.open && !c.scene_control?.backup {
            Some(Duration::from_millis(1400))
        } else {
            None
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        c: &Console,
        refreshed: Option<Instant>,
    ) -> Option<Edit> {
        let control = c.scene_control?;
        let status = c.media_fade?;
        let r = status.reading;
        if !r.valid() {
            return None;
        }
        let level = percent(r.current);
        if control.backup {
            self.selection = None;
            ui.weak(format!(
                "当前备用静音。恢复主场景后，素材音量比例为 {level:.1}%。"
            ));
            if c.generation > 1 && r.revision == 0 {
                ui.weak("接替节点按排期时的素材设置开始，上一代的临时音量不再执行。");
            }
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "团队素材音量");
            if r.remaining_ms > 0 {
                ui.label(format!(
                    "{level:.1}% → {:.1}% · 剩余 {} ms",
                    percent(r.target),
                    r.remaining_ms
                ));
            } else {
                ui.label(format!("当前 {level:.1}%"));
            }
            if status.pending || r.pending {
                ui.spinner();
                ui.label("等待节点提交节目帧");
            }
        });
        if !self.open {
            self.selection = None;
            return None;
        }
        ui.group(|ui| {
            ui.weak("只调整本代次各推流画幅的素材与测试音。100% 恢复原有混音。主持语音不变。");
            if let Some(q) = c.requests.iter().find(|q| q.kind == "media_fade")
                && !matches!(q.state.as_str(), "queued" | "claimed" | "accepted")
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("指令 #{} 未确认生效，请核对播出状态。", q.id),
                );
            }
            if let Some(last) = r.last {
                let outcome = if last.from.is_some() {
                    "已开始"
                } else {
                    "已取消"
                };
                ui.weak(format!(
                    "回执 #{} · 节目 {:.3} 秒 · {}% · {} ms · {outcome}",
                    last.id,
                    last.sample_48k as f64 / 48000.,
                    last.edit.target,
                    last.edit.fade_ms
                ));
            }
            if !status.fresh
                || refreshed.is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
                || control.revision != r.scene_revision
            {
                self.selection = None;
                ui.weak("正在刷新节点音量，请等待最新读数。");
                return None;
            }
            if status.pending || r.pending {
                self.selection = None;
                return None;
            }
            let edit = self.selection.get_or_insert(Edit {
                scene_revision: r.scene_revision,
                revision: r.revision,
                target: percent(r.target).round() as u8,
                fade_ms: 1000,
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("目标比例");
                ui.add(
                    egui::DragValue::new(&mut edit.target)
                        .range(0..=100)
                        .suffix("%"),
                );
                for (n, label) in [(0, "素材淡出"), (25, "降至 25%"), (100, "恢复原音量")]
                {
                    ui.selectable_value(&mut edit.target, n, label);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("淡变时长");
                ui.add(
                    egui::DragValue::new(&mut edit.fade_ms)
                        .range(0..=orange_program::mix::media_fade::MAX_MS)
                        .speed(20.)
                        .suffix(" ms"),
                );
                for (ms, label) in [(0, "立即"), (500, "半秒"), (1000, "1 秒"), (3000, "3 秒")]
                {
                    ui.selectable_value(&mut edit.fade_ms, ms, label);
                }
            });
            let apply = status.allows(control, *edit);
            ui.add_enabled(apply, egui::Button::new("应用团队素材音量"))
                .clicked()
                .then_some(*edit)
        })
        .inner
    }
}
