use super::{INVALID, Result, Sheet, egui};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, mpsc},
};

const EXT: &str = "orange-keywords";
const MAX: u64 = 16 * 1024;
const BAD: &str = "请使用不超过 16 KiB 的 .orange-keywords 普通文件。";

pub(super) fn decode(data: &[u8]) -> Result<Sheet> {
    if data.is_empty() || data.len() as u64 > MAX {
        return Err(BAD);
    }
    let sheet: Sheet = serde_json::from_slice(data).map_err(|_| INVALID)?;
    sheet.validate()?;
    Ok(sheet)
}

fn valid_name(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT))
        && path
            .file_name()
            .is_some_and(|n| !n.to_string_lossy().contains(':'))
}

pub(super) fn read(path: &Path) -> Result<Sheet> {
    if !valid_name(path)
        || !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX)
    {
        return Err(BAD);
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(|_| BAD)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    decode(&bytes)
}

pub(super) fn write(path: &Path, sheet: &Sheet) -> Result<()> {
    sheet.validate()?;
    let mut path = path.to_owned();
    if path.extension().is_none() {
        path.set_extension(EXT);
    }
    if !valid_name(&path) {
        return Err(BAD);
    }
    let data = serde_json::to_vec_pretty(sheet).map_err(|_| BAD)?;
    if data.len() as u64 > MAX {
        return Err(BAD);
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(BAD)?)
        .map_err(|_| "无法在所选目录创建触发词表。")?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "写入失败，请检查磁盘空间。")?;
    temp.persist_noclobber(path)
        .map_err(|_| "未能保存，请使用未占用的文件名。")?;
    Ok(())
}

pub(super) enum Done {
    Loaded(Sheet),
    Saved,
}
pub(super) struct Task {
    rx: mpsc::Receiver<Result<Option<Done>>>,
    _alive: Arc<()>,
}
impl Task {
    pub(super) fn start(ctx: &egui::Context, save: Option<Sheet>) -> Self {
        let alive = Arc::new(());
        let owner = Arc::downgrade(&alive);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("keyword-file".into())
            .spawn(move || {
                let dialog = rfd::FileDialog::new().add_filter("Orange 触发词表", &[EXT]);
                let result = if let Some(sheet) = save {
                    dialog
                        .set_file_name("Responses.orange-keywords")
                        .save_file()
                        .filter(|_| owner.upgrade().is_some())
                        .map(|p| write(&p, &sheet).map(|_| Done::Saved))
                } else {
                    dialog
                        .pick_file()
                        .filter(|_| owner.upgrade().is_some())
                        .map(|p| read(&p).map(Done::Loaded))
                };
                if tx.send(result.transpose()).is_ok() {
                    ctx.request_repaint();
                }
            });
        Self { rx, _alive: alive }
    }
    pub(super) fn poll(&self) -> Option<Result<Option<Done>>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("触发词表文件操作未完成。")),
        }
    }
}
