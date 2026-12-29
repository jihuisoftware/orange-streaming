//! Local markers follow a specific recording segment. Recorder status
//! contains only the most recent acknowledgement, never the private note.
use super::review;
use crate::timecode::timestamp;
use eframe::egui;
use orange_sessions::{
    Record,
    marks::{Category, LIMIT, MAX_NOTE, Request},
};
use serde_json::Value;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Live {
    session: String,
    category: Category,
    note: String,
    sent: Option<(u32, String, Instant)>,
}
impl Live {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        rec: &Value,
        enabled: bool,
    ) -> Option<Request> {
        let id = session?;
        if self.session != id {
            *self = Self {
                session: id.into(),
                ..Default::default()
            };
        }
        let state = &rec["bookmarks"];
        let version = u32::try_from(state["version"].as_u64()?).ok()?;
        let run = rec["run"].as_u64()?;
        let part = u32::try_from(rec["parts"].as_u64()?).ok()?;
        let last = &state["last"];
        if let Some((expected, text, at)) = &self.sent {
            if version == *expected && last["state"] == "saved" && self.note == *text {
                self.note.clear();
            }
            if (version >= *expected && last["state"] != "saving")
                || at.elapsed() > Duration::from_secs(3)
            {
                self.sent = None;
            }
        }
        let mut submit = false;
        if rec["state"] == "recording" && rec["segment_video_ms"].is_u64() {
            let ready = enabled && state["ready"] == true && self.sent.is_none() && version < LIMIT;
            let shortcut=ready && !ui.ctx().wants_keyboard_input() && ui.input(|i| i.focused && i.events.iter().any(|e|matches!(e,
                egui::Event::Key{key:egui::Key::F5,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(ready, egui::Button::new("标记高光  F5"))
                    .on_hover_text("使用录像写入端最近的画面时间。标记不会另存视频或阻止滚动清理。")
                    .clicked()
                    || shortcut
                {
                    submit = true;
                }
                egui::ComboBox::from_id_salt("bookmark-category")
                    .width(76.)
                    .selected_text(self.category.label())
                    .show_ui(ui, |ui| {
                        for c in Category::ALL {
                            ui.selectable_value(&mut self.category, c, c.label());
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.note)
                        .desired_width(165.)
                        .char_limit(MAX_NOTE)
                        .hint_text("本机备注（可选）"),
                );
            });
            if version >= LIMIT {
                ui.weak("本场标记已达上限");
            }
        } else if rec["state"] == "recording" {
            ui.weak("等待新的录像画面后可标记。");
        }
        if let (Some(t), Some(run), Some(part), Ok(category)) = (
            last["at_ms"].as_u64(),
            last["run"].as_u64(),
            last["part"].as_u64(),
            serde_json::from_value::<Category>(last["category"].clone()),
        ) {
            let label = format!(
                "标记 #{version} · {} · 录制 {run} 第 {part} 段 · {}",
                category.label(),
                timestamp(t)
            );
            match last["state"].as_str() {
                Some("saved") => {
                    ui.weak(format!("{label} · 已保存"));
                }
                Some("saving") => {
                    ui.label(format!("{label} · 正在保存…"));
                }
                Some("failed") => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("{label} · 未保存，请核对本场历史记录"),
                    );
                }
                _ => {}
            }
        }
        if !submit {
            return None;
        }
        let mark = Request {
            version,
            seen_ms: rec["segment_video_ms"].as_u64()?,
            run,
            part,
            category: self.category,
            note: self.note.clone(),
        };
        if !mark.valid() {
            ui.colored_label(ui.visuals().error_fg_color, "请移除备注中的控制字符");
            return None;
        }
        self.sent = Some((version + 1, self.note.clone(), Instant::now()));
        Some(mark)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Focus {
    pub number: u32,
    pub at_ms: u64,
    pub before: u32,
    pub after: u32,
    pub bytes: u64,
}

impl Focus {
    pub(in crate::history) fn range(self, duration_ms: u64) -> Option<std::ops::Range<u64>> {
        if self.at_ms >= duration_ms {
            return None;
        }
        let start = self.at_ms.saturating_sub(u64::from(self.before) * 1000);
        let end = self
            .at_ms
            .saturating_add(u64::from(self.after) * 1000)
            .min(duration_ms);
        (start < end).then_some(start..end)
    }
}

#[derive(Default)]
pub(super) struct Archive {
    session: String,
    filter: Option<Category>,
    query: String,
    before: u32,
    after: u32,
    page: usize,
}

impl Archive {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        r: &Record,
        ended: bool,
        review: &mut review::Panel,
    ) {
        if r.recording_marks.is_empty() {
            return;
        }
        if self.session != id {
            *self = Self {
                session: id.into(),
                before: 15,
                after: 5,
                ..Default::default()
            };
        }
        egui::CollapsingHeader::new(format!("高光标记 · {} 条", r.recording_marks.len()))
            .id_salt(("marks", id))
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let old = self.filter;
                    ui.selectable_value(&mut self.filter, None, "全部");
                    for c in Category::ALL {
                        ui.selectable_value(&mut self.filter, Some(c), c.label());
                    }
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.query)
                                .hint_text("搜索标记备注")
                                .desired_width(145.)
                                .char_limit(MAX_NOTE),
                        )
                        .changed()
                        || self.filter != old
                    {
                        self.page = 0;
                    }
                });
                if ended {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("高光范围");
                        ui.add(
                            egui::DragValue::new(&mut self.before)
                                .range(0..=300)
                                .prefix("前 ")
                                .suffix(" 秒"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut self.after)
                                .range(1..=300)
                                .prefix("后 ")
                                .suffix(" 秒"),
                        );
                        ui.weak("只选当前分段，另存前再核对切点。");
                    });
                } else {
                    ui.weak("结束本场并刷新场次后可定位录像。");
                }
                const PAGE: usize = 10;
                let query = self.query.trim().to_lowercase();
                let matches: Vec<_> = r
                    .recording_marks
                    .iter()
                    .filter(|m| {
                        self.filter.is_none_or(|f| m.category == f)
                            && (query.is_empty() || m.note.to_lowercase().contains(&query))
                    })
                    .collect();
                let pages = matches.len().div_ceil(PAGE);
                if pages == 0 {
                    ui.weak("没有符合条件的标记");
                    return;
                }
                self.page = self.page.min(pages - 1);
                if pages > 1 {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(self.page > 0, egui::Button::new("上一页标记"))
                            .clicked()
                        {
                            self.page -= 1;
                        }
                        ui.label(format!("{} / {pages}", self.page + 1));
                        if ui
                            .add_enabled(self.page + 1 < pages, egui::Button::new("下一页标记"))
                            .clicked()
                        {
                            self.page += 1;
                        }
                    });
                }
                for mark in matches.into_iter().skip(PAGE * self.page).take(PAGE) {
                    ui.push_id(mark.number, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("#{} · {}", mark.number, mark.category.label()));
                            ui.label(format!(
                                "录制 {} 第 {} 段 · {}",
                                mark.run,
                                mark.part,
                                timestamp(mark.at_ms)
                            ));
                            if !mark.note.is_empty() {
                                ui.label(&mark.note);
                            }
                            if !ended {
                                return;
                            }
                            let Some(file) =
                                r.recordings.iter().find(|file| file.path == mark.path)
                            else {
                                ui.weak("缺少原分段记录");
                                return;
                            };
                            let mut open =
                                |ui: &mut egui::Ui, label: &str, path: &str, bytes: u64| {
                                    if ui.small_button(label).clicked() {
                                        review.open_mark(
                                            ui.ctx(),
                                            Path::new(path),
                                            Focus {
                                                number: mark.number,
                                                at_ms: mark.at_ms,
                                                before: self.before,
                                                after: self.after,
                                                bytes,
                                            },
                                        );
                                    }
                                };
                            let mp4 = |p: &str| {
                                Path::new(p)
                                    .extension()
                                    .is_some_and(|x| x.eq_ignore_ascii_case("mp4"))
                            };
                            if file.kept {
                                ui.strong("已保留");
                            }
                            if file.expired {
                                ui.weak("原分段已滚动清理");
                            } else if !file.complete {
                                ui.weak("原分段未完成，请先检查并恢复");
                            } else if mp4(&file.path) {
                                open(ui, "定位并选取片段", &file.path, file.bytes);
                            } else {
                                ui.weak("使用下方的 MP4 回放副本");
                            }
                            for (index, copy) in r
                                .copies
                                .iter()
                                .filter(|c| c.original == file.path && mp4(&c.path))
                                .enumerate()
                            {
                                open(
                                    ui,
                                    &format!("定位副本 {}", index + 1),
                                    &copy.path,
                                    copy.bytes,
                                );
                            }
                        });
                    });
                }
            });
    }
}
