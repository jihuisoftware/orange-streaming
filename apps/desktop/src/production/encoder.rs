//! Enumeration runs in the worker. A saved selection never silently falls back.
use super::worker;
use eframe::egui;
use orange_program::video::{Encoder, Profile};
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct Picker {
    choices: Option<Vec<Encoder>>,
    loading: Option<mpsc::Receiver<Result<Vec<Encoder>, &'static str>>>,
    error: Option<&'static str>,
}
impl Picker {
    fn refresh(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        self.error = None;
        std::thread::spawn(move || {
            let list = std::env::current_exe()
                .map_err(|_| "找不到程序路径")
                .and_then(|app| {
                    worker::encoders(&app.with_file_name(format!(
                        "orange-media-worker{}",
                        std::env::consts::EXE_SUFFIX
                    )))
                });
            let _ = tx.send(list);
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, profile: &mut Profile) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Ok(list)) => {
                    self.loading = None;
                    self.choices = Some(list);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => {
                    self.loading = None;
                    self.choices = None;
                    self.error = Some("无法读取编码器，请检查媒体进程。");
                }
            }
        }
        let choices = self.choices.as_deref().unwrap_or_default();
        let default = if cfg!(windows) {
            "Windows 系统默认"
        } else {
            "系统默认"
        };
        let selected = profile
            .encoder
            .as_ref()
            .and_then(|id| choices.iter().find(|e| e.id.eq_ignore_ascii_case(id)));
        let missing = profile.encoder.is_some() && selected.is_none() && self.choices.is_some();
        let text = match (selected, profile.encoder.is_some(), missing) {
            (Some(e), _, _) => e.name.as_str(),
            (_, false, _) => default,
            (_, _, true) => "所选编码器不可用",
            _ => "已指定本机编码器，请读取列表",
        };
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("H.264 编码器");
            egui::ComboBox::from_id_salt("video-encoder")
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut profile.encoder, None, default);
                    for e in choices {
                        ui.selectable_value(&mut profile.encoder, Some(e.id.clone()), &e.name);
                    }
                });
            refresh = ui
                .add_enabled(self.loading.is_none(), egui::Button::new("读取编码器"))
                .clicked();
            if self.loading.is_some() {
                ui.spinner();
            }
        });
        if missing {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "设备已变化，请重新选择编码器并检查。",
            );
        } else if let Some(err) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, err);
        } else if self.choices.is_some() && choices.is_empty() {
            ui.weak("没有可选编码器，请使用系统默认并执行检查。");
        } else if selected.is_some() && cfg!(windows) {
            ui.weak("请用本场全部画幅试编码，硬件支持的分辨率与同时编码路数可能不同。");
        }
        if refresh {
            self.refresh(ui.ctx().clone());
        }
    }
}
