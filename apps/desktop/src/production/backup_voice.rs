//! Approve exactly the bytes read from the local WAV. The selected file
//! name, preview peaks and consent state stay in this controller.
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(all(test, windows))]
pub(crate) mod tests;
use eframe::egui;
use orange_program::backup_voice::{self, Action, Edit, Reason, Status};
use std::{io::Read, path::Path, sync::mpsc};

struct Clip {
    name: String,
    data: String,
    samples: usize,
    peak: u16,
    envelope: Vec<u16>,
}
impl Clip {
    fn read(path: &Path) -> Result<Self, &'static str> {
        let file = std::fs::File::open(path).map_err(|_| "未能打开备用录音")?;
        let mut raw = Vec::new();
        file.take((backup_voice::MAX_FILE + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|_| "无法读取备用录音")?;
        let pcm = backup_voice::wave(&raw)?;
        let peak = backup_voice::validate(&pcm)?;
        let envelope = pcm
            .chunks(pcm.len().div_ceil(120))
            .map(|v| v.iter().map(|n| n.unsigned_abs()).max().unwrap_or_default())
            .collect();
        let bytes = pcm.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        Ok(Self {
            name,
            data: STANDARD.encode(bytes),
            samples: pcm.len(),
            peak,
            envelope,
        })
    }
    fn draw(&self, ui: &mut egui::Ui) {
        ui.label(format!(
            "{} · {:.2} 秒 · 峰值 {:.1}%",
            self.name,
            self.samples as f32 / 48000.,
            self.peak as f32 * 100. / 32768.
        ));
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().clamp(100., 440.), 36.),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., ui.visuals().extreme_bg_color);
        let step = rect.width() / self.envelope.len() as f32;
        for (i, n) in self.envelope.iter().enumerate() {
            let x = rect.left() + (i as f32 + 0.5) * step;
            let h = (*n as f32 / 32768. * rect.height() * 0.5).max(0.5);
            painter.vline(
                x,
                rect.center().y - h..=rect.center().y + h,
                egui::Stroke::new(step * 0.8, ui.visuals().text_color()),
            );
        }
    }
}
type Selection = Result<Option<Clip>, &'static str>;
#[derive(Default)]
pub(crate) struct Panel {
    open: bool,
    scope: Option<(String, u64)>,
    selection: Option<mpsc::Receiver<Selection>>,
    clip: Option<Clip>,
    approved: bool,
    automatic: bool,
    issue: Option<&'static str>,
}
impl Panel {
    fn choose(&mut self, ctx: &egui::Context) {
        self.approved = false;
        self.automatic = false;
        self.issue = None;
        self.clip = None;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.selection = Some(rx);
        if std::thread::Builder::new()
            .name("backup-voice".into())
            .spawn(move || {
                let selected = rfd::FileDialog::new()
                    .add_filter("PCM WAV", &["wav"])
                    .pick_file();
                let _ = tx.send(selected.as_deref().map(Clip::read).transpose());
                ctx.request_repaint();
            })
            .is_err()
        {
            self.selection = None;
            self.issue = Some("无法启动文件读取任务");
        }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.selection {
            match rx.try_recv() {
                Ok(Ok(clip)) => self.clip = clip,
                Ok(Err(message)) => self.issue = Some(message),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.issue = Some("读取已中断，请重新选择录音"),
            }
            self.selection = None;
        }
    }
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        status: Option<Status>,
        role: Option<(u64, u64)>,
        enabled: bool,
    ) -> Option<Edit> {
        let (Some(id), Some(s)) = (session, status) else {
            *self = Self::default();
            return None;
        };
        if self
            .scope
            .as_ref()
            .is_none_or(|(prev, n)| prev != id || *n != s.revision)
        {
            let keep_open = self.open && self.scope.as_ref().is_some_and(|(prev, _)| prev == id);
            *self = Self {
                open: keep_open,
                scope: Some((id.into(), s.revision)),
                ..Default::default()
            };
        }
        self.poll();
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "备用录音");
            if s.samples != 0 {
                let mode = if s.automatic {
                    "合成故障自动播一次"
                } else {
                    "仅手动"
                };
                ui.label(format!(
                    "已预载 {:.2} 秒 · {mode}",
                    s.samples as f64 / 48000.
                ));
            } else if let Some(last) = s.last {
                let reason = match last.reason {
                    Reason::Synthesis => "合成失败，已启用备用录音",
                    Reason::Operator => "已手动启用备用录音",
                };
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{reason} · 第 {} 轮", last.generation),
                );
            }
        });
        if !self.open {
            return None;
        }
        let ready = enabled && role.is_some() && !s.busy;
        let (gate, host) = role.unwrap_or_default();
        ui.push_id(("backup-voice", id, s.revision), |ui| {
            let action = ui
                .group(|ui| {
                    ui.weak("仅本场使用一次，经角色音轨播出。不会朗读失败的原句。");
                    if !ready {
                        ui.weak("请等待当前互动结束并确认已交还角色、退出备用画面。");
                    }
                    if s.samples == 0 {
                        self.load(ui, ready)
                    } else {
                        ui.weak("请核对预载内容。若不确定是哪段录音，请先撤下并重新选择。");
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(ready, egui::Button::new("播出备用录音"))
                                .clicked()
                            {
                                return Some(Action::Play);
                            }
                            if ui
                                .add_enabled(enabled, egui::Button::new("撤下备用录音"))
                                .clicked()
                            {
                                return Some(Action::Clear);
                            }
                            None
                        })
                        .inner
                    }
                })
                .inner;
            action.map(|action| Edit {
                expected: s.revision,
                generation: s.generation,
                gate,
                host,
                action,
            })
        })
        .inner
    }
    fn load(&mut self, ui: &mut egui::Ui, ready: bool) -> Option<Action> {
        ui.weak("选择已试听的 16 位 PCM WAV，单声道或双声道，0.25–15 秒。本窗口不会自动播放。");
        if self.selection.is_some() {
            ui.spinner();
            return None;
        }
        if ui.button("选择备用 WAV…").clicked() {
            self.choose(ui.ctx());
            return None;
        }
        if let Some(issue) = self.issue {
            ui.colored_label(ui.visuals().warn_fg_color, issue);
        }
        let clip = self.clip.as_ref()?;
        clip.draw(ui);
        ui.checkbox(
            &mut self.automatic,
            "本机提问或插播首次合成失败时自动播一次",
        );
        ui.weak("节目单合成失败时请手动播出。观众选答、已开始播出的回答和模型故障不会自动触发。");
        ui.checkbox(&mut self.approved, "我已试听并确认这段录音可以公开播出");
        if ui
            .add_enabled(ready && self.approved, egui::Button::new("确认预载录音"))
            .clicked()
        {
            self.approved = false;
            return Some(Action::Arm {
                approved: true,
                automatic: self.automatic,
                pcm: clip.data.clone(),
            });
        }
        if ui.small_button("放弃所选录音").clicked() {
            self.clip = None;
            self.approved = false;
            self.automatic = false;
        }
        None
    }
}
