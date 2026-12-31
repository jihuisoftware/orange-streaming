//! One archived presentation frame, kept only for the duration of review.
//! Neither the live replay view nor an alignment report can request a file.
use super::{SyncWindow, clock, egui};
use crate::history::png::{self, poll, task};
use crate::history::review::Result;
use image::RgbaImage;
use orange_program::recording::recovery::{clip::Revision, open_review};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};
#[cfg(test)]
pub(super) mod tests;

const CHANGED: &str = "录像已移动或变化，请重新打开录像";

fn save(source: &Path, revision: Revision, pixels: &RgbaImage, dest: &Path) -> Result<()> {
    let _pin = open_review(source).map_err(|_| CHANGED)?;
    let check = || {
        (Revision::read(source).ok() == Some(revision))
            .then_some(())
            .ok_or(CHANGED)
    };
    png::save(pixels, dest, check)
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
        png::preview(ui, &mut self.texture, image);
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
