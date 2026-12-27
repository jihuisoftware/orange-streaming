//! Explicit per-show permission. Neither the saved list nor a handoff
//! grants permission to read text aloud.
use super::{Entry, MAX_SCENES, Panel, Scene, Value, egui, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Narrator {
    System,
    Presenter(u64),
}

impl Narrator {
    pub(super) fn current(s: &Value) -> Option<Self> {
        match s["card"]["narrator"].as_str()? {
            "system" if s["host"].is_null() => Some(Self::System),
            "host" if s["handoff"]["human"] == false && s["handoff"]["pending"] == false => {
                s["handoff"]["revision"].as_u64().map(Self::Presenter)
            }
            _ => None,
        }
    }
    pub(super) fn available(self, entry: Entry, scenes: &[Scene]) -> bool {
        entry.cue.is_some()
            && entry
                .scene(scenes)
                .is_ok_and(|scene| scene.host().is_some() == matches!(self, Self::Presenter(_)))
    }
}

#[derive(Default)]
pub(super) struct Permission {
    pub selected: [bool; MAX_SCENES],
    pub confirmed: bool,
}

impl Panel {
    pub(super) fn narrator(&self) -> Option<Narrator> {
        self.review.as_ref()?.narrator
    }
    pub(super) fn speech_options(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        if !self.has_links() {
            return;
        }
        let Some(narrator) = self.narrator() else {
            ui.weak("当前仅可显示卡片。真人接管、仅展示形象或旧版媒体进程不支持朗读。");
            return;
        };
        let eligible = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| narrator.available(*e, scenes).then_some(i))
            .collect::<Vec<_>>();
        if eligible.is_empty() {
            ui.weak("启用虚拟主持时，只能朗读含本场主持形象的场景卡片。");
            return;
        }
        let mut all = eligible.iter().all(|i| self.speech.selected[*i]);
        if ui.checkbox(&mut all, "朗读全部可用卡片正文").changed() {
            for index in eligible {
                self.speech.selected[index] = all;
            }
            self.speech.confirmed = false;
        }
        ui.weak(match narrator {
            Narrator::System => "使用系统默认中文语音，无需虚拟主持。也可以在下方逐项选择。",
            Narrator::Presenter(_) => {
                "使用本场主持音色。也可以在下方逐项选择。节目单和人工插播优先，冲突时跳过本次朗读。"
            }
        });
    }
    pub(super) fn confirm_speech(&mut self, ui: &mut egui::Ui, s: &Value) -> bool {
        let total = self.speech.selected.iter().filter(|v| **v).count();
        if total == 0 {
            return true;
        }
        ui.weak(format!("每轮朗读 {total} 项正文，不读标题。首次切场前合成。朗读未结束时会延长卡片和场景停留，手动提前切入会截断。"));
        ui.weak("声音走「角色语音」通道。请检查推流和录制的音量与路由。");
        let levels = &s["mix"]["levels"];
        if levels["mute_all"] == true
            || levels["presenter"]["muted"] == true
            || levels["presenter"]["percent"] == 0
        {
            ui.colored_label(ui.visuals().warn_fg_color, "当前角色语音已静音或音量为零。");
        }
        ui.checkbox(&mut self.speech.confirmed, "确认本次轮播可公开朗读所选正文");
        self.speech.confirmed
    }
    pub(super) fn authorize_speech(
        &mut self,
        scenes: &[Scene],
        payload: &mut Value,
        narrator: Option<Narrator>,
    ) -> Result<(), &'static str> {
        let choice = std::mem::take(&mut self.speech);
        let mut items = Vec::new();
        for (index, selected) in choice.selected.into_iter().enumerate() {
            if !selected {
                continue;
            }
            if !choice.confirmed
                || !self
                    .entries
                    .get(index)
                    .is_some_and(|e| narrator.is_some_and(|n| n.available(*e, scenes)))
            {
                return Err("请重新核对随场朗读授权");
            }
            items.push(index + 1);
        }
        if !items.is_empty() {
            let revision = match narrator {
                Some(Narrator::Presenter(v)) => Some(v),
                Some(Narrator::System) => None,
                None => return Err("本场不支持随场朗读"),
            };
            payload["playlist"]["narration"] = json!({"items":items,"host_revision":revision});
        }
        Ok(())
    }
}

pub(super) fn live(ui: &mut egui::Ui, list: &Value, run: &mut super::Control<'_>) {
    let status = &list["narration"];
    let card = &list["card"];
    let line = &card["reading"];
    let id = status["run"]
        .as_u64()
        .or_else(|| line.is_object().then(|| card["run"].as_u64()).flatten());
    let Some(id) = id else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if status["preparing"] == true {
            ui.spinner();
            ui.label("正在合成随场朗读…");
        } else if line["started"] == true {
            let remain = line["remaining_ms"]
                .as_u64()
                .unwrap_or_default()
                .div_ceil(1000);
            ui.label(if list["paused"] == true {
                format!("朗读已暂停 · 剩余 {remain} 秒")
            } else {
                format!("正在朗读 · 剩余 {remain} 秒")
            });
        } else {
            ui.label("随场朗读已启用");
        }
        if ui.button("停止本次轮播朗读").clicked() {
            run.send(json!({"command":"mute_narration","run":id}));
        }
    });
}
