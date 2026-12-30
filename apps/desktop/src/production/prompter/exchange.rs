//! Import and save directly from the operator editor. Background tasks
//! own immutable snapshots. Only the review button can install a new draft.
use super::{
    Panel, Scene, egui,
    file::{self, EXT, Import},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

enum Done {
    Loaded(Import),
    Saved,
}
type Result = std::result::Result<Option<Done>, &'static str>;

pub(super) struct Task {
    rx: mpsc::Receiver<Result>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub(super) struct Preview {
    pub import: Import,
    links: Vec<(usize, u32, bool)>,
}
impl Preview {
    pub fn new(import: Import, scenes: &[Scene]) -> Self {
        let links = import.check(scenes);
        Self { import, links }
    }

    fn show(&mut self, ui: &mut egui::Ui, scenes: &[Scene], replace: bool) -> Decision {
        let import = &self.import;
        let mut decision = Decision::Wait;
        ui.heading("核对提词稿");
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} 段 · {} 字",
                import.count,
                import.text().chars().count()
            ));
            if import.plain {
                ui.weak("纯文本 · 保留当前字号与速度");
            } else {
                let (size, rate) = import.settings();
                ui.label(format!(
                    "字号 {size} · {rate} 行/分 · {} 个场景关联",
                    self.links.len()
                ));
                if !self.links.is_empty() && ui.button("重新核对场景").clicked() {
                    self.links = import.check(scenes);
                }
            }
        });
        let bad = self.links.iter().any(|v| !v.2);
        egui::ScrollArea::vertical()
            .id_salt("prompt-review")
            .max_height(186.)
            .show(ui, |ui| {
                for &(section, id, ok) in &self.links {
                    if ok {
                        ui.label(format!("第 {section} 段 · 场景 #{id} · 匹配"));
                    } else {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("第 {section} 段 · 场景 #{id} · 缺失或内容已变"),
                        );
                    }
                }
                ui.separator();
                ui.add(egui::Label::new(import.text()).wrap());
            });
        if bad {
            ui.weak("场景不匹配。可只取文字，再为各段重新选择场景。");
        }
        if replace {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "确认后会替换本窗口的稿件和关联。",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if !import.plain
                && ui
                    .add_enabled(!bad, egui::Button::new("确认载入提词稿"))
                    .clicked()
            {
                decision = Decision::Install(false);
            }
            if ui
                .button(if import.plain {
                    "确认载入纯文本"
                } else {
                    "仅载入文字"
                })
                .clicked()
            {
                decision = Decision::Install(true);
            }
            if ui.button("取消载入").clicked() {
                decision = Decision::Cancel;
            }
        });
        decision
    }
}

enum Decision {
    Wait,
    Cancel,
    Install(bool),
}

impl Panel {
    fn start_task(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&AtomicBool) -> Result + Send + 'static,
    ) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        self.note = "";
        self.clear = false;
        if std::thread::Builder::new()
            .name("prompt-file".into())
            .spawn(move || {
                let _ = tx.send(work(&stop));
                ctx.request_repaint();
            })
            .is_err()
        {
            self.note = "无法启动提词稿文件操作。";
            return;
        }
        self.task = Some(Task { rx, cancelled });
    }

    fn open_file(&mut self, ctx: &egui::Context) {
        self.start_task(ctx, |cancelled| {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("提词稿或 UTF-8 文本", &[EXT, "txt"])
                .pick_file()
            else {
                return Ok(None);
            };
            if cancelled.load(Ordering::Acquire) {
                return Ok(None);
            }
            Import::read(&path).map(|v| Some(Done::Loaded(v)))
        });
    }
    fn save_file(&mut self, ctx: &egui::Context, scenes: &[Scene], plain: bool) {
        let bytes = match file::encode(self, scenes, plain) {
            Ok(data) => data,
            Err(e) => {
                self.note = e;
                return;
            }
        };
        self.start_task(ctx, move |cancelled| {
            let ext = if plain { "txt" } else { EXT };
            let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    if plain {
                        "UTF-8 纯文本"
                    } else {
                        "Orange 提词稿"
                    },
                    &[ext],
                )
                .set_file_name(format!("Orange.{ext}"))
                .save_file()
            else {
                return Ok(None);
            };
            if cancelled.load(Ordering::Acquire) {
                return Ok(None);
            }
            file::save(&path, &bytes, plain)?;
            Ok(Some(Done::Saved))
        });
    }

    pub(super) fn files(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) -> bool {
        if let Some(task) = &self.task {
            match task.rx.try_recv() {
                Ok(Ok(Some(Done::Loaded(v)))) => self.preview = Some(Preview::new(v, scenes)),
                Ok(Ok(Some(Done::Saved))) => self.note = "提词稿已另存。",
                Ok(Ok(None)) => {}
                Ok(Err(err)) => self.note = err,
                Err(mpsc::TryRecvError::Disconnected) => self.note = "提词稿操作中断，原稿仍保留。",
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    ui.label("正在处理提词稿，请在文件窗口中完成选择或取消。");
                    return true;
                }
            }
            self.task = None;
        }
        if let Some(mut preview) = self.preview.take() {
            match preview.show(ui, scenes, !self.draft.trim().is_empty()) {
                Decision::Wait => self.preview = Some(preview),
                Decision::Cancel => self.note = "已取消载入。",
                Decision::Install(only) => match preview.import.install(self, scenes, only) {
                    Ok(()) => self.note = "已载入，请核对文字并选择提词模式。",
                    Err(err) => {
                        self.note = err;
                        preview.links = preview.import.check(scenes);
                        self.preview = Some(preview);
                    }
                },
            }
            if !self.note.is_empty() {
                ui.label(self.note);
            }
            return true;
        }
        let has_text = !self.draft.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            if ui.button("打开提词稿…").clicked() {
                self.open_file(ui.ctx());
            }
            if ui.button("宠物街四站导览").clicked() {
                match Import::parse(
                    include_bytes!("../../../../../assets/templates/PetStreet.orange-prompt"),
                    false,
                ) {
                    Ok(v) => {
                        self.preview = Some(Preview::new(v, scenes));
                        self.note = "";
                        self.clear = false;
                    }
                    Err(e) => self.note = e,
                }
            }
            if ui
                .add_enabled(has_text, egui::Button::new("另存提词稿…"))
                .on_hover_text("保存文字、字号、速度和当前已保存场景的内容摘要。")
                .clicked()
            {
                self.save_file(ui.ctx(), scenes, false);
            }
            if ui
                .add_enabled(has_text, egui::Button::new("另存 TXT…"))
                .on_hover_text("只保存 UTF-8 文字。")
                .clicked()
            {
                self.save_file(ui.ctx(), scenes, true);
            }
        });
        self.task.is_some() || self.preview.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn closing_reader_cancels_in_flight_work_and_a_late_result_cannot_replace_a_new_draft() {
        let ctx = egui::Context::default();
        let mut panel = Panel {
            visible: true,
            draft: "old".into(),
            ..Default::default()
        };
        let (gate, wait) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        panel.start_task(&ctx, move |cancelled| {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            tx.send(cancelled.load(Ordering::Acquire)).unwrap();
            Ok(Some(Done::Loaded(Import::parse(b"late copy", true)?)))
        });
        panel.dismiss();
        panel.draft = "new".into();
        gate.send(()).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(panel.task.is_none() && panel.preview.is_none());
        assert_eq!(panel.draft, "new");
    }

    #[test]
    fn completed_io_only_stages_a_review_and_never_auto_applies() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("question.txt");
        file::save(&path, b"new copy", true).unwrap();
        let ctx = egui::Context::default();
        let mut panel = Panel {
            visible: true,
            draft: "current copy".into(),
            ..Default::default()
        };
        panel.start_task(&ctx, move |_| Ok(Some(Done::Loaded(Import::read(&path)?))));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while panel.task.is_some() {
            let _ = ctx.run(Default::default(), |ctx| {
                panel.show(ctx, 1, &[], None, super::super::Feed::Waiting)
            });
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
        assert_eq!(panel.preview.as_ref().unwrap().import.text(), "new copy");
        assert_eq!(panel.draft, "current copy");
        panel.dismiss();
        assert!(panel.preview.is_none());
        assert_eq!(panel.draft, "current copy");
    }
}
