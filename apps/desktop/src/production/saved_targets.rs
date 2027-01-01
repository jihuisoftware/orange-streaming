//! Explicit room-local destination storage. The studio never restores a
//! credential during startup, room changes, rehearsal or worker reattachment.
#[cfg(any(target_os = "macos", test))]
mod keychain;
mod operation;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
use super::{Destination, Panel, checked_outputs, egui};
use operation::{Request, Running};
use std::{path::Path, sync::Arc};
use zeroize::Zeroizing;

const LIMIT: usize = 1024 * 1024;
const FORMAT: &str = "orange.studio.publish.v1";
const CHANGED: &str = "本地保存的目标已变化，请重新操作。";
const INVALID: &str = "无法读取已存目标。请核对系统用户、房间和存储内容。";
const WRITE: &str = "无法保存推流目标。请检查本机资料目录和磁盘空间。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    format: String,
    room: i64,
    targets: Vec<Destination>,
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    key: String,
    data: Zeroizing<Vec<u8>>,
}

trait Store: Send + Sync {
    fn background(&self) -> bool;
    fn snapshot(&self) -> Result<Option<Snapshot>>;
    fn decode(&self, saved: &Snapshot) -> Result<Zeroizing<Vec<u8>>>;
    fn save(&self, plain: &[u8], previous: Option<&Snapshot>) -> Result<()>;
    fn delete(&self, previous: &Snapshot) -> Result<()>;
}

#[derive(Clone)]
struct Room {
    id: i64,
    store: Arc<dyn Store>,
}

impl Room {
    fn decode(&self, saved: &Snapshot) -> Result<Vec<Destination>> {
        let plain = self.store.decode(saved)?;
        let bundle: Bundle = serde_json::from_slice(&plain).map_err(|_| INVALID)?;
        if bundle.format != FORMAT || bundle.room != self.id || bundle.targets.is_empty() {
            return Err(INVALID);
        }
        checked_outputs(&bundle.targets, false).map_err(|_| INVALID)?;
        Ok(bundle.targets)
    }

    fn save(&self, targets: Vec<Destination>, previous: Option<&Snapshot>) -> Result<()> {
        if targets.is_empty() {
            return Err("请先添加推流目标");
        }
        checked_outputs(&targets, false)?;
        let bundle = Bundle {
            format: FORMAT.into(),
            room: self.id,
            targets,
        };
        let plain = Zeroizing::new(serde_json::to_vec(&bundle).map_err(|_| WRITE)?);
        if plain.len() > LIMIT {
            return Err("推流目标过大，无法保存");
        }
        self.store.save(&plain, previous)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Save,
    Load,
    Delete,
}

struct Pending {
    action: Action,
    external: bool,
    draft: Vec<Destination>,
    previous: Option<Snapshot>,
    choices: Vec<(bool, Destination)>,
}

#[derive(Default)]
pub(super) struct Local {
    room: Option<Room>,
    pending: Option<Pending>,
    running: Option<Running>,
}

impl Local {
    pub(super) fn for_room(path: &Path, id: i64) -> Self {
        #[cfg(windows)]
        let store = Arc::new(windows::File::new(path));
        #[cfg(target_os = "macos")]
        let store = Arc::new(keychain::Entry::new(path, id, keychain::System));
        Self {
            room: Some(Room { id, store }),
            ..Self::default()
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
        self.running = None;
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some() || self.running.is_some()
    }
}

fn label(n: usize, d: &Destination, external: bool) -> String {
    let name = d.platform.name();
    let address = crate::publish_target::endpoint(&d.server).unwrap_or_default();
    let canvas = if external {
        "上游原画幅"
    } else {
        d.canvas.label()
    };
    let ca = if d.trust_anchor.is_some() {
        " · 专用 CA"
    } else {
        ""
    };
    format!("目标 {n} · {name} · {canvas} · {address}{ca}")
}

impl Pending {
    fn show(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        let (button, enabled) = match self.action {
            Action::Save => {
                ui.label("平台、画幅、服务器、推流码与专用 CA 将保存在本机。使用一次性推流码时，下次请先更换。");
                for (i, d) in self.draft.iter().enumerate() {
                    ui.label(label(i + 1, d, false));
                }
                if self.previous.is_some() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "将替换本房间全部已存目标，包括未选入本场的线路。",
                    );
                    ("确认覆盖已存目标", true)
                } else {
                    ("确认加密保存", true)
                }
            }
            Action::Load => {
                ui.label("勾选要使用的线路。载入将替换窗口里填写的全部目标，不会连接平台。");
                for (i, (on, d)) in self.choices.iter_mut().enumerate() {
                    ui.checkbox(on, label(i + 1, d, self.external));
                }
                ("确认载入所选目标", self.choices.iter().any(|(on, _)| *on))
            }
            Action::Delete => {
                ui.label("删除本房间全部已存目标？此操作无法撤销。窗口里的目标不会被移除。");
                ("确认删除已存目标", true)
            }
        };
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(enabled, egui::Button::new(button)).clicked() {
                Some(true)
            } else if ui.button("取消操作").clicked() {
                Some(false)
            } else {
                None
            }
        })
        .inner
    }
}

impl Panel {
    pub(super) fn manage_saved_targets(&mut self, ui: &mut egui::Ui) -> bool {
        let local = &mut self.saved_targets;
        if local.room.is_none() {
            return false;
        }
        ui.group(|ui| {
            ui.strong("本房间的推流目标");
            ui.weak(
                if local.room.as_ref().is_some_and(|r| r.store.background()) {
                    "按房间存入本机钥匙串。不会自动载入，也不随备份或场景包移交。"
                } else {
                    "按 Windows 用户加密。不会自动载入，也不随备份或场景包移交。"
                },
            );
            let request = if let Some(running) = &local.running {
                ui.spinner();
                ui.weak("正在访问本机钥匙串，请查看系统授权提示。");
                if !running.writing && ui.button("取消操作").clicked() {
                    local.cancel();
                    return;
                }
                // Handle a worker failure even if it could not send a repaint.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
                None
            } else if let Some(p) = &mut local.pending {
                if p.draft != self.destinations || p.external != self.external {
                    local.cancel();
                    self.note = "目标或节目源已更改，已取消操作。".into();
                    return;
                }
                match p.show(ui) {
                    Some(true) => local.pending.take().map(Request::Confirm),
                    Some(false) => {
                        local.cancel();
                        return;
                    }
                    None => return,
                }
            } else {
                let action = ui
                    .horizontal_wrapped(|ui| {
                        if ui.button("读取已存目标").clicked() {
                            Some(Action::Load)
                        } else if ui
                            .add_enabled(
                                !self.destinations.is_empty(),
                                egui::Button::new("保存当前目标"),
                            )
                            .clicked()
                        {
                            Some(Action::Save)
                        } else if ui.button("删除已存目标").clicked() {
                            Some(Action::Delete)
                        } else {
                            None
                        }
                    })
                    .inner;
                action.map(Request::Review)
            };
            if let Some(request) = request {
                self.review = None;
                self.note.clear();
                if let Err(e) = local.submit(ui.ctx(), request, &self.destinations, self.external) {
                    self.note = e.into();
                }
            }
            match local.poll(
                &mut self.destinations,
                self.external,
                &mut self.target_revision,
            ) {
                Ok(Some(msg)) | Err(msg) => self.note = msg.into(),
                Ok(None) => {}
            }
        });
        local.pending()
    }
}
