//! A portable preset includes only rectangles and a format version. File
//! operations must not pause chat renewals, monitoring or live controls.
use super::{Masks, egui};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, mpsc},
};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;
const EXAMPLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/templates/ScreenDemo.orange-masks"
));
const EXT: &str = "orange-masks";
const BYTES: u64 = 8 * 1024;
const BAD: &str = "请使用不超过 8 KiB 的 .orange-masks 普通文件。";
const INVALID: &str = "请使用版本 1 的有效遮挡方案，每幅最多八处。";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    version: u8,
    masks: Masks,
}

fn decode(data: &[u8]) -> Result<Masks> {
    if data.is_empty() || data.len() as u64 > BYTES {
        return Err(BAD);
    }
    let doc: Preset = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if doc.version != 1 || doc.masks.is_empty() || !doc.masks.valid() {
        return Err(INVALID);
    }
    Ok(doc.masks)
}
fn read(path: &Path) -> Result<Masks> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT))
        || !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= BYTES)
    {
        return Err(BAD);
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| BAD)?
        .take(BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| BAD)?;
    decode(&data)
}

fn write(path: &Path, masks: &Masks) -> Result<()> {
    if !masks.valid() || masks.is_empty() {
        return Err(INVALID);
    }
    let mut path = path.to_owned();
    if path.extension().is_none() {
        path.set_extension(EXT);
    }
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT))
        || path
            .file_name()
            .is_none_or(|name| name.to_string_lossy().contains(':'))
    {
        return Err(BAD);
    }
    let data = serde_json::to_vec_pretty(&Preset {
        version: 1,
        masks: masks.clone(),
    })
    .map_err(|_| BAD)?;
    if data.len() as u64 > BYTES {
        return Err(BAD);
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(BAD)?)
        .map_err(|_| "无法在所选目录创建遮挡方案。")?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "遮挡方案写入失败，请检查磁盘空间。")?;
    temp.persist_noclobber(path)
        .map_err(|_| "未能保存，请使用未占用的文件名。")?;
    Ok(())
}

enum Done {
    Loaded(Masks),
    Saved,
}
struct Task {
    rx: mpsc::Receiver<Result<Option<Done>>>,
    _alive: Arc<()>,
}
#[derive(Default)]
pub(super) struct Files {
    pub(super) pending: Option<Masks>,
    file: Option<Task>,
    note: &'static str,
}
impl Files {
    pub(super) fn busy(&self) -> bool {
        self.file.is_some()
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, masks: &Masks, setup: bool, enabled: bool) {
        if self.poll(ui) {
            return;
        }
        if self.pending.is_none() {
            ui.horizontal_wrapped(|ui| {
                if setup && ui.button("载入遮挡方案…").clicked() {
                    self.start(ui.ctx(), None);
                }
                if setup
                    && ui
                        .button("演示遮挡示例")
                        .on_hover_text("横屏左侧四分之一、竖屏右侧四分之一。需要两个画幅都有输出。")
                        .clicked()
                {
                    match decode(EXAMPLE) {
                        Ok(masks) => {
                            self.pending = Some(masks);
                            self.note = "";
                        }
                        Err(e) => self.note = e,
                    }
                }
                let label = if setup {
                    "另存开场遮挡方案…"
                } else {
                    "另存当前遮挡方案…"
                };
                if ui
                    .add_enabled(enabled && !masks.is_empty(), egui::Button::new(label))
                    .on_hover_text("只保存当前已设置的区域，不包含原图、设备或直播设置。")
                    .clicked()
                {
                    self.start(ui.ctx(), Some(masks.clone()));
                }
            });
        }
        if !self.note.is_empty() {
            ui.weak(self.note);
        }
    }
    fn start(&mut self, ctx: &egui::Context, save: Option<Masks>) {
        let alive = Arc::new(());
        let weak = Arc::downgrade(&alive);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.note = "";

        if std::thread::Builder::new()
            .name("mask-file".into())
            .spawn(move || {
                let dialog = rfd::FileDialog::new().add_filter("Orange 遮挡方案", &[EXT]);
                let result = if let Some(masks) = save {
                    dialog
                        .set_file_name("Layout.orange-masks")
                        .save_file()
                        .filter(|_| weak.upgrade().is_some())
                        .map(|p| write(&p, &masks).map(|_| Done::Saved))
                } else {
                    dialog
                        .pick_file()
                        .filter(|_| weak.upgrade().is_some())
                        .map(|p| read(&p).map(Done::Loaded))
                };
                if tx.send(result.transpose()).is_ok() {
                    ctx.request_repaint();
                }
            })
            .is_ok()
        {
            self.file = Some(Task { rx, _alive: alive });
        } else {
            self.note = "无法启动遮挡方案文件操作。";
        }
    }

    fn poll(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(task) = &self.file else {
            return false;
        };
        match task.rx.try_recv() {
            Ok(Ok(Some(Done::Loaded(masks)))) => self.pending = Some(masks),
            Ok(Ok(Some(Done::Saved))) => {
                self.note = "已另存遮挡方案，未包含橙框草稿。";
            }
            Ok(Ok(None)) => (),
            Ok(Err(msg)) => self.note = msg,
            Err(mpsc::TryRecvError::Empty) => {
                ui.spinner();
                ui.label("正在处理遮挡方案文件…");
                return true;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.note = "文件操作未完成，请重试。",
        }
        self.file = None;
        false
    }
}
