use super::*;
use orange_program::video::{Encoder, Profile, Rate, Resolution};

#[derive(Default)]
pub(super) struct Panel {
    pub profile: Profile,
    choices: Vec<Encoder>,
    loading: Option<mpsc::Receiver<Option<Vec<Encoder>>>>,
    error: Option<String>,
}
impl Panel {
    fn refresh(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        self.error = None;
        std::thread::spawn(move || {
            let list = std::env::current_exe().ok().and_then(|app| {
                let out = Command::new(app.with_file_name("orange-media-worker.exe"))
                    .arg("--encoders")
                    .creation_flags(0x08000000)
                    .stdin(Stdio::null())
                    .output()
                    .ok()?;
                if !out.status.success() {
                    return None;
                }
                serde_json::from_slice(&out.stdout).ok()
            });
            let _ = tx.send(list);
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, store: &RoomStore, room: i64) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Some(list)) => {
                    if list.is_empty() {
                        self.error = Some(
                            "没有枚举到可选的同步 H.264 编码器，请使用系统默认并执行检查。".into(),
                        );
                    }
                    self.choices = list;
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => {
                    self.loading = None;
                    self.error = Some("无法读取编码器，请检查媒体进程。".into());
                }
            }
        }
        let before = self.profile.clone();
        ui.horizontal_wrapped(|ui| {
            ui.strong("视频输出");
            ui.label(self.profile.description());
        });
        ui.collapsing("分辨率、帧率与编码器",|ui|{
            ui.horizontal_wrapped(|ui|{
                ui.label("分辨率");
                for res in Resolution::ALL {
                    let (w,h)=res.size(Canvas::Landscape);
                    ui.selectable_value(&mut self.profile.resolution,res,format!("{w} × {h}"));
                }
                ui.weak("竖屏自动交换宽高");
            });
            ui.horizontal_wrapped(|ui|{
                ui.label("帧率");
                for rate in [Rate::Fps25,Rate::Fps30] {
                    ui.selectable_value(&mut self.profile.rate,rate,format!("{} fps",rate.fps()));
                }
                ui.label("视频目标码率");
                ui.add(egui::DragValue::new(&mut self.profile.bitrate_kbps)
                    .range(Profile::MIN_KBPS..=Profile::MAX_KBPS).speed(20).suffix(" kbps"));
            });
            ui.horizontal_wrapped(|ui|{
                ui.label("H.264 编码器");
                let selected=self.profile.encoder.as_ref().map_or("Windows 系统默认",|id|{
                    self.choices.iter().find(|e|e.id==*id).map_or("已指定本机编码器，请刷新列表",|e|e.name.as_str())
                });
                egui::ComboBox::from_id_salt("video-encoder").selected_text(selected).show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.profile.encoder,None,"Windows 系统默认");
                    for e in &self.choices {
                        ui.selectable_value(&mut self.profile.encoder,Some(e.id.clone()),&e.name);
                    }
                });
                if ui.add_enabled(self.loading.is_none(),egui::Button::new("读取编码器")).clicked(){
                    self.refresh(ui.ctx().clone());
                }
                if ui.button("恢复默认规格").clicked(){self.profile=Profile::default();}
            });
            ui.weak("本机房间记住此设置。横竖屏和录像共用规格，开播后锁定。编码器列表来自 Windows，实际可用性以开播前试编码为准。");
        });
        if self.profile != before {
            self.error = store
                .save_video(room, &self.profile)
                .err()
                .map(|e| format!("本机输出设置未保存，{e}"));
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }
}
