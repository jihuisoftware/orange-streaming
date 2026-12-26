//! Room-local publishing settings. The room's draft lock excludes a second editor.
//! The encrypted file is deliberately outside all backup and transfer allowlists.
use super::{Destination, Panel, checked_outputs, egui};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const FILE: &str = "publish-targets.dpapi";
const LIMIT: usize = 1024 * 1024;
const FORMAT: &str = "orange.studio.publish.v1";
const CHANGED: &str = "本地保存的目标已变化，请重新操作。";
const INVALID: &str = "无法读取已存目标。请核对 Windows 用户、房间和文件完整性。";
const WRITE: &str = "无法保存推流目标。请检查本机资料目录和磁盘空间。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    format: String,
    room: i64,
    targets: Vec<Destination>,
}

struct Room {
    path: PathBuf,
    id: i64,
}

impl Room {
    fn snapshot(&self) -> Result<Option<Vec<u8>>> {
        if !crate::profile::exists(&self.path, false).map_err(|_| INVALID)? {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        fs::File::open(&self.path)
            .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| INVALID)?;
        if bytes.len() > LIMIT {
            return Err("保存的推流目标文件超过 1 MiB，请先核对本机资料。");
        }
        Ok(Some(bytes))
    }

    fn decode(&self, bytes: &[u8]) -> Result<Vec<Destination>> {
        let plain = orange_credentials::transform(bytes, false).map_err(|_| INVALID)?;
        let bundle: Bundle = serde_json::from_slice(&plain).map_err(|_| INVALID)?;
        if bundle.format != FORMAT || bundle.room != self.id || bundle.targets.is_empty() {
            return Err(INVALID);
        }
        checked_outputs(&bundle.targets, false).map_err(|_| INVALID)?;
        Ok(bundle.targets)
    }

    fn save(&self, targets: Vec<Destination>, previous: Option<Vec<u8>>) -> Result<()> {
        if targets.is_empty() {
            return Err("请先添加推流目标");
        }
        checked_outputs(&targets, false)?;
        let bundle = Bundle {
            format: FORMAT.into(),
            room: self.id,
            targets,
        };
        let plain = serde_json::to_vec(&bundle).map_err(|_| WRITE)?;
        if plain.len() > LIMIT {
            return Err("推流目标过大，无法保存");
        }
        let bytes = orange_credentials::transform(&plain, true)
            .map_err(|_| "当前 Windows 用户无法加密推流目标")?;
        if bytes.len() > LIMIT {
            return Err("加密后的推流目标过大，无法保存");
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or(WRITE)?).map_err(|_| WRITE)?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE)?;
        if self.snapshot()? != previous {
            return Err(CHANGED);
        }
        if previous.is_some() {
            temp.persist(&self.path).map_err(|_| WRITE)?;
        } else {
            temp.persist_noclobber(&self.path).map_err(|_| WRITE)?;
        }
        Ok(())
    }
}

enum Action {
    Save,
    Load,
    Delete,
}

struct Pending {
    action: Action,
    external: bool,
    draft: Vec<Destination>,
    previous: Option<Vec<u8>>,
    choices: Vec<(bool, Destination)>,
}

#[derive(Default)]
pub(super) struct Local {
    room: Option<Room>,
    pending: Option<Pending>,
}

impl Local {
    pub(super) fn for_room(path: &Path, id: i64) -> Self {
        Self {
            room: Some(Room {
                path: path.join(FILE),
                id,
            }),
            pending: None,
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    fn begin(&mut self, action: Action, current: &[Destination], external: bool) -> Result<()> {
        self.cancel();
        let room = self.room.as_ref().ok_or(INVALID)?;
        if matches!(action, Action::Save) {
            if current.is_empty() {
                return Err("请先添加推流目标");
            }
            checked_outputs(current, false)?;
        }
        let previous = room.snapshot()?;
        let choices = match (&action, &previous) {
            (Action::Load, Some(bytes)) => {
                room.decode(bytes)?.into_iter().map(|d| (true, d)).collect()
            }
            (Action::Save, _) | (Action::Delete, Some(_)) => vec![],
            _ => return Err("本房间没有已保存的推流目标"),
        };
        self.pending = Some(Pending {
            action,
            external,
            draft: current.to_vec(),
            previous,
            choices,
        });
        Ok(())
    }

    fn apply(&mut self, current: &mut Vec<Destination>, external: bool) -> Result<&'static str> {
        let room = self.room.as_ref().ok_or(INVALID)?;
        let p = self.pending.take().ok_or(CHANGED)?;
        if p.draft != *current || p.external != external {
            return Err("本场设置已变化，请重新操作。");
        }
        match p.action {
            Action::Save => {
                room.save(p.draft, p.previous)?;
                Ok("已为当前 Windows 用户加密保存。下次请点「读取已存目标」。")
            }
            Action::Load => {
                if room.snapshot()? != p.previous {
                    return Err(CHANGED);
                }
                let selected: Vec<_> = p
                    .choices
                    .into_iter()
                    .filter_map(|(on, d)| on.then_some(d))
                    .collect();
                if selected.is_empty() {
                    return Err("请至少选择一个目标");
                }
                *current = selected;
                Ok("已载入所选目标。请核对平台、地址、推流码有效期和声音，重新检查本场设置。")
            }
            Action::Delete => {
                if room.snapshot()? != p.previous {
                    return Err(CHANGED);
                }
                fs::remove_file(&room.path).map_err(|_| "删除失败，请检查本机资料目录权限")?;
                Ok("已删除本地保存的目标。窗口里已填写的目标仍可使用。")
            }
        }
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
            ui.weak("按 Windows 用户加密。不会自动载入，也不随备份或场景包移交。");
            if let Some(p) = &mut local.pending {
                if p.draft != self.destinations || p.external != self.external {
                    local.cancel();
                    self.note = "目标或节目源已更改，已取消操作。".into();
                } else if let Some(confirm) = p.show(ui) {
                    if confirm {
                        let loading = matches!(p.action, Action::Load);
                        let result = local.apply(&mut self.destinations, self.external);
                        if loading && result.is_ok() {
                            self.target_revision += 1;
                        }
                        self.note = result.unwrap_or_else(|e| e).into();
                    } else {
                        local.cancel();
                    }
                }
                return;
            }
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
            if let Some(action) = action {
                self.review = None;
                self.note.clear();
                if let Err(e) = local.begin(action, &self.destinations, self.external) {
                    self.note = e.into();
                }
            }
        });
        local.pending()
    }
}
