use crate::room::{Room, RoomStore};
use eframe::egui::{self, Color32, FontFamily, Pos2, Rect, RichText, Sense, Vec2};
use orange_program::{Performance, Replay};
use std::error::Error;
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(34, 39, 38);
const ACCENT: Color32 = Color32::from_rgb(201, 75, 25);

pub struct Studio {
    store: RoomStore,
    room: Room,
    status: String,
    replay: Replay,
    started: Option<Instant>,
    next_event: usize,
    pose: Performance,
}

impl Studio {
    pub fn open(cc: &eframe::CreationContext<'_>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let store = RoomStore::open()?;
        let room = store.load()?;
        let replay: Replay =
            serde_json::from_str(include_str!("../../../fixtures/rehearsal.json"))?;
        replay.validate()?;
        Ok(Self {
            store,
            room,
            replay,
            status: "草稿已载入".into(),
            started: None,
            next_event: 0,
            pose: Performance::default(),
        })
    }

    fn update_clock(&mut self) {
        let Some(started) = self.started else { return };
        let sample =
            started.elapsed().as_nanos() * u128::from(self.replay.sample_rate) / 1_000_000_000;
        while let Some(event) = self.replay.events.get(self.next_event) {
            if u128::from(event.sample) > sample {
                break;
            }
            self.pose.apply(event);
            self.next_event += 1;
        }
        if sample >= u128::from(self.replay.duration_samples) {
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.started = None;
        self.pose = Performance::default();
        self.next_event = 0;
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.update_clock();
        egui::TopBottomPanel::top("title").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Orange Streaming")
                        .size(22.0)
                        .strong()
                        .color(INK),
                );
                ui.separator();
                ui.label("排练工作台");
            });
            ui.add_space(8.0);
        });
        egui::SidePanel::right("room")
            .exact_width(280.0)
            .show(ctx, |ui| {
                ui.add_space(16.0);
                ui.heading("节目草稿");
                ui.add_space(12.0);
                ui.label("房间名称");
                let title_changed = ui.text_edit_singleline(&mut self.room.title).changed();
                ui.add_space(10.0);
                ui.label("开场词");
                let opening_changed = ui
                    .add(
                        egui::TextEdit::multiline(&mut self.room.opening)
                            .desired_width(f32::INFINITY)
                            .desired_rows(5),
                    )
                    .changed();
                if title_changed || opening_changed {
                    self.status = match self.store.save(&mut self.room) {
                        Ok(()) => "草稿已保存".into(),
                        Err(e) => format!("保存失败：{e}"),
                    };
                }
                ui.label(&self.status);
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.heading(if self.room.title.is_empty() {
                "未命名直播间"
            } else {
                &self.room.title
            });
            ui.add_space(8.0);
            let size = Vec2::new(
                ui.available_width(),
                (ui.available_height() - 70.0).max(120.0),
            );
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_duck(ui.painter_at(rect), rect, self.pose.openness());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("播放嘴型样本").color(ACCENT))
                    .clicked()
                {
                    self.stop();
                    self.started = Some(Instant::now());
                }
                if ui
                    .add_enabled(self.started.is_some(), egui::Button::new("打断"))
                    .clicked()
                {
                    self.stop();
                }
                ui.label("3 秒 · 无声动作预演");
            });
        });
        if self.started.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn install_fonts(ctx: &egui::Context) {
    let Some(root) = std::env::var_os("WINDIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(root).join("Fonts");
    for file in ["msyh.ttc", "simhei.ttf", "simsun.ttc"] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("cjk".into());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

fn paint_duck(p: egui::Painter, rect: Rect, openness: u8) {
    let scale = (rect.width() / 380.0).min(rect.height() / 260.0);
    let center = rect.center();
    let point = |x: f32, y: f32| Pos2::new(center.x + x * scale, center.y + y * scale);
    let oval = |x: f32, y: f32, w: f32, h: f32, color| {
        p.add(egui::epaint::EllipseShape::filled(
            point(x, y),
            Vec2::new(w * scale, h * scale),
            color,
        ));
    };
    p.rect_filled(rect, 8.0, Color32::from_rgb(228, 236, 224));
    oval(-6.0, 85.0, 77.0, 9.0, Color32::from_rgb(183, 200, 177));
    oval(-6.0, 43.0, 65.0, 43.0, Color32::from_rgb(246, 183, 68));
    oval(16.0, -12.0, 44.0, 47.0, Color32::from_rgb(255, 204, 92));
    oval(-23.0, 42.0, 30.0, 16.0, Color32::from_rgb(232, 156, 52));
    oval(35.0, -20.0, 4.5, 6.0, INK);
    let gap = f32::from(openness) * 0.12;
    oval(61.0, -1.0 + gap, 17.0, 5.0, Color32::from_rgb(195, 84, 45));
    oval(62.0, -7.0, 21.0, 6.0, Color32::from_rgb(237, 117, 54));
}
