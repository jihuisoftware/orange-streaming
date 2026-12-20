use super::*;
use orange_program::video::{Profile, Rate, Resolution};

#[derive(Default)]
pub(super) struct Panel {
    pub profile: Profile,
    encoder: crate::production::encoder::Picker,
    error: Option<String>,
}
impl Panel {
    pub fn show(&mut self, ui: &mut egui::Ui, store: &RoomStore, room: i64) {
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
            self.encoder.show(ui,&mut self.profile);
            if ui.button("恢复默认规格").clicked(){self.profile=Profile::default();}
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
