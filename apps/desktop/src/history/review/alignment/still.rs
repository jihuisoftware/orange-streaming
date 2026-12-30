//! One archived presentation frame, kept only for the duration of review.
//! Neither the live replay view nor an alignment report can request a file.
use super::{SyncWindow, clock, egui};
use crate::history::review::Result;
use image::{ImageEncoder, RgbaImage};
use orange_program::recording::recovery::{clip::Revision, open_review};
use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};
#[cfg(test)]
pub(super) mod tests;

const CHANGED: &str = "录像已移动或变化，请重新打开录像";
const WRITE: &str = "无法写入 PNG，请检查目录权限和磁盘空间";

fn save(source: &Path, revision: Revision, pixels: &RgbaImage, dest: &Path) -> Result<()> {
    if !dest.is_absolute()
        || !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        || dest
            .file_name()
            .is_none_or(|name| name.to_string_lossy().contains(':'))
    {
        return Err("请选择新的 .png 文件");
    }
    let _pin = open_review(source).map_err(|_| CHANGED)?;
    let check = || {
        (Revision::read(source).ok() == Some(revision))
            .then_some(())
            .ok_or(CHANGED)
    };
    check()?;
    let mut file =
        tempfile::NamedTempFile::new_in(dest.parent().ok_or(WRITE)?).map_err(|_| WRITE)?;
    {
        let mut output = BufWriter::new(file.as_file_mut());
        image::codecs::png::PngEncoder::new(&mut output)
            .write_image(
                pixels.as_raw(),
                pixels.width(),
                pixels.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|_| WRITE)?;
        output.flush().map_err(|_| WRITE)?;
    }
    file.as_file().sync_all().map_err(|_| WRITE)?;
    check()?;
    file.persist_noclobber(dest)
        .map_err(|e| match e.error.kind() {
            std::io::ErrorKind::AlreadyExists => "文件已存在，请选择其他文件名",
            _ => WRITE,
        })?;
    Ok(())
}

type Picture = Arc<RgbaImage>;
enum State {
    Loading(mpsc::Receiver<Result<Picture>>),
    Failed(&'static str),
    Ready(Picture),
}

pub(super) struct Panel {
    source: PathBuf,
    revision: Revision,
    at: u64,
    studio_color: bool,
    _alive: Arc<()>,
    state: State,
    texture: Option<egui::TextureHandle>,
    saving: Option<mpsc::Receiver<Result<()>>>,
    note: Option<Result<()>>,
}

fn task<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> mpsc::Receiver<Result<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new()
        .name("recording-still".into())
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    rx
}

fn poll<T>(rx: &mpsc::Receiver<Result<T>>) -> Option<Result<T>> {
    match rx.try_recv() {
        Ok(value) => Some(value),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("单帧处理线程已退出，请重试")),
    }
}

impl Panel {
    pub(super) fn open(
        ctx: &egui::Context,
        source: PathBuf,
        revision: Revision,
        window: Arc<SyncWindow>,
        index: usize,
        studio_color: bool,
    ) -> Self {
        let at = window.frames[index].0;
        let alive = Arc::new(());
        let weak = Arc::downgrade(&alive);
        let path = source.clone();
        let rx = task(ctx, move || {
            if Revision::read(&path).ok() != Some(revision) {
                return Err(CHANGED);
            }
            let image =
                window.native_still(&path, index, studio_color, || weak.upgrade().is_some())?;
            if Revision::read(&path).ok() != Some(revision) {
                return Err(CHANGED);
            }
            Ok(image)
        });
        Self {
            source,
            revision,
            at,
            studio_color,
            _alive: alive,
            state: State::Loading(rx),
            texture: None,
            saving: None,
            note: None,
        }
    }

    fn refresh(&mut self) {
        if let State::Loading(rx) = &self.state
            && let Some(result) = poll(rx)
        {
            self.state = match result {
                Ok(image) => State::Ready(image),
                Err(reason) => State::Failed(reason),
            };
        }
        if let Some(rx) = &self.saving
            && let Some(result) = poll(rx)
        {
            self.note = Some(result);
            self.saving = None;
        }
    }

    fn write(&mut self, ctx: &egui::Context, dest: PathBuf) {
        if let State::Ready(image) = &self.state
            && self.saving.is_none()
        {
            let source = self.source.clone();
            let revision = self.revision;
            let pixels = image.clone();
            self.note = None;
            self.saving = Some(task(ctx, move || save(&source, revision, &pixels, &dest)));
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.refresh();
        let color = if self.studio_color {
            "本机节目 BT.601"
        } else {
            "系统默认色彩"
        };
        ui.strong(format!("录像原帧 · {} · {color} · 静音", clock(self.at)));
        if ui
            .add_enabled(self.saving.is_none(), egui::Button::new("返回逐帧查看"))
            .clicked()
        {
            return true;
        }
        let image = match &self.state {
            State::Loading(_) => {
                ui.spinner();
                ui.label("正在读取选中画面的原始尺寸…");
                return false;
            }
            State::Failed(reason) => {
                ui.colored_label(ui.visuals().warn_fg_color, *reason);
                return false;
            }
            State::Ready(image) => image,
        };
        let size = egui::vec2(image.width() as f32, image.height() as f32);
        ui.label(format!(
            "{} × {} 像素 · 移动指针检查局部细节",
            image.width(),
            image.height()
        ));
        let texture = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "recording-still",
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let scale = (ui.available_width() / size.x)
            .min(400. / size.y)
            .clamp(0.01, 1.);
        let preview = ui
            .vertical_centered(|ui| ui.image((texture.id(), size * scale)))
            .inner;
        if let Some(pos) = preview.hover_pos() {
            let point = (pos - preview.rect.min) / preview.rect.size();
            let half = (egui::Vec2::splat(64.) / size).min(egui::Vec2::splat(0.5));
            let center = point.clamp(half, egui::Vec2::splat(1.) - half);
            let uv = egui::Rect::from_min_max((center - half).to_pos2(), (center + half).to_pos2());
            preview.on_hover_ui_at_pointer(|ui| {
                ui.add(egui::Image::new((texture.id(), half * size * 4.)).uv(uv));
            });
        }
        ui.weak("图片包含这一帧录下的全部内容，包括字幕和个人信息。请核对后再保存。");
        if self.saving.is_some() {
            ui.spinner();
            ui.label("正在保存 PNG…");
        } else if ui.button("确认另存 PNG…").clicked()
            && let Some(dest) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name(format!("Orange-{}.png", clock(self.at).replace(':', "-")))
                .save_file()
        {
            self.write(ui.ctx(), dest);
        }
        match self.note {
            Some(Ok(())) => {
                ui.label("已保存原尺寸 PNG，原录像未改变。");
            }
            Some(Err(reason)) => {
                ui.colored_label(ui.visuals().warn_fg_color, reason);
            }
            None => {}
        }
        false
    }
}
