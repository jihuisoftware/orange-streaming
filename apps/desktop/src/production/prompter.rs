//! Operator-only prompter. The inputs are read-only. Neither the manuscript
//! nor the reading position belongs to a worker command or room document.
mod exchange;
mod file;
mod reader;
#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::{rundown::Rundown, scene::Scene};
use serde_json::Value;

const LIMIT: usize = 32_000;
const MAX_SECTIONS: usize = 128;
const EXAMPLE: &str = "欢迎来到宠物街。今天先去看看小橘猫。\n\n它刚睡醒，正趴在窗边晒太阳。\n大家猜猜它最喜欢哪件玩具？\n\n下一站去小狗的院子。\n想让它玩飞盘，还是去散步？";

#[derive(Clone, Copy)]
pub(crate) enum Feed<'a> {
    Waiting,
    Changing,
    OnAir {
        session: &'a str,
        version: u64,
        scene: u32,
    },
}
impl<'a> Feed<'a> {
    pub(crate) fn read(session: Option<&'a str>, scene: &Value, primary: bool) -> Self {
        if !primary {
            return Self::Waiting;
        }
        let (Some(session), Some(version), Some(id)) = (
            session.filter(|s| !s.is_empty()),
            scene["version"].as_u64(),
            scene["id"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&v| v > 0),
        ) else {
            return Self::Waiting;
        };
        if scene["pending"] != false || !scene["transition"].is_null() {
            return Self::Changing;
        }
        Self::OnAir {
            session,
            version,
            scene: id,
        }
    }
    pub(super) fn studio(status: &'a super::worker::State) -> Self {
        let s = &status.snapshot;
        Self::read(
            s["session_id"].as_str(),
            &s["scene"],
            !status.stale()
                && !status.handing_off
                && !status.detached
                && status.result.is_none()
                && s["source"] == "publishing"
                && s["mode"] == "scene"
                && s["standby"]["active"] == false
                && s["standby"]["pending"] == false
                && s["standby"]["fallback"] != true,
        )
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Mode {
    #[default]
    Single,
    Continuous,
    Scenes,
}
struct Section {
    text: String,
    scene: Option<u32>,
}

fn sections(text: &str) -> Result<Vec<Section>, &'static str> {
    if text.chars().count() > LIMIT {
        return Err("稿件限 32,000 字。");
    }
    let mut out = Vec::new();
    let mut body = String::new();
    for line in text.lines().chain(std::iter::once("")) {
        let line = line.trim();
        if line.is_empty() {
            if body.is_empty() {
                continue;
            }
            if out.len() >= MAX_SECTIONS {
                return Err("最多 128 段，请合并部分段落。");
            }
            if body.chars().count() > 4000 {
                return Err("单段限 4,000 字，请在段落之间加空行。");
            }
            out.push(Section {
                text: std::mem::take(&mut body),
                scene: None,
            });
        } else {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(line);
        }
    }
    if out.is_empty() {
        return Err("请输入提词内容。");
    }
    Ok(out)
}

fn from_sheet(opening: &str, sheet: &Rundown) -> Result<String, &'static str> {
    let mut text = String::new();
    for part in std::iter::once(opening).chain(sheet.items.iter().map(|v| v.text.as_str())) {
        let mut empty = true;
        for line in part.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if !text.is_empty() {
                text.push_str(if empty { "\n\n" } else { "\n" });
            }
            text.push_str(line);
            empty = false;
        }
    }
    sections(&text)?;
    Ok(text)
}

#[derive(Default)]
pub(crate) struct Panel {
    visible: bool,
    reading: bool,
    draft: String,
    sections: Vec<Section>,
    index: usize,
    mode: Mode,
    scroll: reader::Scroll,
    visit: Option<(String, u64, u32)>,
    note: &'static str,
    clear: bool,
    generation: u64,
    task: Option<exchange::Task>,
    preview: Option<exchange::Preview>,
}

impl Panel {
    pub(crate) fn dismiss(&mut self) {
        self.visible = false;
        self.task = None;
        self.preview = None;
        self.clear = false;
        self.scroll.pause();
    }
    pub(crate) fn button(&mut self, ui: &mut egui::Ui) {
        if ui.toggle_value(&mut self.visible, "提词器").changed() && !self.visible {
            self.dismiss();
        }
    }
    fn jump(&mut self, index: usize) {
        self.index = index;
        self.scroll.reset();
    }
    fn edit(&mut self) {
        self.scroll.pause();
        self.reading = false;
        self.note = "";
    }
    fn changed(&mut self) {
        self.sections.clear();
        self.mode = Mode::Single;
        self.visit = None;
        self.jump(0);
        self.note = "";
        self.clear = false;
    }
    fn prepare(&mut self) -> Result<(), &'static str> {
        if self.sections.is_empty() {
            self.sections = sections(&self.draft)?;
            self.jump(0);
        }
        self.reading = true;
        self.clear = false;
        self.note = "";
        Ok(())
    }
    fn editor(&mut self, ui: &mut egui::Ui, sheet: Option<(&str, &Rundown)>) {
        ui.weak("稿件不自动保存。空行分段，单换行保留。编辑正文会重置关联和进度。");
        ui.horizontal_wrapped(|ui| {
            if self.draft.trim().is_empty() {
                if ui.button("填入宠物街示例").clicked() {
                    self.draft = EXAMPLE.into();
                    self.changed();
                }
                if ui
                    .add_enabled(sheet.is_some(), egui::Button::new("取用本房间节目单"))
                    .on_disabled_hover_text("请先保存节目单。")
                    .clicked()
                    && let Some((opening, rundown)) = sheet
                {
                    match from_sheet(opening, rundown) {
                        Ok(text) => {
                            self.draft = text;
                            self.changed();
                        }
                        Err(e) => self.note = e,
                    }
                }
            } else {
                if ui.button("复制全文").clicked() {
                    ui.ctx().copy_text(self.draft.clone());
                    self.note = "已复制纯文本，不含场景关联。";
                }
                if self.clear {
                    if ui.button("确认清空稿件").clicked() {
                        self.draft.clear();
                        self.generation = self.generation.wrapping_add(1);
                        self.changed();
                    }
                    if ui.button("保留稿件").clicked() {
                        self.clear = false;
                    }
                } else if ui.button("清空稿件…").clicked() {
                    self.clear = true;
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("prompt-text")
            .max_height(200.)
            .show(ui, |ui| {
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut self.draft)
                            .id_salt(("manuscript", self.generation))
                            .desired_rows(8)
                            .desired_width(f32::INFINITY)
                            .hint_text("粘贴或输入讲稿…"),
                    )
                    .changed()
                {
                    self.changed();
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button("进入提词").clicked()
                && let Err(err) = self.prepare()
            {
                self.note = err;
            }
            ui.weak(format!(
                "{} / 32,000 字 · 最多 128 段",
                self.draft.chars().count()
            ));
        });
        if !self.note.is_empty() {
            ui.label(self.note);
        }
    }

    // Follow only an observed, committed visit. A repeated snapshot cannot
    // reset a reader who has paused or moved the position by hand.
    fn follow(&mut self, feed: Feed<'_>) -> Option<&'static str> {
        if self.mode != Mode::Scenes {
            return None;
        }
        let (session, version, id) = match feed {
            Feed::Waiting => {
                self.scroll.pause();
                return Some("等待本机场景正常播出。备用或状态超时时暂停提词。");
            }
            Feed::Changing => return Some("正在切场，等待切入完成。"),
            Feed::OnAir {
                session,
                version,
                scene,
            } => (session, version, scene),
        };
        if let Some((last, n, previous)) = &self.visit {
            if last == session && (version < *n || version == *n && id != *previous) {
                self.scroll.pause();
                return Some("等待更新的节目状态。");
            }
            if last != session {
                self.scroll.pause();
            }
        }
        let fresh = self
            .visit
            .as_ref()
            .is_none_or(|(s, n, _)| s != session || *n != version);
        if fresh {
            self.visit = Some((session.into(), version, id));
        }
        let Some(i) = self.sections.iter().position(|p| p.scene == Some(id)) else {
            self.scroll.pause();
            return Some("当前场景未关联讲稿。请改用手动模式或为本段选择场景。");
        };
        if fresh || i != self.index {
            let playing = self.scroll.playing();
            self.jump(i);
            if playing {
                self.scroll.play();
            }
        }
        None
    }
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        room: i64,
        scenes: &[Scene],
        sheet: Option<(&str, &Rundown)>,
        feed: Feed<'_>,
    ) {
        if !self.visible {
            return;
        }
        let mut open = true;
        egui::Window::new("真人提词器")
            .id(egui::Id::new(("prompter", room)))
            .default_width(530.)
            .min_width(290.)
            .open(&mut open)
            .collapsible(false)
            .resizable([true, false])
            .show(ctx, |ui| {
                ui.weak("只供主播阅读。若在采集屏幕或工作台窗口，请将提词移出采集范围。");
                if self.reading {
                    self.reader(ui, scenes, feed);
                } else if !self.files(ui, scenes) {
                    self.editor(ui, sheet);
                }
            });
        if !open {
            self.dismiss();
        }
    }
}
