use eframe::egui;
use orange_program::{
    presenter::{InstalledVoice, Presenter},
    rundown::Rundown,
};
use std::{collections::BTreeMap, sync::mpsc};

#[derive(Default)]
pub struct Editor {
    voices: Vec<InstalledVoice>,
    loading: Option<mpsc::Receiver<Result<Vec<InstalledVoice>, String>>>,
    status: String,
}
#[cfg(all(test, windows))]
mod tests;
fn installed() -> Result<Vec<InstalledVoice>, String> {
    #[cfg(windows)]
    {
        orange_voice::installed().map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe()
            .map_err(|_| "无法定位程序")?
            .with_file_name("orange-media-worker");
        let out = std::process::Command::new(exe)
            .arg("--voices")
            .output()
            .map_err(|_| "无法读取音色")?;
        if !out.status.success() {
            return Err("无法读取中文音色".into());
        }
        serde_json::from_slice(&out.stdout).map_err(|_| "中文音色列表无效".into())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("当前平台不支持中文音色".into())
    }
}
impl Editor {
    pub fn show<'a>(
        &'a mut self,
        ui: &mut egui::Ui,
        sheet: &mut Rundown,
        digest: &str,
        remote: impl Iterator<Item = &'a InstalledVoice>,
    ) -> bool {
        ui.collapsing("当前角色的人设与音色", |ui| {
            if let Some(rx) = &self.loading {
                match rx.try_recv() {
                    Ok(Ok(voices)) => {
                        self.status = format!("本机已读取 {} 种简体中文音色", voices.len());
                        self.voices = voices;
                        self.loading = None;
                    }
                    Ok(Err(e)) => {
                        self.status = e;
                        self.loading = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.status = "音色读取任务已退出".into();
                        self.loading = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if ui
                .add_enabled(
                    self.loading.is_none(),
                    egui::Button::new("读取本机中文音色"),
                )
                .clicked()
            {
                let (tx, rx) = mpsc::channel();
                self.loading = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(installed());
                    ctx.request_repaint();
                });
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            let old = sheet.presenters.get(digest).cloned().unwrap_or_default();
            let mut draft = old.clone();
            ui.label("主持人设");
            ui.add(
                egui::TextEdit::multiline(&mut draft.persona)
                    .char_limit(400)
                    .desired_rows(2)
                    .hint_text("角色的身份、语气和回答风格"),
            );
            ui.label("角色背景资料");
            ui.add(
                egui::TextEdit::multiline(&mut draft.background)
                    .char_limit(800)
                    .desired_rows(2)
                    .hint_text("这个角色的经历或专长"),
            );
            let options: BTreeMap<_, _> = self
                .voices
                .iter()
                .chain(remote)
                .map(|v| (v.id.as_str(), v.name.as_str()))
                .collect();
            let selected = if draft.voice.id.is_empty() {
                "执行端默认中文音色"
            } else {
                options
                    .get(draft.voice.id.as_str())
                    .copied()
                    .unwrap_or(&draft.voice.id)
            };
            egui::ComboBox::from_label("播出音色")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.voice.id, String::new(), "执行端默认中文音色");
                    for (id, name) in options {
                        ui.selectable_value(&mut draft.voice.id, id.to_owned(), name);
                    }
                });
            ui.add(egui::Slider::new(&mut draft.voice.rate_percent, 60..=160).text("语速 %"));
            ui.add(egui::Slider::new(&mut draft.voice.pitch_percent, 70..=140).text("音高 %"));
            if old != Presenter::default() && ui.button("恢复角色默认主持设置").clicked()
            {
                draft = Presenter::default();
            }
            if draft == old {
                return false;
            }
            if draft == Presenter::default() {
                sheet.presenters.remove(digest);
            } else if sheet.presenters.len() < 32 || sheet.presenters.contains_key(digest) {
                sheet.presenters.insert(digest.to_owned(), draft);
            } else {
                self.status = "本房间已保存 32 个版本的设置，请先将闲置版本恢复默认".into();
                return false;
            }
            true
        })
        .body_returned
        .unwrap_or(false)
    }
}
