//! Automate a single approved take, not the mutable editor. All timing,
//! cancellation and the final source check are owned by the media worker.
use super::mix_memory::take::Recall;
use super::preload::Control;
use eframe::egui;
use orange_program::scene::{
    Scene,
    automation::{DelayAction, EXTEND_SECONDS, Event, Phase, Request, Trigger},
    transition::Transition,
};
use serde_json::{Value, json};

pub(super) mod clock;
#[cfg(test)]
mod tests;
#[derive(Clone, PartialEq, Eq)]
struct Review {
    session: String,
    slot: String,
    request: Request,
    recall: Option<Recall>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Clock,
    Media(u32),
    Slideshow(u32),
    Countdown(u32, u32),
}

pub(crate) struct Panel {
    seconds: u32,
    layer: Option<Source>,
    clock: clock::Picker,
    review: Option<Review>,
    error: Option<&'static str>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            seconds: 10,
            layer: None,
            clock: Default::default(),
            review: None,
            error: None,
        }
    }
}
fn event(snapshot: &Value) -> Option<Event> {
    serde_json::from_value::<Event>(snapshot["scene"]["automatic"].get("event")?.clone())
        .ok()
        .filter(|e| e.valid())
}
pub(crate) fn summary(snapshot: &Value) -> Option<String> {
    if let Some(label) = super::playlist::summary(snapshot) {
        return Some(label);
    }
    let e = event(snapshot)?;
    if e.phase != Phase::Armed {
        return None;
    }
    let state = &snapshot["scene"]["automatic"];
    let when = if state["immediate"] == true {
        "即将切入".to_owned()
    } else if let Some(change) = e.delay_change.filter(|c| c.paused) {
        format!(
            "切场倒计时已暂停 · 剩余 {:.2} 秒",
            change.remaining_48k as f64 / 48_000.
        )
    } else if let Trigger::AtTime { .. } = e.trigger {
        let label = clock::label(e.trigger);
        if let Some(ms) = state["remaining_ms"].as_u64() {
            format!("{label} · 剩余 {} 秒", ms.div_ceil(1000))
        } else {
            label
        }
    } else if state["slideshow_paused"] == true {
        "等待图片轮播继续".to_owned()
    } else if state["timer_paused"] == true {
        "等待画面计时器继续".to_owned()
    } else if let Some(ms) = state["remaining_ms"].as_u64() {
        format!("剩余 {} 秒", ms.div_ceil(1000))
    } else {
        e.trigger.label()
    };
    let devices = state["captures"].as_u64().unwrap_or_default();
    let inputs = if devices > 0 {
        format!(" · 正在预采集 {devices} 个图层")
    } else {
        String::new()
    };
    let mix = e
        .mix_slot
        .map(|slot| format!(" · 联动混音 {slot:?}"))
        .unwrap_or_default();
    Some(format!(
        "自动切场 → 场景 #{} · {when}{inputs}{mix}",
        e.target
    ))
}

impl Panel {
    pub(crate) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
    pub(crate) fn clear(&mut self) {
        self.review = None;
        self.error = None;
    }
    pub(crate) fn active(
        &mut self,
        ui: &mut egui::Ui,
        run: &mut Control<'_>,
        s: &Value,
        enabled: bool,
    ) -> bool {
        let Some(e) = event(s) else {
            return false;
        };
        if e.phase != Phase::Armed {
            if e.phase != Phase::Applied
                && e.phase != Phase::Triggered
                && s["scene"]["version"] == e.origin_version
            {
                ui.weak(e.phase.label());
            }
            return false;
        }
        self.clear();
        let state = &s["scene"]["automatic"];
        let label = state["name"].as_str().unwrap_or("待切场景");
        ui.group(|ui| {
            ui.strong(summary(s).unwrap_or_default());
            ui.label(format!(
                "{} · {} · 已锁定，不随预览修改",
                label,
                e.transition.effect.description()
            ));
            if e.mix_slot.is_some() {
                ui.weak("更改混音、静音锁或音频输入会取消本次安排。");
            }
            if let Trigger::After { seconds } = e.trigger
                && state["delay_controls"] == true
                && state["immediate"] == false
            {
                let paused = e.delay_change.is_some_and(|change| change.paused);
                let left = state["remaining_ms"].as_u64().unwrap_or(0);
                let available = enabled && left > 0 && s["standby"]["active"] == false
                    && s["standby"]["pending"] == false;
                ui.horizontal_wrapped(|ui| {
                    let mut edit = |action: DelayAction, label: String, allowed: bool| {
                        if ui.add_enabled(available && allowed, egui::Button::new(label)).clicked() {
                            run.send(json!({"command":"adjust_automatic_delay", "revision":e.revision, "action":action}));
                        }
                    };
                    if paused {
                        edit(DelayAction::Resume, "继续切场倒计时".into(), true);
                    } else {
                        edit(DelayAction::Pause, "暂停切场倒计时".into(), true);
                    }
                    edit(DelayAction::Extend, format!("延长 {EXTEND_SECONDS} 秒"), left <= u64::from(orange_program::end_timer::MAX_SECONDS - EXTEND_SECONDS)*1000);
                    edit(DelayAction::Restart, format!("重置为 {seconds} 秒"), true);
                });
                if paused {
                    ui.weak("当前节目继续播出。延长或重置不会恢复倒计时，立即切入仍会切场。");
                }
            }
            if let Trigger::SlideshowEnd { layer, .. } = e.trigger {
                ui.weak(format!(
                    "等待图片轮播 #{layer} 播完。暂停会延后切场，翻页或重播会重新计算剩余时间。"
                ));
            }
            if let Trigger::MediaEnd { layer, .. } = e.trigger {
                let playback = s["scene"]["media"]
                    .as_array()
                    .and_then(|v| v.iter().find(|m| m["layer"] == layer));
                if playback.is_some_and(|m| m["paused"] == true) {
                    ui.weak("媒体暂停中，继续播放后再等待片尾。");
                }
                if playback.is_some_and(|m| m["buffering"] == true) {
                    ui.weak("媒体缓冲中，等待播放恢复。");
                }
            }
            ui.horizontal_wrapped(|ui| {
                let valid =
                    enabled && s["standby"]["active"] == false && state["immediate"] != true;
                let early = egui::Button::new("立即切入已安排场景");
                let cancel = egui::Button::new("取消自动切场");
                let action = if ui.add_enabled(valid, early).clicked() {
                    Some(true)
                } else if ui.add_enabled(enabled, cancel).clicked() {
                    Some(false)
                } else {
                    None
                };
                if let Some(take_now) = action {
                    run.send(json!({
                        "command":"automatic_scene", "revision":e.revision, "take_now":take_now
                    }));
                }
            });
        });
        true
    }

    fn plan(&self, s: &Value, slot: &str, transition: Transition) -> Option<Review> {
        let live = &s["scene"];
        let pre = &live["preload"];
        if s["source"] != "publishing"
            || live["pending"] != false
            || live["media_pending"] != false
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || pre["id"] != slot
            || pre["ready"] != true
            || pre["expected"] != live["version"]
            || pre["gate"] != s["standby"]["revision"]
            || !pre["remaining_ms"].as_u64().is_some_and(|ms| ms > 500)
        {
            return None;
        }
        let trigger = if self.layer == Some(Source::Clock) {
            if pre["clock_take"] != true {
                return None;
            }
            self.clock.trigger().ok()?
        } else if let Some(Source::Countdown(layer, seconds)) = self.layer {
            if !live["countdowns"].as_array()?.iter().any(|t| {
                t["layer"] == layer
                    && t["seconds"] == seconds
                    && t["remaining_ms"].as_u64().is_some_and(|n| n > 0)
            }) {
                return None;
            }
            if live["timers"]["pending"] == true {
                return None;
            }
            Trigger::Countdown {
                layer,
                seconds,
                timer_revision: live["timers"]["revision"].as_u64().unwrap_or(0),
            }
        } else if let Some(Source::Slideshow(layer)) = self.layer {
            let slides = &live["slideshows"];
            if slides["end_trigger"] != true || slides["pending"] != false {
                return None;
            }
            let item = slides["items"]
                .as_array()?
                .iter()
                .find(|r| r["layer"] == layer)?;
            if item["finished"] != false
                || !matches!(item["end"].as_str(), Some("hold" | "hide"))
                || !item["total_remaining_ms"].as_u64().is_some_and(|n| n > 0)
            {
                return None;
            }
            let trigger = Trigger::SlideshowEnd {
                layer,
                duration_ms: item["duration_ms"].as_u64()?.try_into().ok()?,
                slides_revision: slides["revision"].as_u64()?,
            };
            if !trigger.valid() {
                return None;
            }
            trigger
        } else if let Some(Source::Media(layer)) = self.layer {
            if !live["media"].as_array()?.iter().any(|m| {
                m["layer"] == layer
                    && m["finished"] == false
                    && m["repeat"] == false
                    && m["error"].is_null()
                    && m["duration"].as_u64().is_some_and(|n| n > 0)
            }) {
                return None;
            }
            Trigger::MediaEnd {
                layer,
                media_revision: live["media_revision"].as_u64()?,
            }
        } else {
            Trigger::After {
                seconds: self.seconds,
            }
        };
        Some(Review {
            session: s["session_id"].as_str()?.to_owned(),
            slot: slot.to_owned(),
            recall: None,
            request: Request {
                expected: live["version"].as_u64()?,
                gate: s["standby"]["revision"].as_u64()?,
                prior: event(s).map_or(0, |e| e.revision),
                trigger,
                transition,
            },
        })
    }

    fn still_reviewed(&self, s: &Value, slot: &str, transition: Transition) -> bool {
        let Some(review) = &self.review else {
            return true;
        };
        let Some(mut now) = self.plan(s, slot, transition) else {
            return false;
        };
        if let Some(recall) = review.recall {
            if s["scene"]["preload"]["automatic_mix"] != true {
                return false;
            }
            now.recall = Recall::choices(s, now.request.gate)[recall.edit.slot.index()]
                .and_then(|choice| choice.with_duration(recall.edit.fade_ms));
        }
        &now == review
    }

    pub(crate) fn schedule(
        &mut self,
        ui: &mut egui::Ui,
        run: &mut Control<'_>,
        s: &Value,
        scene: &Scene,
        slot: &str,
        transition: Transition,
    ) {
        if !self.still_reviewed(s, slot, transition) {
            let linked = self.review.as_ref().is_some_and(|r| r.recall.is_some());
            self.review = None;
            self.error = Some(if linked {
                "混音、输入或切场条件已变化，请重新核对。"
            } else if self.layer == Some(Source::Clock) {
                "时刻已过或场景已变化，请重新选择并核对。"
            } else {
                "场景、媒体或转场已变化，请重新核对。"
            });
        }
        if let Some(mut review) = self.review.clone() {
            ui.group(|ui| {
                if let Trigger::SlideshowEnd { layer, .. } = review.request.trigger
                    && let Some(row) = s["scene"]["slideshows"]["items"]
                        .as_array()
                        .and_then(|v| v.iter().find(|r| r["layer"] == layer))
                {
                    let ms = row["total_remaining_ms"].as_u64().unwrap_or(0);
                    ui.label(format!(
                        "沿用当前进度，整组剩余 {:.2} 秒。确认不会重播图片。",
                        ms as f64 / 1000.
                    ));
                    if row["paused"] == true {
                        ui.weak("图片轮播已暂停。确认后需继续播放，才会自动切场。");
                    }
                }
                if let Trigger::Countdown { layer, .. } = review.request.trigger {
                    let live = &s["scene"]["countdowns"];
                    if live.as_array().is_some_and(|items| {
                        items
                            .iter()
                            .any(|t| t["layer"] == layer && t["paused"] == true)
                    }) {
                        ui.weak("画面计时器已暂停，继续该计时器后才会自动触发。");
                    }
                    if let Some(ms) = live
                        .as_array()
                        .and_then(|items| items.iter().find(|t| t["layer"] == layer))
                        .and_then(|t| t["remaining_ms"].as_u64())
                    {
                        ui.label(format!(
                            "跟随播出中的计时器，剩余 {} 秒。确认不会重新计时。",
                            ms.div_ceil(1000)
                        ));
                    }
                }
                if let Trigger::AtTime { .. } = review.request.trigger {
                    ui.strong(format!(
                        "{} 切入「{}」",
                        clock::label(review.request.trigger),
                        scene.name
                    ));
                    ui.weak("确认后锁定该时刻。错过超过 2 秒或系统时钟大幅跳变会取消，不会补切。");
                } else {
                    let when = review.request.trigger.label();
                    ui.strong(format!("{when}后切入「{}」", scene.name));
                }
                ui.label(format!(
                    "{} · {} ms",
                    transition.effect.description(),
                    transition.duration_ms
                ));
                if !scene.bindings().is_empty() {
                    let color = ui.visuals().warn_fg_color;
                    ui.colored_label(color, "确认后立即接入待切采集设备，切入前不发送该画面。");
                }
                ui.weak("将同时切换横竖画面和素材声音，后续预览修改不影响本次安排。");
                ui.weak("转入后台后仍会执行，进入备用会取消。");
                let label = if let Some(recall) = &mut review.recall {
                    recall.compare(ui, transition);
                    if let Some(approved) = self.review.as_mut() {
                        approved.recall = Some(*recall);
                    }
                    ui.weak("等待期间更改混音、静音锁或音频输入会取消整个安排。");
                    format!("确认自动切场并调用 {:?}", recall.edit.slot)
                } else {
                    "确认自动切场".to_owned()
                };
                ui.horizontal_wrapped(|ui| {
                    if ui.button(label).clicked() {
                        let mut cmd = json!({
                            "command":"arm_scene", "slot":slot, "plan":review.request,
                            "scene":scene, "captures":scene.bindings()
                        });
                        if let Some(recall) = review.recall {
                            cmd["mix_recall"] = json!(recall.edit);
                        }
                        if run.preload(slot, cmd) {
                            if self.layer == Some(Source::Clock) {
                                self.layer = None;
                                self.clock = Default::default();
                            }
                            self.clear();
                        } else {
                            self.error = Some("操作繁忙，请稍后重试。");
                        }
                    }
                    if ui.button("返回预览").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.clear();
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("自动切场");
                ui.selectable_value(&mut self.layer, None, "确认后计时");
                if self.layer.is_none() {
                    ui.add(
                        egui::DragValue::new(&mut self.seconds)
                            .range(1..=orange_program::end_timer::MAX_SECONDS)
                            .suffix(" 秒"),
                    );
                }
                if let Some(items) = s["scene"]["media"].as_array() {
                    for media in items {
                        if let Some(layer) = media["layer"].as_u64() {
                            let enabled = media["repeat"] == false
                                && media["finished"] == false
                                && media["error"].is_null();
                            ui.add_enabled_ui(enabled, |ui| {
                                ui.selectable_value(
                                    &mut self.layer,
                                    Some(Source::Media(layer as u32)),
                                    format!("图层 #{layer} 播完"),
                                )
                                .on_disabled_hover_text("请选择未播完、关闭循环的媒体。");
                            });
                        }
                    }
                }
                if let Some(items) = s["scene"]["countdowns"].as_array() {
                    for item in items {
                        if let (Some(id), Some(secs), Some(left)) = (
                            item["layer"].as_u64(),
                            item["seconds"].as_u64(),
                            item["remaining_ms"].as_u64(),
                        ) {
                            ui.add_enabled_ui(left > 0, |ui| {
                                ui.selectable_value(
                                    &mut self.layer,
                                    Some(Source::Countdown(id as u32, secs as u32)),
                                    format!("计时器 #{id} 归零"),
                                );
                                ui.weak(format!("剩 {} 秒", left.div_ceil(1000)));
                            });
                        }
                    }
                }
                let slides = &s["scene"]["slideshows"];
                if slides["end_trigger"] == true
                    && let Some(items) = slides["items"].as_array()
                {
                    for item in items {
                        if let Some(layer) = item["layer"].as_u64() {
                            let finite =
                                item["total_remaining_ms"].as_u64().is_some_and(|ms| ms > 0);
                            ui.add_enabled_ui(finite, |ui| {
                                ui.selectable_value(
                                    &mut self.layer,
                                    Some(Source::Slideshow(layer as u32)),
                                    format!("图片轮播 #{layer} 播完"),
                                )
                                .on_disabled_hover_text(
                                    "请选用未播完的「停在末张」或「播完隐藏」图片轮播。",
                                );
                            });
                        }
                    }
                }
                if s["scene"]["preload"]["clock_take"] == true {
                    ui.selectable_value(&mut self.layer, Some(Source::Clock), "指定时刻");
                    if self.layer == Some(Source::Clock) {
                        self.clock.show(ui);
                    }
                } else if self.layer == Some(Source::Clock) {
                    self.layer = None;
                    self.clock = Default::default();
                }
                let review = self.plan(s, slot, transition);
                if matches!(self.layer, Some(Source::Slideshow(..))) && review.is_none() {
                    ui.weak("请确认预载仍有效，图片轮播未结束且未循环。");
                }
                if matches!(self.layer, Some(Source::Countdown(..))) && review.is_none() {
                    ui.weak("请确认预载仍有效且选中的画面计时器尚未归零。");
                }
                if ui
                    .add_enabled(review.is_some(), egui::Button::new("安排切场…"))
                    .clicked()
                {
                    self.error = None;
                    self.review = review;
                } else if let Some(plan) = review
                    && s["scene"]["preload"]["automatic_mix"] == true
                {
                    for recall in Recall::choices(s, plan.request.gate).into_iter().flatten() {
                        if ui
                            .button(format!("安排并调用混音 {:?}…", recall.edit.slot))
                            .clicked()
                        {
                            self.error = None;
                            self.review = Some(Review {
                                recall: Some(recall),
                                ..plan.clone()
                            });
                        }
                    }
                }
            });
        }
        if let Some(msg) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, msg);
        }
    }
}
