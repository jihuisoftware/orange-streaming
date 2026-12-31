//! Shared review and exclusive publication for archived and live pictures.
use eframe::egui;
use image::{ImageEncoder, RgbaImage};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::mpsc,
};

pub(crate) type Result<T> = std::result::Result<T, &'static str>;
const WRITE: &str = "无法写入 PNG，请检查目录权限和磁盘空间";
pub(crate) fn save(pixels: &RgbaImage, dest: &Path, check: impl Fn() -> Result<()>) -> Result<()> {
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
    check()?;
    let (mut file, output) = orange_program::local_media::stage_for(dest).map_err(|_| WRITE)?;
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
    file.persist_noclobber(output)
        .map_err(|e| match e.error.kind() {
            std::io::ErrorKind::AlreadyExists => "文件已存在，请选择其他文件名",
            _ => WRITE,
        })?;
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn deep_png_destination_never_replaces_an_existing_picture() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir
        .path()
        .join("recorded scenes".repeat(10))
        .join("a deep album".repeat(12));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("封面.png");
    let pixels = RgbaImage::from_pixel(20, 12, image::Rgba([99, 30, 45, 255]));
    save(&pixels, &file, || Ok(())).unwrap();
    assert!(save(&RgbaImage::new(4, 4), &file, || Ok(())).is_err());
    assert!(image::open(file).unwrap().to_rgba8() == pixels);
    assert_eq!(folder.read_dir().unwrap().count(), 1);
}

pub(crate) fn task<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> mpsc::Receiver<Result<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new()
        .name("picture-review".into())
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    rx
}

pub(crate) fn poll<T>(rx: &mpsc::Receiver<Result<T>>) -> Option<Result<T>> {
    match rx.try_recv() {
        Ok(value) => Some(value),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("单帧处理线程已退出，请重试")),
    }
}

pub(crate) fn preview(
    ui: &mut egui::Ui,
    slot: &mut Option<egui::TextureHandle>,
    image: &RgbaImage,
) {
    let size = egui::vec2(image.width() as f32, image.height() as f32);
    ui.label(format!(
        "{} × {} 像素 · 移动指针检查局部细节",
        image.width(),
        image.height()
    ));
    let texture = slot.get_or_insert_with(|| {
        ui.ctx().load_texture(
            "picture-review",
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
}
