//! Local scene playlists. The list is edited by scene number. Only a
//! confirmed copy goes to this room's worker, never to a portable template.
mod cue;
pub(crate) use cue::{Library as CardLibrary, hex as card_hex, name as card_label};
mod fades;
pub(crate) mod preset;
mod room;
mod speech;
#[cfg(test)]
mod tests;
mod timing;
use super::{Editor, worker::Run};
use eframe::egui;
use orange_program::scene::{
    MAX_SCENES, Scene,
    playlist::{Event, Hold, HoldWindow, MAX_COMMAND, MAX_ROUNDS, Operation},
    transition::Transition,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: u32,
    hold: Hold,
    transition: Transition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cue: Option<cue::Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media_fade: Option<orange_program::mix::media_fade::Spec>,
}
impl Entry {
    fn new(id: u32) -> Self {
        Self {
            id,
            hold: Hold::Seconds { seconds: 10 },
            transition: Transition::default(),
            cue: None,
            media_fade: None,
        }
    }
    fn scene(self, scenes: &[Scene]) -> Result<&Scene, &'static str> {
        let scene = scenes
            .iter()
            .find(|s| s.id == self.id)
            .ok_or("请替换已删除的场景")?;
        scene.validate()?;
        if self.media_fade.is_some_and(|f| !f.valid()) {
            return Err("请至少选择一路素材音量，目标为 0–100%，时长为 0–10000 毫秒");
        }
        self.transition.validate().map_err(|_| "请检查转场时长")?;
        if !self.hold.after_transition(self.transition) {
            if matches!(self.hold, Hold::SlideshowEnd { .. }) {
                return Err("图片轮播整组时长必须长于本项切入转场");
            }
            return Err("画面倒计时必须长于本项切入转场");
        }
        if !self.hold.supports(scene) {
            if matches!(self.hold, Hold::Countdown { .. }) {
                return Err("画面倒计时已更改，请重新选择计时器");
            }
            if matches!(self.hold, Hold::SlideshowEnd { .. }) {
                return Err("图片轮播内容、时长、显隐或循环方式已变化，请重新选择");
            }
            return Err("请检查停留时间，或选择未循环的媒体图层");
        }
        Ok(scene)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    narrator: Option<speech::Narrator>,
    session: String,
    payload: Value,
}

pub(crate) enum Control<'a> {
    Studio(Option<&'a Run>),
    #[cfg(windows)]
    Room {
        store: &'a crate::room::RoomStore,
        command: &'a mut Option<Value>,
    },
}
impl Control<'_> {
    fn try_command(&mut self, command: Value) -> bool {
        match self {
            Self::Studio(run) => run.is_some_and(|r| r.try_command(command)),
            #[cfg(windows)]
            Self::Room { command: slot, .. } if slot.is_none() => {
                **slot = Some(command);
                true
            }
            #[cfg(windows)]
            Self::Room { .. } => false,
        }
    }
    fn send(&mut self, cmd: Value) {
        match self {
            Self::Studio(Some(run)) => run.send(cmd),
            _ => {
                let _ = self.try_command(cmd);
            }
        }
    }
}

pub(crate) struct Panel {
    entries: Vec<Entry>,
    cards: cue::Library,
    text_confirmed: bool,
    end_after_last: bool,
    start: Option<timing::Choice>,
    speech: speech::Permission,
    room: Option<room::Room>,
    rounds: u32,
    review: Option<Review>,
    note: String,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            entries: vec![],
            cards: Default::default(),
            text_confirmed: false,
            end_after_last: false,
            start: None,
            speech: Default::default(),
            room: None,
            rounds: 1,
            review: None,
            note: String::new(),
        }
    }
}

/// Only a matching worker can advertise an editable fixed hold. The
/// worker rechecks the deadline and visit when it receives the command.
fn hold_controls(ui: &mut egui::Ui, window: HoldWindow, mut send: impl FnMut(Operation)) {
    let current = window.current_seconds;
    let original = window.planned_seconds;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("本次停留 {current} 秒"));
        let mut button = |ui: &mut egui::Ui, label: &str, target: u32| {
            let remaining = window.remaining_after(target);
            let hint = match remaining {
                Some(n) => format!(
                    "本次总共停留 {target} 秒，预计还剩 {:.1} 秒。只调整当前场景，不改变下一轮。",
                    n as f64 / 48000.
                ),
                None => "不能缩短到已用时间内、越过卡片延时或超出时长上限。".to_owned(),
            };
            if ui
                .add_enabled(remaining.is_some(), egui::Button::new(label))
                .on_hover_text(&hint)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                send(Operation::Retime { seconds: target });
            }
        };
        for n in [1, 5, 30, 60] {
            button(ui, &format!("−{n} 秒"), current.saturating_sub(n));
            button(ui, &format!("+{n} 秒"), current.saturating_add(n));
        }
        if original != current {
            button(ui, &format!("恢复计划 {original} 秒"), original);
        }
    });
    if window.minimum_seconds > 1 {
        ui.weak(format!(
            "为保留随场卡片延时，本次至少停留 {} 秒。",
            window.minimum_seconds
        ));
    }
    ui.weak("只改变本次自动切场时间。媒体、卡片和独立下播计时不变。已开始的随场朗读仍会播完。");
}

fn event(s: &Value) -> Option<Event> {
    serde_json::from_value::<Event>(s["scene"]["playlist"].get("event")?.clone())
        .ok()
        .filter(|e| e.valid())
}
pub(super) fn summary(s: &Value) -> Option<String> {
    let list = &s["scene"]["playlist"];
    if list["active"] != true {
        return None;
    }
    let e = event(s)?;
    let rounds = if e.rounds == 0 {
        "循环".into()
    } else {
        e.rounds.to_string()
    };
    let last = list["final_hold"] == true;
    let progress = if list["taking"] == true {
        "正在转场".to_owned()
    } else if list["immediate"] == true {
        "已确认，等待切入".to_owned()
    } else if list["paused"] == true {
        "轮播暂停".to_owned()
    } else if list["slideshow_paused"] == true {
        "等待图片轮播继续".to_owned()
    } else if list["timer_paused"] == true {
        "等待画面计时器继续".to_owned()
    } else if list["narration"]["preparing"] == true {
        "正在合成朗读".to_owned()
    } else if !last && list["ready"] != true {
        "准备中".to_owned()
    } else if list["remaining_ms"] == 0
        && list["card"]["reading"]["started"] == true
        && list["immediate"] != true
    {
        "等待朗读结束".to_owned()
    } else if let Some(ms) = list["remaining_ms"].as_u64() {
        format!("剩余 {} 秒", ms.div_ceil(1000))
    } else {
        (if last { e.finish_after } else { e.wait }).map_or_else(|| "即将切入".into(), Hold::label)
    };
    let progress = if let Some(date) = timing::waiting(e) {
        format!("{date} · {progress}")
    } else {
        progress
    };
    let ending = if e.finish_after.is_some() {
        " · 末项后自动下播"
    } else {
        ""
    };
    Some(format!(
        "轮播 · 第 {}/{rounds} 轮 · 第 {}/{} 项 · {progress}{ending}",
        e.round, e.index, e.total
    ))
}

impl Panel {
    pub(super) fn transitions(&self) -> Vec<(u32, Transition)> {
        self.entries.iter().map(|e| (e.id, e.transition)).collect()
    }
    pub(super) fn change_transition(
        &mut self,
        index: usize,
        expected: &[(u32, Transition)],
        next: Transition,
    ) -> bool {
        if self.review.is_some() || next.validate().is_err() || self.transitions() != expected {
            return false;
        }
        let Some(entry) = self.entries.get_mut(index) else {
            return false;
        };
        entry.transition = next;
        self.note = format!(
            "已更新第 {} 项的切入效果。需要保留时请保存本房间轮播。",
            index + 1
        );
        true
    }

    pub(super) fn sync_cards(&mut self, cards: &[orange_program::scene::card::Spec]) {
        self.cards.update(cards);
    }
    pub(crate) fn clear_review(&mut self) {
        self.end_after_last = false;
        self.text_confirmed = false;
        self.speech = Default::default();
        self.review = None;
    }
    fn check(&self) -> Result<(), &'static str> {
        if self.entries.is_empty() {
            return Err("请先添加场景");
        }
        if self.entries.len() > MAX_SCENES || self.rounds > MAX_ROUNDS {
            return Err("请检查场景数量和轮数");
        }
        self.check_links()
    }
    fn freeze(&self, scenes: &[Scene], s: &Value) -> Result<Review, &'static str> {
        self.check()?;
        let invalid = "请等待本场景就绪，并取消未使用的预载和自动切场";
        let live = &s["scene"];
        if s["source"] != "publishing"
            || s["mode"] != "scene"
            || live["pending"] != false
            || live["media_pending"] != false
            || live["timers"]["pending"] == true
            || live["slideshows"]["pending"] == true
            || !live["preload"].is_null()
            || live["playlist"]["active"] == true
            || live["automatic"]["event"]["phase"] == "armed"
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
        {
            return Err(invalid);
        }
        let mut items = vec![];
        for step in &self.entries {
            if step.hold.operator() && live["playlist_operator"] != true {
                return Err("当前媒体进程不支持等待手动切场，请更新后再试");
            }
            if matches!(step.hold, Hold::SlideshowEnd { .. })
                && live["slideshows"]["end_trigger"] != true
            {
                return Err("当前媒体进程不支持按图片轮播结束切场，请更新后再试");
            }
            let scene = step.scene(scenes)?;
            if let Some(key) = scene.host()
                && s["host"]["digest"] != key
            {
                return Err("列表包含本场没有准备的角色，请更换场景或下场启用该角色");
            }
            let captures = scene.bindings();
            if scene.layers.iter().filter(|l| l.needs_capture()).count() != captures.len() {
                return Err("请先给列表内的采集图层选择来源");
            }
            let mut item = json!({"scene":scene,"captures":captures,"hold":step.hold,"transition":step.transition});
            if let Some(fade) = step.media_fade {
                item["media_fade"] = json!(fade);
            }
            items.push(item);
        }
        let mut payload = json!({"command":"start_playlist","playlist":{
            "items":items,"rounds":self.rounds,"expected":live["version"].as_u64().ok_or(invalid)?,
            "gate":s["standby"]["revision"].as_u64().ok_or(invalid)?,
            "automatic":live["automatic"]["event"]["revision"].as_u64().unwrap_or(0),
            "prior":live["playlist"]["event"]["revision"].as_u64().unwrap_or(0)
        }});
        if self.entries.iter().any(|step| step.media_fade.is_some()) {
            if live["playlist_fade_version"] != 1 {
                return Err("当前媒体进程不支持轮播素材淡变，请更新后再试");
            }
            let status = serde_json::from_value::<orange_program::mix::media_fade::Status>(
                s["media_fade"].clone(),
            )
            .ok()
            .filter(|v| v.valid() && !v.pending)
            .ok_or("请等待现场素材音量确认后重新核对")?;
            payload["playlist"]["fade_revision"] = status.revision.into();
        }
        if let Some(at) = self.start_time(s)? {
            payload["playlist"]["start_at"] = json!(at);
        }
        self.attach(s, &mut payload)?;
        if serde_json::to_vec(&payload)
            .map_err(|_| "无法核对轮播内容")?
            .len() as u64
            + 512
            > MAX_COMMAND
        {
            return Err("列表内容过大，请精简文字或减少场景");
        }
        Ok(Review {
            narrator: if self.has_links() {
                speech::Narrator::current(s)
            } else {
                None
            },
            session: s["session_id"].as_str().ok_or(invalid)?.into(),
            payload,
        })
    }

    fn finish_condition(&self, s: &Value) -> Result<Option<Hold>, &'static str> {
        if !self.end_after_last {
            return Ok(None);
        }
        if self.rounds == 0 || s["scene"]["playlist_finish"] != true {
            return Err("请使用支持自动下播的媒体进程，并设置有限轮数");
        }
        let last = self.entries.last().ok_or("请先添加场景")?;
        if !last.hold.can_finish() {
            return Err("末项等待手动切场时不能自动下播，请更换末项条件");
        }
        if last.cue.is_some_and(|c| {
            !orange_program::scene::playlist::delay_fits(
                c.delay_seconds,
                last.hold,
                last.transition,
                false,
            )
        }) {
            return Err("末项卡片延时须短于停留时间，请返回编辑");
        }
        Ok(Some(last.hold))
    }
    fn submit(
        &mut self,
        scenes: &[Scene],
        s: &Value,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<(), &'static str> {
        if self.has_links() && !self.text_confirmed {
            return Err("请先确认随场信息卡文字");
        }
        let ending = self.finish_condition(s)?;
        self.end_after_last = false;
        self.text_confirmed = false;
        let mut approved = self.review.take().ok_or("请先核对场景轮播")?;
        if approved != self.freeze(scenes, s)? {
            return Err("列表、设备或本场状态已改变，请重新核对");
        }
        self.authorize_speech(scenes, &mut approved.payload, approved.narrator)?;
        if let Some(hold) = ending {
            approved.payload["playlist"]["finish_after"] = json!(hold);
        }
        self.start = None;
        if !send(approved.payload) {
            return Err("控制通路忙，请稍后重试");
        }
        Ok(())
    }

    fn active(&mut self, ui: &mut egui::Ui, run: &mut Control<'_>, s: &Value, e: Event) {
        let list = &s["scene"]["playlist"];
        self.clear_review();
        self.note.clear();
        self.start = None;
        ui.group(|ui| {
            ui.strong(summary(s).unwrap_or_default());
            let name = list["target_name"].as_str().unwrap_or("待切场景");
            let taking = list["taking"] == true;
            let final_hold = list["final_hold"] == true;
            let kind = if final_hold {
                "末项播出中"
            } else if taking {
                "切入中"
            } else {
                "下一项"
            };
            ui.label(format!("{kind} · {name} · {}", e.transition.effect.description()));
            if !final_hold && let Some(delay) = list["next_delay_seconds"].as_u64() {
                ui.weak(format!("下一项切入 {delay} 秒后显示信息卡"));
            }
            fades::active(ui,s);
            let captures = list["captures"].as_u64().unwrap_or(0);
            if captures > 0 && !final_hold {
                let label = format!("待切画面含 {captures} 个采集图层，准备时会提前接入。");
                ui.colored_label(ui.visuals().warn_fg_color, label);
            }
            let paused = list["paused"] == true;
            let hold = if final_hold { e.finish_after } else { e.wait };
            let manual = hold.is_some_and(Hold::operator);
            if !taking && list["immediate"] != true {
                match hold {
                    Some(Hold::Operator {}) => {
                        ui.strong("等待手动切场 · 当前场景继续播出");
                        ui.weak("下一项就绪后，确认切入才会继续轮播。确认会结束当前随场朗读。暂停后须先继续轮播。");
                    }
                    Some(Hold::MediaEnd { layer }) => {
                        ui.weak(format!("等待当前图层 #{layer} 播完。开启循环会停止轮播。"));
                    }
                    Some(Hold::SlideshowEnd { layer, .. }) => {
                        ui.weak(format!("等待图片轮播 #{layer} 播完。翻页、重播或暂停图片将改变触发时间。"));
                        if paused && list["slideshow_paused"] != true {
                            ui.weak("暂停场景轮播不会暂停图片。如果图片已播完，继续轮播会触发切场或已确认的自动下播。");
                        }
                    }
                    _ => ()
                }
            }
            let scheduled=timing::waiting(e).is_some();
            if scheduled{
                ui.weak("定时等待期间可提前开始或停止轮播。切入后可暂停。");
            }
            let changing = taking || list["immediate"] == true;
            let mut send = |op: Operation| {
                run.send(json!({
                    "command":"edit_playlist","operation":op,"run":e.run,"revision":e.revision
                }));
            };
            if !changing && !final_hold && !scheduled
                && let Some(Hold::Seconds {seconds}) = hold
                && let Ok(window) = serde_json::from_value::<HoldWindow>(list["hold_window"].clone())
                && window.current_seconds == seconds
            {
                hold_controls(ui,window,&mut send);
            }
            if paused && list["timer_paused"] != true && matches!(hold, Some(Hold::Countdown { .. })) {
                ui.weak("计时器继续运行。若已归零，继续轮播将触发切换或已确认的自动下播。");
            }
            if let Some(hold) = e.finish_after {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("末项{}后停止本场所有推流和录像。", hold.label()),
                );
                if ui.button("取消自动下播").clicked() {
                    send(Operation::KeepLive);
                }
                if final_hold && paused && matches!(hold, Hold::MediaEnd { .. }) {
                    ui.weak("暂停轮播不暂停媒体。若媒体已结束，继续轮播会立即下播。");
                }
            }
            ui.horizontal_wrapped(|ui| {
                let pause = if paused {
                    "继续轮播"
                } else {
                    "暂停轮播"
                };
                if ui
                    .add_enabled(!changing&&!scheduled, egui::Button::new(pause))
                    .clicked()
                {
                    send(if paused {
                        Operation::Resume
                    } else {
                        Operation::Pause
                    });
                }
                let next = !changing && !paused && list["ready"] == true;
                if !final_hold && ui
                    .add_enabled(next, egui::Button::new(if manual {"确认切入下一项"}else if scheduled{"立即开始轮播"}else{"提前切入下一项"}))
                    .clicked()
                {
                    send(if manual { Operation::Release } else { Operation::Next });
                }
                if ui.button("停止轮播").clicked() {
                    send(Operation::Stop);
                }
            });
            ui.weak("暂停不影响当前媒体播放。停止轮播会取消轮播下播，保留当前节目。已开始的转场会完成。");
        });
    }
    fn row(
        ui: &mut egui::Ui,
        i: usize,
        len: usize,
        entry: &mut Entry,
        scenes: &[Scene],
        cards: &cue::Library,
        last: bool,
    ) -> Option<Edit> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("第 {} 项", i + 1));
            let current = scenes.iter().find(|s| s.id == entry.id);
            egui::ComboBox::from_id_salt("scene")
                .selected_text(current.map_or("场景已删除", |s| s.name.as_str()))
                .show_ui(ui, |ui| {
                    for scene in scenes {
                        if ui
                            .selectable_value(
                                &mut entry.id,
                                scene.id,
                                format!("#{} · {}", scene.id, scene.name),
                            )
                            .changed()
                        {
                            entry.hold = Hold::Seconds { seconds: 10 };
                            entry.cue = None;
                            entry.media_fade = None;
                        }
                    }
                });
            if ui.add_enabled(i > 0, egui::Button::new("上移")).clicked() {
                action = Some(Edit::Up(i));
            }
            if ui
                .add_enabled(i + 1 < len, egui::Button::new("下移"))
                .clicked()
            {
                action = Some(Edit::Down(i));
            }
            if ui.button("移除").clicked() {
                action = Some(Edit::Remove(i));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("切入");
            let mut controls = crate::relay::transitions::Panel::default();
            controls.set(entry.transition);
            controls.settings(ui);
            entry.transition = controls.selected();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("切入后");
            if ui
                .selectable_label(matches!(entry.hold, Hold::Seconds { .. }), "停留")
                .clicked()
                && !matches!(entry.hold, Hold::Seconds { .. })
            {
                entry.hold = Hold::Seconds { seconds: 10 };
            }
            if let Hold::Seconds { seconds } = &mut entry.hold {
                ui.add(
                    egui::DragValue::new(seconds)
                        .range(1..=orange_program::end_timer::MAX_SECONDS)
                        .suffix(" 秒"),
                );
            }
            ui.selectable_value(&mut entry.hold, Hold::Operator {}, "等待手动切场");
            if let Some(scene) = scenes.iter().find(|s| s.id == entry.id) {
                for (layer, show) in scene.finite_slideshows() {
                    ui.selectable_value(
                        &mut entry.hold,
                        Hold::SlideshowEnd {
                            layer,
                            duration_ms: show.duration_ms(),
                        },
                        format!("图片轮播 #{layer} 播完"),
                    );
                }
                for (layer, seconds) in scene.countdowns() {
                    ui.selectable_value(
                        &mut entry.hold,
                        Hold::Countdown { layer, seconds },
                        format!("计时器 #{layer} 归零（{seconds} 秒）"),
                    );
                }
                for (layer, clip) in scene.clips() {
                    if !clip.repeat {
                        ui.selectable_value(
                            &mut entry.hold,
                            Hold::MediaEnd { layer },
                            format!("图层 #{layer} 播完"),
                        );
                    }
                }
            }
        });
        if let Hold::SlideshowEnd { duration_ms, .. } = entry.hold {
            ui.weak(format!(
                "图片轮播共 {:.2} 秒，从转场首帧开始。暂停场景轮播时图片仍可继续播放。",
                duration_ms as f64 / 1000.
            ));
        }
        if matches!(entry.hold, Hold::Countdown { .. }) {
            ui.weak("计时从第一帧开始，包含切入转场。暂停轮播时画面继续计时。");
        }
        if entry.hold.operator() {
            if i + 1 == len && last {
                ui.weak("本轮结束后保留末项，不能设置轮播自动下播。");
            } else if i + 1 == len {
                ui.weak("每次回到首项前等待确认。有限轮播结束后保留末项，不能设置轮播自动下播。");
            } else {
                ui.weak("当前场景持续播出，确认切入后才播放下一项。");
            }
        } else if last {
            ui.weak("默认切入末项后保留画面。若在核对时勾选自动下播，将按此条件结束本场。");
        }
        cards.row(ui, entry, last);
        fades::row(ui, &mut entry.media_fade);
        if let Err(msg) = entry.scene(scenes) {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
        action
    }
    fn edit(&mut self, ui: &mut egui::Ui, scenes: &[Scene], current: Option<u32>, files: bool) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    current.is_some() && self.entries.len() < MAX_SCENES,
                    egui::Button::new("添加当前预览"),
                )
                .clicked()
                && let Some(id) = current
            {
                self.entries.push(Entry::new(id));
            }
            if ui
                .add_enabled(
                    self.entries.is_empty() && !scenes.is_empty(),
                    egui::Button::new("按场景顺序填入"),
                )
                .clicked()
            {
                self.entries = scenes.iter().map(|s| Entry::new(s.id)).collect();
            }
            if self.entries.is_empty()
                && ui
                    .add_enabled(scenes.len() >= 2, egui::Button::new("填入配色示例"))
                    .on_hover_text(
                        "交替使用前两个已保存场景，生成五项轮播草稿。请核对内容和采集来源。",
                    )
                    .clicked()
            {
                self.note = self
                    .color_tour(scenes)
                    .err()
                    .unwrap_or("已用前两个场景生成配色示例。可在转场预演中逐项查看。")
                    .into();
            }
            if self.entries.is_empty()
                && ui
                    .add_enabled(scenes.len() >= 2, egui::Button::new("填入滑动示例"))
                    .on_hover_text(
                        "用前两个已保存场景演示四个方向的覆盖和移出，共九项。请先核对布局和设备。",
                    )
                    .clicked()
            {
                self.note = self
                    .slide_tour(scenes)
                    .err()
                    .unwrap_or("已填入滑动示例。可在转场预演中逐项查看。")
                    .into();
            }
            if self.entries.is_empty()
                && ui.add_enabled(scenes.len()>=2,egui::Button::new("填入缩放示例"))
                    .on_hover_text("用前两个已保存场景演示从左下、右下放大和缩回，共五项。请先核对布局和设备。")
                    .clicked()
            {
                self.note=self.zoom_tour(scenes).err().unwrap_or("已填入缩放示例。可在转场预演中逐项查看。").into();
            }
        });
        if !self.entries.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let mut continuous = self.rounds == 0;
                if ui.checkbox(&mut continuous, "持续循环").changed() {
                    self.rounds = if continuous { 0 } else { 1 };
                }
                if !continuous {
                    ui.add(
                        egui::DragValue::new(&mut self.rounds)
                            .range(1..=MAX_ROUNDS)
                            .suffix(" 轮"),
                    );
                }
            });
        }
        if !self.entries.is_empty() {
            ui.weak("可从本房间已保存的卡组选择随场信息卡。更换场景时会清除该项关联。");
        }
        let mut action = None;
        let len = self.entries.len();
        egui::ScrollArea::vertical()
            .max_height(280.)
            .id_salt("playlist-rows")
            .show(ui, |ui| {
                for (i, entry) in self.entries.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        if let Some(edit) = Self::row(
                            ui,
                            i,
                            len,
                            entry,
                            scenes,
                            &self.cards,
                            self.rounds == 1 && i + 1 == len,
                        ) {
                            action = Some(edit);
                        }
                    });
                    ui.separator();
                }
            });
        match action {
            Some(Edit::Up(i)) => self.entries.swap(i - 1, i),
            Some(Edit::Down(i)) => self.entries.swap(i, i + 1),
            Some(Edit::Remove(i)) => {
                self.entries.remove(i);
            }
            None => {}
        }
        if files {
            self.files(ui, scenes);
        }
    }
    fn check_list(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        ui.strong(if self.rounds == 0 {
            "持续循环，直到停止轮播或下播".to_owned()
        } else {
            format!("共 {} 轮", self.rounds)
        });
        self.speech_options(ui, scenes);
        if self.entries.iter().any(|v| v.media_fade.is_some()) {
            ui.colored_label(ui.visuals().warn_fg_color,"轮播会按各项调整素材音量，最后的比例在轮播结束后保留。本次轮播内手动应用过的通路，后续以现场操作为准。");
        }
        if self
            .entries
            .iter()
            .enumerate()
            .any(|(i, e)| e.hold.operator() && (self.rounds != 1 || i + 1 < self.entries.len()))
        {
            ui.colored_label(ui.visuals().warn_fg_color, "含手动切场。离开中控后仍会等待确认。媒体、卡片与独立下播计时继续运行，下一项可能提前采集。");
        }
        let narrator = self.narrator();
        let mut sources = [0usize; 3];
        for e in &self.entries {
            if let Ok(scene) = e.scene(scenes) {
                for layer in scene.layers.iter().filter(|l| l.needs_capture()) {
                    if let orange_program::scene::Input::Capture { source, .. } = &layer.input {
                        use orange_program::scene::capture::Kind;
                        sources[match source {
                            Kind::Window => 0,
                            Kind::Display => 1,
                            Kind::Camera => 2,
                        }] += 1;
                    }
                }
            }
        }
        if sources != [0; 3] {
            let [windows, displays, cameras] = sources;
            let hint = format!(
                "每轮含窗口 {windows}、显示器 {displays}、摄像头 {cameras} 个采集图层，准备下一项时即接入。"
            );
            ui.colored_label(ui.visuals().warn_fg_color, hint);
        }
        egui::ScrollArea::vertical()
            .max_height(240.)
            .id_salt("playlist-check")
            .show(ui, |ui| {
                for (index, entry) in self.entries.iter().enumerate() {
                    if let Ok(scene) = entry.scene(scenes) {
                        let hold = if !self.end_after_last
                            && self.rounds == 1
                            && index + 1 == self.entries.len()
                        {
                            "切入后停留".into()
                        } else {
                            entry.hold.label()
                        };
                        ui.label(format!(
                            "{}. #{} {} · {} · {hold}",
                            index + 1,
                            scene.id,
                            scene.name,
                            if entry.transition.duration_ms == 0 {
                                entry.transition.effect.description()
                            } else {
                                format!(
                                    "{} {} ms",
                                    entry.transition.effect.description(),
                                    entry.transition.duration_ms
                                )
                            }
                        ));
                        if let Hold::SlideshowEnd { layer, .. } = entry.hold
                            && scene
                                .finite_slideshows()
                                .any(|(id, show)| id == layer && show.start_paused)
                        {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "此组图片上场时暂停，需手动继续播放。",
                            );
                        }
                        if let Some(fade) = entry.media_fade {
                            ui.strong(fade.description());
                        }
                        self.cards.review(ui, *entry);
                        if narrator.is_some_and(|n| n.available(*entry, scenes)) {
                            ui.push_id(("narration", index), |ui| {
                                if ui
                                    .checkbox(
                                        &mut self.speech.selected[index],
                                        format!("朗读第 {} 项正文", index + 1),
                                    )
                                    .changed()
                                {
                                    self.speech.confirmed = false;
                                }
                            });
                        }
                        for layer in &scene.layers {
                            if layer.needs_capture()
                                && let orange_program::scene::Input::Capture { source, .. } =
                                    &layer.input
                            {
                                let kind = match source {
                                    orange_program::scene::capture::Kind::Camera => "摄像头",
                                    orange_program::scene::capture::Kind::Window => "窗口",
                                    orange_program::scene::capture::Kind::Display => "显示器",
                                };
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("确认后准备此项时会提前采集{kind}图层 #{}", layer.id),
                                );
                            }
                        }
                    }
                }
            });
        self.describe_start(ui);
    }

    /// Return true while a playlist owns the switcher or is being reviewed.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &Editor,
        live: Option<(&Run, &Value)>,
        enabled: bool,
        cards: &[orange_program::scene::card::Spec],
    ) -> bool {
        self.show_with(
            ui,
            editor,
            live.map(|(_, s)| s),
            enabled,
            cards,
            Control::Studio(live.map(|(r, _)| r)),
        )
    }

    pub(crate) fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        editor: &Editor,
        live: Option<&Value>,
        enabled: bool,
        cards: &[orange_program::scene::card::Spec],
        mut control: Control<'_>,
    ) -> bool {
        self.cards.update(cards);
        self.reset_stale_start(live);
        let run = &mut control;
        if let Some(s) = live {
            cue::live(ui, s, run);
            speech::live(ui, &s["scene"]["playlist"], run);
        }
        if let Some(s) = live
            && let Some(e) = event(s)
        {
            if s["scene"]["playlist"]["active"] == true {
                self.active(ui, run, s, e);
                self.save_while_running(ui, editor, run);
                return true;
            } else if s["scene"]["version"] == e.version {
                ui.weak(e.phase.label());
            }
        }
        if live.is_none() || !enabled {
            self.clear_review();
        }
        let mut sent = false;
        let shown = egui::CollapsingHeader::new("场景轮播")
            .id_salt("studio-playlist")
            .show(ui, |ui| {
                let scenes = editor.saved_scenes();
                if editor.pending() {
                    self.clear_review();
                    ui.label("请先完成场景保存。");
                    return;
                }
                if let Some(snapshot) = live
                    && self.review.is_some()
                    && self.freeze(&scenes, snapshot).ok() != self.review
                {
                    self.clear_review();
                    self.note = "时间、场景、设备、素材音量或随场卡片状态发生变化，请重新核对。".into();
                }
                if let (Some(snapshot), true) = (live, self.review.is_some()) {
                    #[cfg(windows)]
                    if matches!(run,Control::Room{..}){
                        ui.colored_label(ui.visuals().warn_fg_color,"离开中控后仍会按本次确认的内容自动切场、显示随场卡片并执行已授权的朗读。要取消，请先停止轮播。");
                    }
                    if self.changed_scenes(&scenes) {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "部分场景与房间保存的版本不同。请重新核对本次将要使用的内容。",
                        );
                    }
                    if self.entries.last().is_some_and(|e| e.hold.operator()) {
                        self.end_after_last=false;
                        ui.weak("末项等待手动切场，轮播结束时保留画面，不会自动下播。");
                    } else if self.rounds > 0 && snapshot["scene"]["playlist_finish"] == true {
                        ui.checkbox(&mut self.end_after_last, "本次轮播末项播完后自动下播");
                    } else {
                        self.end_after_last = false;
                    }
                    if self.end_after_last
                        && let Some(entry) = self.entries.last()
                    {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!(
                                "最后一轮末项{}后将关闭本场所有推流和录像。后台也会执行。",
                                entry.hold.label()
                            ),
                        );
                        ui.weak("已开始的随场朗读会播完。定时结束和手动下播仍可提前结束本场。");
                    }
                    self.check_list(ui, &scenes);
                    let display = self.confirm_cards(ui, snapshot);
                    let end = self.finish_condition(snapshot);
                    if let Err(message) = end {
                        ui.colored_label(ui.visuals().warn_fg_color, message);
                    }
                    let ready = self.confirm_speech(ui, snapshot) && display && end.is_ok();
                    let confirm = if self.start.is_some()&&self.end_after_last {"确认定时轮播并自动下播"}else if self.start.is_some(){"确认定时轮播"}else if self.end_after_last {
                        "确认轮播并自动下播"
                    } else {
                        "确认开始轮播"
                    };
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(ready, egui::Button::new(confirm)).clicked() {
                            #[cfg(windows)]
                            if let Control::Room{store,..}=run&&let Err(reason)=self.check_room_review(store,&scenes){
                                self.clear_review();
                                self.note=reason.into();
                                return;
                            }
                            match self.submit(&scenes, snapshot, |cmd| run.try_command(cmd)) {
                                Ok(()) => {
                                    sent = true;
                                    self.note = "已提交，请核对轮播状态。".into();
                                }
                                Err(e) => self.note = e.into(),
                            }
                        }
                        if ui.button("返回编辑").clicked() {
                            self.clear_review();
                        }
                    });
                } else {
                    self.edit(ui, &scenes, editor.ready().map(|s| s.id), live.is_none());
                    self.storage(ui, &scenes,run);
                    if let Some(snapshot) = live {
                        self.choose_start(ui,snapshot);
                        if ui
                            .add_enabled(
                                enabled && !self.entries.is_empty(),
                                egui::Button::new("核对轮播…"),
                            )
                            .clicked()
                        {
                            match self.freeze(&scenes, snapshot) {
                                Ok(review) => {
                                    self.clear_review();
                                    self.review = Some(review);
                                    self.note.clear();
                                }
                                Err(e) => self.note = e.into(),
                            }
                        }
                    } else {
                        ui.weak("开始录制或推流后，请在此核对并启动轮播。");
                    }
                }
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
            });
        if shown.body_returned.is_none() {
            self.clear_review();
        }
        sent || self.review.is_some()
    }
}

enum Edit {
    Up(usize),
    Down(usize),
    Remove(usize),
}
