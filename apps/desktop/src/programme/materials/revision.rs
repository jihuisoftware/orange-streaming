//! The catalogue and any selected script copies are reviewed locally.
//! Parent editors persist a single change through their usual save path.
mod review;
#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::{
    materials::{
        Catalog,
        revision::{Applied, Batch, MAX_BYTES},
    },
    rundown::Rundown,
};
use review::{Action, Review};
use std::{
    io::{Read, Write},
    path::Path,
};

pub(super) enum View {
    Editor,
    Reviewing,
    Changed(usize, String),
}

#[derive(Default)]
pub(super) struct Panel {
    review: Option<Review>,
    undo: Option<Applied>,
    exporting: bool,
    message: String,
}

fn save_csv(path: &Path, catalog: &Catalog) -> Result<(), String> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
    {
        return Err("请选择新的 CSV 文件".into());
    }
    let bytes = catalog.revision_csv()?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("保存位置无效")?)
        .map_err(|_| "无法在此目录创建文件")?;
    tmp.write_all(&bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "更新表写入失败，请核对磁盘空间和权限")?;
    tmp.persist_noclobber(path)
        .map_err(|_| "未保存，请选择尚不存在的文件名")?;
    Ok(())
}

fn load(path: &Path, sheet: &Rundown) -> Result<Review, String> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_| "无法读取资料更新表")?;
    Ok(Review::new(Batch::open(sheet, &data)?))
}

impl Panel {
    // Only apply and undo change the sheet. Browsing and cancelling never save.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, sheet: &mut Rundown) -> View {
        if self.undo.as_ref().is_some_and(|u| !u.can_undo(sheet)) {
            self.undo = None;
        }
        if self
            .review
            .as_ref()
            .is_some_and(|r| !r.batch.current(sheet))
        {
            self.review = None;
            self.message = "资料或节目单已变化，已关闭旧的核对表。".into();
        }
        if let Some(review) = &mut self.review {
            match review.show(ui, sheet) {
                Action::Cancel => self.review = None,
                Action::Apply => match review.batch.apply(sheet, &review.decisions) {
                    Ok(applied) => {
                        let summary = applied.summary;
                        let status = format!(
                            "已应用 · 新增 {} 条 · 更新 {} 条 · 待审核 {} 条 · 替换 {} 段 · 追加 {} 段",
                            summary.added,
                            summary.updated,
                            summary.added + summary.updated - summary.approved,
                            summary.replaced,
                            summary.appended
                        );
                        self.undo = Some(applied);
                        self.review = None;
                        self.message.clear();
                        return View::Changed(summary.first.unwrap_or_default(), status);
                    }
                    Err(e) => self.message = e,
                },
                Action::Wait => {}
            }
            if !self.message.is_empty() {
                ui.weak(&self.message);
            }
            return View::Reviewing;
        }
        if self.exporting {
            ui.strong("导出资料更新表");
            ui.label(format!("包含本房间的 {} 条资料，含未审核内容、别名、事实和播报话术。请仅交给可信的编辑人员。",sheet.materials.cards.len()));
            ui.weak("保留「原版本」列便于识别修改冲突。表格不会自动授予审核状态。");
            ui.horizontal_wrapped(|ui| {
                if ui.button("另存更新表…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("UTF-8 CSV", &["csv"])
                        .set_file_name("Orange-materials.csv")
                        .save_file()
                    {
                        self.message = match save_csv(&path, &sheet.materials) {
                            Ok(()) => "更新表已保存。编辑后用「核对 CSV 更新…」读取。".into(),
                            Err(e) => e,
                        };
                    }
                    self.exporting = false;
                }
                if ui.button("取消导出").clicked() {
                    self.exporting = false;
                }
            });
            return View::Reviewing;
        }
        let mut revert = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("核对 CSV 更新…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("UTF-8 CSV", &["csv"])
                    .pick_file()
            {
                self.message.clear();
                match load(&path, sheet) {
                    Ok(view) => self.review = Some(view),
                    Err(e) => self.message = e,
                }
            }
            if ui
                .add_enabled(
                    !sheet.materials.cards.is_empty(),
                    egui::Button::new("导出更新表…"),
                )
                .clicked()
            {
                self.exporting = true;
                self.message.clear();
            }
            if self.undo.is_some() && ui.button("撤销本次更新").clicked() {
                revert = true;
            }
        });
        if revert && let Some(applied) = self.undo.take() {
            match applied.undo(sheet) {
                Ok(()) => return View::Changed(0, "已撤销本次资料和节目单更新".into()),
                Err(e) => self.message = e,
            }
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if self.review.is_some() || self.exporting {
            View::Reviewing
        } else {
            View::Editor
        }
    }
}
