//! The studio has one local script notebook. Only an explicit opt-in for
//! this run can attach its contents to a broadcast. Portable scenes keep
//! the actor digest and never include this notebook or live messages.
pub(crate) mod answer_history;
mod controls;
pub(crate) mod response_time;
use crate::relay::scenes::Editor;
pub(super) use controls::Live;
#[cfg(windows)]
pub(crate) use controls::dictation::{Route as VoiceRoute, Voice as Questions};
#[cfg(windows)]
pub(crate) use controls::model::Model as RoomModel;
use eframe::egui;
use orange_program::rundown::Rundown;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 1024 * 1024;
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub(crate) version: u8,
    pub(crate) name: String,
    pub(crate) opening: String,
    pub(crate) sheet: Rundown,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) preferred_actor: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) confirm_voice: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "default_slate")]
    pub(crate) standby: orange_program::standby::Slate,
}
fn default_slate(slate: &orange_program::standby::Slate) -> bool {
    slate == &orange_program::standby::Slate::default()
}

#[test]
fn ordinary_notebooks_keep_the_legacy_field_set() {
    let value = serde_json::to_value(Plan::default()).unwrap();
    let obj = value.as_object().unwrap();
    assert_eq!(obj.len(), 4);
    for key in ["version", "name", "opening", "sheet"] {
        assert!(obj.contains_key(key));
    }
    assert!(serde_json::from_value::<Plan>(value).unwrap().valid());
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            version: 1,
            name: "场景主持人".into(),
            standby: Default::default(),
            preferred_actor: None,
            confirm_voice: Default::default(),
            opening: String::new(),
            sheet: Rundown {
                review_answers: true,
                show_captions: true,
                ..Default::default()
            },
        }
    }
}
pub(crate) fn check_backup(path: &Path) -> io::Result<()> {
    Plan::load(path).map(drop)
}

impl Plan {
    pub(crate) fn valid(&self) -> bool {
        self.version == 1
            && self.name.chars().count() <= 128
            && self.opening.chars().count() <= 2000
            && self.sheet.validate(false).is_ok()
            && self.standby.validate().is_ok()
            && self.preferred_actor.as_ref().is_none_or(|id| {
                id.len() == 64
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            })
            && self
                .confirm_voice
                .iter()
                .all(|id| self.sheet.presenters.contains_key(id))
    }
    pub(crate) fn load(path: &Path) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        if file.metadata()?.len() > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let plan: Self = serde_json::from_reader(io::BufReader::new(file))?;
        if !plan.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(plan)
    }
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        serde_json::to_writer(tmp.as_file_mut(), self)?;
        tmp.flush()?;
        if tmp.as_file().metadata()?.len() > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn write_rehearsal(dir: &Path, draft: &orange_program::team::Draft) -> io::Result<()> {
    if !draft.validate() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Plan {
        version: 1,
        name: draft.title.clone(),
        opening: draft.opening.clone(),
        sheet: draft.rundown.clone(),
        ..Default::default()
    }
    .save(&dir.join("presenter.json"))
}
#[derive(Default)]
pub(super) struct Draft {
    pub visible: bool,
    pub enabled: bool,
    path: Option<PathBuf>,
    damaged: bool,
    dirty: bool,
    plan: Plan,
    programme: crate::programme::Editor,
    presenter: crate::presenter::Editor,
}
impl Draft {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("presenter.json");
        match Plan::load(&path) {
            Ok(plan) => Self {
                path: Some(path),
                plan,
                ..Default::default()
            },
            Err(_) => Self {
                damaged: true,
                ..Default::default()
            },
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn team_source<'a>(&'a self, title: &'a str) -> Option<crate::team::Local<'a>> {
        (!self.damaged && !self.dirty).then_some(crate::team::Local {
            title,
            opening: &self.plan.opening,
            rundown: &self.plan.sheet,
        })
    }
    pub(super) fn prompt_source(&self) -> Option<(&str, &Rundown)> {
        (!self.damaged && !self.dirty).then_some((&self.plan.opening, &self.plan.sheet))
    }
    pub(super) fn studio_materials(&self) -> &[orange_program::materials::Card] {
        if self.damaged || self.dirty {
            &[]
        } else {
            &self.plan.sheet.materials.cards
        }
    }

    pub(super) fn standby_settings(&mut self, ui: &mut egui::Ui) {
        if self.damaged {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("内置暂停画面");
            let mut message = self.plan.standby.message.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut message).char_limit(24))
                .changed()
            {
                self.plan.standby.message = message;
                self.save();
            }
            if ui.button("恢复默认提示").clicked() {
                self.plan.standby = Default::default();
                self.save();
            }
        });
        if self.plan.standby.validate().is_err() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "请输入 1–24 个可见字符，或恢复默认提示。",
            );
        } else if self.dirty {
            ui.colored_label(ui.visuals().warn_fg_color, "暂停提示或主持设置尚未保存。");
        }
    }
    pub(super) fn standby(&self) -> &orange_program::standby::Slate {
        &self.plan.standby
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn preferred_actor(&self) -> Option<&str> {
        self.plan.preferred_actor.as_deref()
    }
    pub(super) fn review(&mut self, review: crate::programme::reuse::Review) {
        self.programme.review(review);
        self.visible = true;
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    pub fn review_required(&self) -> bool {
        self.plan.sheet.review_answers
    }
    pub fn freeze(
        &self,
        editor: &Editor,
        required: Option<&str>,
    ) -> Result<Option<Value>, &'static str> {
        if !self.enabled && required.is_none() {
            return Ok(None);
        }
        let asset = editor.programme_host().ok_or("请先选择要预载的形象")?;
        let digest = asset.content_digest().map_err(|_| "无法识别角色版本")?;
        if required.is_some_and(|key| key != digest) {
            return Err("当前场景与所选角色版本不符");
        }
        if !self.enabled {
            return Ok(Some(
                json!({"asset":asset,"name":"场景形象","visual_only":true}),
            ));
        }
        if self.dirty || self.damaged || !self.plan.valid() {
            return Err("请先保存有效的主持草稿");
        }
        if self.plan.confirm_voice.contains(digest) {
            return Err("请先为移交的主持人选择或确认本机音色");
        }
        let name = self.plan.name.trim();
        if name.is_empty() {
            return Err("请填写主持人名称");
        }
        let mut sheet = self.plan.sheet.clone();
        sheet.freeze(Some(digest));
        sheet
            .validate(true)
            .map_err(|_| "请检查主持设置、节目段落和资料")?;
        Ok(Some(
            json!({"asset":asset,"name":name,"opening":self.plan.opening.trim(),"rundown":sheet}),
        ))
    }
    fn save(&mut self) {
        self.dirty = self
            .path
            .as_ref()
            .is_none_or(|p| self.plan.save(p).is_err());
    }
    pub fn show(&mut self, ui: &mut egui::Ui, editor: &Editor) {
        if !self.visible {
            return;
        }
        ui.group(|ui| self.settings(ui, editor));
    }
    fn settings(&mut self, ui: &mut egui::Ui, editor: &Editor) {
        if self.damaged {
            ui.colored_label(ui.visuals().error_fg_color,"主持草稿无法读取，已保留原文件。请备份并检查 SceneStudio 目录下的 presenter.json。普通场景仍可输出。");
            return;
        }
        let key = editor
            .programme_host()
            .and_then(|a| a.content_digest().ok());
        ui.horizontal_wrapped(|ui| {
            ui.strong("虚拟主持");
            ui.checkbox(&mut self.enabled, "本场启用主持");
            ui.weak("工作台内自动保存 · 重新打开后需再次启用");
        });
        ui.weak("可先用普通场景开播，切入同一版本的形象后开始播报。只做固定播报无需模型。主持设置与资料不随场景包导出。");
        let p = &mut self.plan;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("主持人名称");
            changed |= ui
                .add(egui::TextEdit::singleline(&mut p.name).char_limit(128))
                .changed();
            if let Some(id) = key {
                ui.weak(format!(
                    "角色版本 {}",
                    id.chars().take(12).collect::<String>()
                ));
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, "请在顶栏选择主持形象");
            }
        });
        if let Some(id) = key {
            changed |= self
                .presenter
                .show(ui, &mut p.sheet, id, std::iter::empty());
            if p.confirm_voice.contains(id) {
                if p.sheet
                    .presenters
                    .get(id)
                    .is_some_and(|v| !v.voice.id.is_empty())
                {
                    p.confirm_voice.remove(id);
                    changed = true;
                } else {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "来源电脑的音色不会移交。请重新选择本机音色，或确认使用默认音色。",
                    );
                    if ui.button("确认使用本机默认音色").clicked() {
                        p.confirm_voice.remove(id);
                        changed = true;
                    }
                }
            }
        }
        ui.label("开场词 · 仅首次出场播一次，可留空");
        changed |= ui
            .add(
                egui::TextEdit::multiline(&mut p.opening)
                    .char_limit(2000)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2),
            )
            .changed();
        changed |= self.programme.reuse(ui, &mut p.opening, &mut p.sheet);
        changed |= self.programme.edit(ui, &mut p.sheet, None, &mut |_| {});
        if changed {
            p.confirm_voice
                .retain(|key| p.sheet.presenters.contains_key(key));
            self.save();
        }
        if self.dirty {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "主持草稿未保存。请核对资料编号、长度和目录权限。",
            );
            if ui.small_button("重试保存主持草稿").clicked() {
                self.save();
            }
        }
    }
    pub fn confirmation(&self, ui: &mut egui::Ui, config: &Value) {
        if !self.enabled {
            return;
        }
        let host = &config["scene_host"];
        let rundown = &host["rundown"];
        let segments = rundown["items"].as_array().map_or(0, Vec::len);
        let cards = rundown["materials"]["cards"].as_array().map_or(0, Vec::len);
        let name = host["name"].as_str().unwrap_or_default();
        let opening = if host["opening"] == "" {
            "无开场词"
        } else {
            "含开场词"
        };
        ui.strong(format!(
            "主持 {name} · {opening} · {segments} 段 · {cards} 条已审核资料"
        ));
        let marks = rundown["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| v["gestures"].as_array().map_or(0, Vec::len))
            .sum::<usize>()
            + if host["opening"] != "" {
                rundown["opening_gestures"].as_array().map_or(0, Vec::len)
            } else {
                0
            };
        if marks > 0 {
            ui.label(format!("已编排 {marks} 个形象动作，按每段的画面时间执行。"));
        }
        if let Some(threads) = host["model_threads"].as_u64().filter(|n| *n > 0) {
            ui.label(format!("本场模型请求使用 {threads} 个 CPU 线程"));
        }
        if rundown["review_answers"] == true {
            ui.label("模型回答需要先审核。手动插播和节目单将直接播出。");
        } else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "手动提交问题后，模型回答将直接分句播出。",
            );
        }
    }
}
pub(crate) fn microphone(mix: &Value) -> &'static str {
    if mix["levels"]["mute_all"] == true {
        "全场静音中，观众听不到节目声音。"
    } else if super::input_mute::status(mix).is_some_and(|s| s.pending) {
        "正在切换输入静音，请等待混音确认。"
    } else if super::input_mute::status(mix).is_some_and(|s| s.locks().microphone) {
        "节目麦克风的静音锁已启用，真人接管不会自动解除。"
    } else if mix["microphone"].is_null() {
        "本场未采集节目麦克风，接管不会打开麦克风。"
    } else if mix["levels"]["microphone"]["muted"] == true
        || mix["levels"]["microphone"]["percent"] == 0
    {
        "节目麦克风已静音，请在节目混音中检查。"
    } else if mix["levels"]["routes"]["stream"]["microphone"] == false
        && mix["levels"]["routes"]["recording"]["microphone"] == false
    {
        "节目麦克风未送入推流或录像，请检查音频路由。"
    } else if mix["levels"]["routes"]["stream"]["microphone"] == false {
        "麦克风未送入推流，请检查录像与监听电平。"
    } else if mix["levels"]["routes"]["recording"]["microphone"] == false {
        "麦克风未送入录像，请检查推流与监听电平。"
    } else if mix["microphone"]["state"] != "正在采集" {
        "麦克风尚未正常采集，请检查设备和输入电平。"
    } else {
        "正在采集节目麦克风，请核对输出电平。"
    }
}

#[cfg(test)]
mod tests;
