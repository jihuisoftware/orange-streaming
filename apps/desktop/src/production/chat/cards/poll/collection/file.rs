//! Read a bounded, explicit snapshot. A file never replaces an existing
//! collection or a destination file without operator intervention.
use super::{Book, Library, Result, egui};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, mpsc},
};

const EXT: &str = "orange-polls";
const BYTES: u64 = 64 * 1024;
const BAD: &str = "请使用不超过 64 KiB 的 .orange-polls 普通文件。";

pub(super) fn decode(data: &[u8]) -> Result<Book> {
    if data.is_empty() || data.len() as u64 > BYTES {
        return Err(BAD);
    }
    let book: Book = serde_json::from_slice(data).map_err(|_| super::INVALID)?;
    book.validate()?;
    Ok(book)
}

pub(super) fn read(path: &Path) -> Result<Book> {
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

pub(super) fn write(path: &Path, book: &Book) -> Result<()> {
    book.validate()?;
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
    let data = serde_json::to_vec_pretty(book).map_err(|_| BAD)?;
    if data.len() as u64 > BYTES {
        return Err(BAD);
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(BAD)?)
        .map_err(|_| "无法在所选目录创建题单。")?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "题单写入失败，请检查磁盘空间。")?;
    temp.persist_noclobber(path)
        .map_err(|_| "未能保存，请使用未占用的文件名。")?;
    Ok(())
}

enum Done {
    Loaded(Book),
    Saved,
}
pub(super) struct Task {
    rx: mpsc::Receiver<Result<Option<Done>>>,
    _alive: Arc<()>,
}

impl Library {
    pub(super) fn start(&mut self, ctx: &egui::Context, save: bool) {
        let book = save.then(|| self.book.clone());
        let alive = Arc::new(());
        let weak = Arc::downgrade(&alive);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.note = "";
        self.confirm = None;
        if std::thread::Builder::new()
            .name("poll-file".into())
            .spawn(move || {
                let dialog = rfd::FileDialog::new().add_filter("Orange 投票题单", &[EXT]);
                let result = if let Some(book) = book {
                    dialog
                        .set_file_name("Questions.orange-polls")
                        .save_file()
                        .filter(|_| weak.upgrade().is_some())
                        .map(|p| write(&p, &book).map(|_| Done::Saved))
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
            self.note = "无法启动题单文件操作。";
        }
    }

    pub(super) fn busy(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(task) = &self.file else {
            return false;
        };
        match task.rx.try_recv() {
            Ok(Ok(Some(Done::Loaded(book)))) => self.pending = Some(book),
            Ok(Ok(Some(Done::Saved))) => {
                self.dirty = false;
                self.note = "已另存题单，未包含待编辑草稿。";
            }
            Ok(Ok(None)) => (),
            Ok(Err(msg)) => self.note = msg,
            Err(mpsc::TryRecvError::Empty) => {
                ui.spinner();
                ui.label("正在处理题单文件…");
                return true;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.note = "文件操作未完成，请重试。",
        }
        self.file = None;
        false
    }
}
