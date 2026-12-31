use super::*;
#[cfg(test)]
mod tests;
use orange_program::{room_monitor::Output, viewing::Gap};

pub(super) fn delivery(output: &Output, age: u64) -> &'static str {
    match output.state {
        State::Sending => match output.track_gap(age) {
            Some(Gap::Audio) => "音频超过 3 秒未发包",
            Some(Gap::Video) => "视频超过 3 秒未发包",
            Some(Gap::Both) => "音画超过 3 秒未发包",
            None if !output.sending(age) => "发送进度待确认",
            None => match output.tracks {
                Some(t) if t.audio_age_ms.is_none() => "等待首个音频包",
                Some(t) if t.video_age_ms.is_none() => "等待首个视频包",
                Some(_) => "音画发送中",
                None => "有发送进度 · 轨道待确认",
            },
        },
        State::Pending => "等待信号",
        State::Disabled => "已停用",
        State::Stopped => "已停止",
        State::Connecting => "连接中",
        State::Retrying => "重试中",
    }
}

pub(super) fn summary<'a>(ui: &mut egui::Ui, tiles: impl Iterator<Item = &'a Tile>) {
    let mut rooms = 0;
    let mut gaps = 0;
    let mut alerts = 0;
    for view in tiles.filter_map(|t| t.view.as_ref()) {
        let age = view.at.elapsed().as_millis() as u64;
        let missing = view
            .report
            .outputs
            .iter()
            .filter(|d| d.track_gap(age).is_some())
            .count();
        let pending = view
            .report
            .current_alerts(age)
            .filter(|a| !a.acknowledged)
            .count();
        if missing + pending > 0 {
            rooms += 1;
            gaps += missing;
            alerts += pending;
        }
    }
    if rooms > 0 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("本页音画异常 · {rooms} 间房 · {gaps} 路发包中断 · {alerts} 条未确认提醒"),
        );
    }
}

// Keep acknowledgements independent from emergency standby and polling.
// An accepted write never changes the displayed incident until a new poll.
#[derive(Default)]
pub(super) struct Panel {
    pending: Option<mpsc::Receiver<wire::Result<()>>>,
    message: Option<&'static str>,
}
impl Panel {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, key: &Key, view: &View) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.message = result.err();
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.message = Some("确认结果未知，请进入中控核对。");
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let age = view.at.elapsed().as_millis() as u64;
        for alert in view.report.current_alerts(age) {
            let name = alert.signal.label();
            let description = format!(
                "{name} · {:.1} 秒 · #{}",
                alert.elapsed_ms as f64 / 1000.,
                alert.incident
            );
            if alert.acknowledged {
                ui.weak(format!("已知晓 · {description}"));
                continue;
            }
            ui.push_id((name, alert.revision, alert.incident), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, description);
                    if ui
                        .add_enabled(
                            self.pending.is_none(),
                            egui::Button::new(format!("知道了 · {name}")),
                        )
                        .on_hover_text("仅确认这一条提醒。检测会继续，画面、混音和推流保持原状。")
                        .clicked()
                    {
                        self.message = None;
                        self.pending = Some(wire::acknowledge(
                            key.clone(),
                            alert,
                            view.at,
                            ui.ctx().clone(),
                        ));
                    }
                });
            });
        }
        if let Some(reason) = self.message {
            ui.horizontal_wrapped(|ui| {
                ui.weak(reason);
                if ui.small_button("关闭提示").clicked() {
                    self.message = None;
                }
            });
        }
    }
}
