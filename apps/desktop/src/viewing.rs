use base64::Engine as _;
use eframe::egui;
use orange_program::viewing::{Check, Observation, Receiver};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

/// Earlier controls in a scroll area may claim more width than the visible
/// viewport. Fit the programme itself within the visible horizontal bounds.
pub fn programme_texture(ui: &mut egui::Ui, tex: &egui::TextureHandle) -> egui::Response {
    let size = tex.size_vec2();
    let left = ui.next_widget_position().x;
    let right = ui.clip_rect().right().min(ui.ctx().content_rect().right());
    let w = ui.available_width().min(right - left).clamp(1., size.x);
    ui.add(egui::Image::from_texture((tex.id(), size)).fit_to_exact_size(size * (w / size.x)))
}
pub fn thumbnail(
    encoded: &str,
    canvas: orange_program::canvas::Canvas,
) -> Option<egui::ColorImage> {
    if encoded.len() > 65536 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    thumbnail_bytes(&bytes, canvas)
}
pub fn thumbnail_bytes(
    bytes: &[u8],
    canvas: orange_program::canvas::Canvas,
) -> Option<egui::ColorImage> {
    if bytes.len() > orange_program::monitor_feed::MAX_JPEG {
        return None;
    }
    let (w, h) = canvas.size();
    if image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg)
        .into_dimensions()
        .ok()?
        != (w / 4, h / 4)
    {
        return None;
    }
    let rgb = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgb8();
    Some(egui::ColorImage::from_rgb(
        [rgb.width() as usize, rgb.height() as usize],
        rgb.as_raw(),
    ))
}

#[derive(Default)]
pub struct Editor {
    form: Option<Form>,
}
struct Form {
    scope: String,
    target: String,
    connection: i64,
    site: Option<Receiver>,
    picture: Option<bool>,
    sound: Option<bool>,
    evidence: Option<String>,
    reading: Option<HashJob>,
    error: String,
}
struct HashJob {
    result: mpsc::Receiver<Result<String, String>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for HashJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
fn digest_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let mut input = std::fs::File::open(path).map_err(|_| "无法打开证据文件")?;
    let original = input.metadata().map_err(|_| "无法读取证据文件信息")?;
    if !original.is_file() || original.len() == 0 {
        return Err("请选择已保存的非空截图或录像".into());
    }
    let mut buf = vec![0u8; 128 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        let n = input.read(&mut buf).map_err(|_| "读取证据文件失败")?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        total += n as u64;
    }
    let final_meta = input.metadata().map_err(|_| "无法复核文件信息")?;
    if total != original.len()
        || total != final_meta.len()
        || final_meta.modified().ok() != original.modified().ok()
    {
        return Err("文件正在变化，请先保存片段再核验".into());
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn summary(o: &Observation) -> String {
    let member = o
        .member
        .map(|id| format!("成员 #{id}"))
        .unwrap_or_else(|| "本机运营".into());
    format!(
        "{} UTC · {} · {} #{} · {} · {}",
        o.at_utc,
        member,
        o.check.destination,
        o.check.connection,
        o.check.receiver.label(),
        o.check.result()
    )
}
#[cfg(test)]
mod tests;
impl Editor {
    pub fn show<'a>(
        &mut self,
        ui: &mut egui::Ui,
        scope: &str,
        id: &str,
        connection: i64,
        current: impl Iterator<Item = &'a Observation>,
    ) -> Option<Check> {
        let mut platform = false;
        for o in current {
            platform |= o.check.receiver == Receiver::PlatformPlayer;
            ui.label(summary(o));
        }
        if !platform {
            ui.label("本次连接：平台观看端待核验");
        }
        if self
            .form
            .as_ref()
            .is_some_and(|f| f.target == id && (f.scope != scope || f.connection != connection))
        {
            self.form = None;
        }
        if connection <= 0 {
            return None;
        }
        if self
            .form
            .as_ref()
            .is_none_or(|f| f.target != id || f.scope != scope)
        {
            if ui.button("记录实际观看结果").clicked() {
                self.form = Some(Form {
                    scope: scope.into(),
                    target: id.into(),
                    connection,
                    site: None,
                    picture: None,
                    sound: None,
                    evidence: None,
                    reading: None,
                    error: String::new(),
                });
            }
            return None;
        }
        let f = self.form.as_mut()?;
        ui.label(format!("记录连接 #{connection} 的观看结果"));
        ui.horizontal_wrapped(|ui| {
            for s in [Receiver::PlatformPlayer, Receiver::ControlledReceiver] {
                ui.selectable_value(&mut f.site, Some(s), s.label());
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut f.picture, Some(true), "看到画面");
            ui.selectable_value(&mut f.picture, Some(false), "没有画面");
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut f.sound, Some(true), "听到声音");
            ui.selectable_value(&mut f.sound, Some(false), "没有声音");
        });
        if let Some(rx) = &f.reading {
            match rx.result.try_recv() {
                Ok(Ok(digest)) => {
                    f.evidence = Some(digest);
                    f.reading = None;
                }
                Ok(Err(e)) => {
                    f.error = e;
                    f.reading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    f.error = "证据读取中断".into();
                    f.reading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if ui
            .add_enabled(
                f.reading.is_none(),
                egui::Button::new("选择观看端截图或录像（可选，只记录 SHA-256）"),
            )
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    "观看端证据",
                    &["png", "jpg", "jpeg", "mp4", "flv", "mkv", "webm", "mov"],
                )
                .pick_file()
        {
            let (tx, rx) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            f.reading = Some(HashJob {
                result: rx,
                cancel: cancel.clone(),
            });
            f.evidence = None;
            f.error.clear();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = digest_file(&path, &cancel);
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if let Some(hash) = &f.evidence {
            ui.monospace(hash);
        }
        if !f.error.is_empty() {
            ui.label(&f.error);
        }
        if (f.evidence.is_some() || !f.error.is_empty() || f.reading.is_some())
            && ui.button("不附证据文件").clicked()
        {
            f.reading = None;
            f.error.clear();
            f.evidence = None;
        }
        let ready = f.site.is_some()
            && f.picture.is_some()
            && f.sound.is_some()
            && f.reading.is_none()
            && f.error.is_empty();
        if ui
            .add_enabled(ready, egui::Button::new("保存本次观察"))
            .clicked()
        {
            match crate::secrets::token() {
                Ok(request_id) => {
                    let check = Check {
                        request_id,
                        destination: id.into(),
                        connection,
                        receiver: f.site?,
                        picture: f.picture?,
                        sound: f.sound?,
                        evidence_sha256: f.evidence.take(),
                    };
                    self.form = None;
                    return Some(check);
                }
                Err(_) => f.error = "无法生成记录编号".into(),
            }
        }
        if ui.button("取消记录").clicked() {
            self.form = None;
        }
        None
    }
}
