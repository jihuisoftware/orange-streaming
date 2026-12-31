//! A programme picture is a low-rate, session-bound encoding input snapshot.
//! Drop it on a canvas change, a pending standby or a stale worker poll.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod still;
use crate::relay::scenes::Editor;
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui;
use orange_program::{canvas::Canvas, monitor_feed::Tap};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn valid_sample(snapshot: &Value, canvas: Canvas, now: u64) -> Option<u64> {
    let picture = &snapshot["preview"];
    let sample = picture["sample_48k"].as_u64()?;
    let age = now.checked_sub(picture["captured_ms"].as_u64()?)?;
    if age >= orange_program::team::PREVIEW_FRESH_MS
        || picture["canvas"].as_str() != Some(canvas.key())
        || !super::curtain::accepts_picture(&snapshot["scene"], sample)
        || snapshot["standby"]["pending"] == true
        || snapshot["scene"]["media_cue"]["last"]["sample_48k"]
            .as_u64()
            .is_some_and(|at| sample < at)
        || snapshot["scene"]["layer_mix"]["last"]["sample_48k"]
            .as_u64()
            .is_some_and(|at| sample < at)
        || ["standby", "scene"].iter().any(|key| {
            snapshot[*key]["sample_48k"]
                .as_u64()
                .is_some_and(|at| sample < at)
        })
    {
        return None;
    }
    Some(sample)
}
pub(crate) fn image(snapshot: &Value, canvas: Canvas) -> Option<image::RgbaImage> {
    decode(&snapshot["preview"], canvas)
}

fn decode(picture: &Value, canvas: Canvas) -> Option<image::RgbaImage> {
    let text = picture["jpeg"].as_str()?;
    if text.len() > 65536 {
        return None;
    }
    let bytes = STANDARD.decode(text).ok()?;
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg);
    let expected = match canvas {
        Canvas::Landscape => (320, 180),
        Canvas::Portrait => (180, 320),
    };
    if reader.into_dimensions().ok()? != expected {
        return None;
    }
    Some(
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
            .ok()?
            .into_rgba8(),
    )
}
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
#[derive(Default)]
pub(crate) struct Comparison {
    selected: Option<(String, Canvas, Tap)>,
    texture: Option<(u64, egui::TextureHandle)>,
}
impl Comparison {
    pub(crate) fn request(&self) -> Option<Tap> {
        self.selected.as_ref().map(|s| s.2)
    }
    pub(crate) fn choose(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        canvas: Canvas,
        tap: Option<Tap>,
        listening: bool,
    ) {
        let (Some(session), Some(tap @ Tap::Recording { .. })) = (session, tap) else {
            *self = Self::default();
            return;
        };
        if self
            .selected
            .as_ref()
            .is_some_and(|(id, c, t)| id != session || *c != canvas || *t != tap)
            || listening
        {
            *self = Self::default();
        }
        let mut enabled = self.selected.is_some();
        if ui
            .add_enabled(
                !listening,
                egui::Checkbox::new(&mut enabled, "对比推流和净版录像"),
            )
            .on_disabled_hover_text("请先关闭节目监听，再对比同一时刻的两幅画面。")
            .on_hover_text("净版可能露出被上层图文遮住的内容。仅在本机显示。")
            .changed()
        {
            self.selected = enabled.then(|| (session.into(), canvas, tap));
            self.texture = None;
        }
        if enabled {
            ui.weak("左侧为推流，右侧为净版录像。两幅画面取自同一节目时刻。");
        }
    }
    /// Never combine mismatched samples or reuse a private texture after
    /// the recording, orientation, playback route or session changes.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        sample: u64,
        public: &egui::TextureHandle,
        private: &Value,
    ) -> bool {
        let Some((_, canvas, tap)) = self.selected.as_ref() else {
            return false;
        };
        let valid = private["sample_48k"] == sample
            && private["canvas"] == canvas.key()
            && serde_json::from_value::<Tap>(private["tap"].clone()).ok() == Some(*tap)
            && private["captured_ms"]
                .as_u64()
                .and_then(|v| now().checked_sub(v))
                .is_some_and(|age| age < orange_program::team::PREVIEW_FRESH_MS);
        if !valid {
            self.texture = None;
        } else if self.texture.as_ref().is_none_or(|(at, _)| *at != sample) {
            self.texture = decode(private, *canvas).map(|pixels| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
                (
                    sample,
                    ui.ctx().load_texture(
                        "clean-recording-monitor",
                        image,
                        egui::TextureOptions::LINEAR,
                    ),
                )
            });
        }
        if let Some((_, clean)) = &self.texture {
            let size = public.size_vec2();
            let width = (ui.available_width() - ui.spacing().item_spacing.x).max(1.) / 2.;
            let scale = (width / size.x).min(220. / size.y).min(1.25);
            ui.horizontal(|ui| {
                ui.image((public.id(), size * scale));
                ui.image((clean.id(), size * scale));
            });
        } else {
            ui.weak("等待同一时刻的两幅画面…");
        }
        true
    }
}

#[derive(Default)]
pub(super) struct View {
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) still: still::Panel,
    compare: Comparison,
    clocked_tap: Option<Tap>,
    canvas: Canvas,
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) player: crate::listening::studio::Player,
    frame: Option<(Canvas, u64, egui::TextureHandle)>,
}
impl View {
    #[cfg(all(test, any(windows, target_os = "macos")))]
    pub(super) fn paired_sample(&self) -> Option<u64> {
        let (_, at, public) = self.frame.as_ref()?;
        let (stamp, private) = self.compare.texture.as_ref()?;
        (at == stamp
            && self.compare.request().is_some()
            && public.id() != private.id()
            && public.size() == private.size())
        .then_some(*stamp)
    }

    pub(super) fn mask_picture(&self, s: &Value) -> Option<(Canvas, egui::TextureId)> {
        let (canvas, sample, texture) = self.frame.as_ref()?;
        (self.clocked_tap.is_none() && valid_sample(s, *canvas, now()) == Some(*sample))
            .then(|| (*canvas, texture.id()))
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        run: &super::worker::Run,
        editor: &Editor,
        available: [bool; 2],
    ) {
        if !available[self.canvas as usize] {
            self.canvas = if available[0] {
                Canvas::Landscape
            } else {
                Canvas::Portrait
            };
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong("节目监看");
            for (index, c) in [Canvas::Landscape, Canvas::Portrait]
                .into_iter()
                .enumerate()
            {
                if available[index] {
                    ui.selectable_value(&mut self.canvas, c, c.label());
                }
            }
            ui.weak("媒体进程返回的编码前画面");
        });
        #[cfg(any(windows, target_os = "macos"))]
        let clocked = self.player.show(ui, run, s, self.canvas);
        #[cfg(not(any(windows, target_os = "macos")))]
        let clocked: Option<(u64, std::sync::Arc<egui::ColorImage>)> = None;
        #[cfg(any(windows, target_os = "macos"))]
        let playback = self.player.active().then(|| self.player.tap());
        #[cfg(not(any(windows, target_os = "macos")))]
        let playback: Option<Tap> = None;
        if playback != self.clocked_tap {
            self.frame = None;
            self.clocked_tap = playback;
        }
        let private = (s["compare_canvas"] == self.canvas.key() && s["recording"]["clean"] == true)
            .then(|| Tap::recording(&s["recording"], self.canvas))
            .flatten();
        self.compare.choose(
            ui,
            s["session_id"].as_str(),
            self.canvas,
            private,
            playback.is_some(),
        );
        run.preview_pair(
            playback.is_none().then_some(self.canvas),
            self.compare.request(),
        );
        let sample = if let Some(tap) = playback {
            ui.weak(format!("画面跟随{}的本机播放时钟", tap.label()));
            clocked.as_ref().map(|(at, _)| *at)
        } else {
            valid_sample(s, self.canvas, now())
        };
        if self
            .frame
            .as_ref()
            .is_none_or(|(canvas, at, _)| *canvas != self.canvas || Some(*at) != sample)
        {
            self.frame = sample.and_then(|at| {
                let frame = if let Some((_, img)) = clocked {
                    (*img).clone()
                } else {
                    let pixels = image(s, self.canvas)?;
                    let size = [pixels.width() as usize, pixels.height() as usize];
                    egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw())
                };
                let texture = ui.ctx().load_texture(
                    "independent-programme",
                    frame,
                    egui::TextureOptions::LINEAR,
                );
                Some((self.canvas, at, texture))
            });
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let gate = &s["standby"];
            let id = s["session_id"].as_str().unwrap_or_default();
            let current = (s["source"] == "publishing"
                && gate["active"] == false
                && gate["pending"] == false
                && gate["fallback"] == false
                && run.listener(id).is_some())
            .then(|| gate["revision"].as_u64())
            .flatten();
            let canvases = serde_json::from_value::<Vec<Canvas>>(s["still_canvases"].clone())
                .unwrap_or_default();
            self.still
                .show(ui, id, &canvases, current, &s["scene"], || run.listener(id));
        }
        crate::relay::scenes::on_air_health(ui, &s["scene"]);
        let issues = s["scene"]["capture_issues"].as_object();
        let instances = s["scene"]["capture_instances"].as_object();
        let shared = instances
            .into_iter()
            .flat_map(|m| m.iter())
            .filter(|(id, _)| !issues.is_some_and(|m| m.contains_key(*id)))
            .filter_map(|(_, v)| v.as_u64())
            .filter(|id| editor.uses_capture(*id))
            .collect::<std::collections::HashSet<_>>()
            .len();
        ui.vertical(|ui| {
            if let Some((_, at, tex)) = &self.frame {
                if !self.compare.show(ui, *at, tex, &s["recording_preview"]) {
                    let size = tex.size_vec2();
                    let scale = (ui.available_width() / size.x).min(205. / size.y).min(1.25);
                    ui.vertical_centered(|ui| {
                        ui.image((tex.id(), size * scale));
                    });
                }
            } else {
                ui.label("等待新的节目画面…");
            }
            ui.vertical(|ui| {
                if let Some((_, at, _)) = &self.frame {
                    ui.label(format!("节目时间 {:.2} 秒", *at as f64 / 48000.));
                }
                if shared > 0 {
                    ui.colored_label(
                        egui::Color32::from_rgb(136, 227, 193),
                        format!("{shared} 个画面来源与预览共用采集"),
                    );
                }
                for (key, title) in [("microphone", "麦克风"), ("system", "系统声音")] {
                    let track = &s["mix"][key];
                    if let Some(state) = track["state"].as_str() {
                        let same = track["instance"]
                            .as_u64()
                            .is_some_and(|i| editor.uses_audio(i));
                        let link = if same { " · 与预览共享" } else { "" };
                        let reconnects = track["reconnects"].as_u64().unwrap_or(0);
                        let breaks = track["signal_breaks"].as_u64().unwrap_or_default();
                        ui.label(format!(
                            "{title} · {state}{link} · 重连 {reconnects} · 信号中断 {breaks}"
                        ));
                    }
                }
                if let Some(problems) = issues {
                    for (id, error) in problems {
                        if let Some(reason) = error.as_str() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                format!("播出图层 #{id} · {reason}"),
                            );
                        }
                    }
                }
                if s["standby"]["active"] == true {
                    ui.strong("静音备用画面");
                }
                ui.weak("观众实际收到的画面请在平台核对。");
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn monitor_routes_discard_old_private_textures_when_the_recording_or_session_changes() {
        let ctx = egui::Context::default();
        let tap = Tap::Recording { run: 3, epoch: 1 };
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode(
                &vec![42; 320 * 180 * 3],
                320,
                180,
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        let public = ctx.load_texture(
            "public",
            egui::ColorImage::filled([320, 180], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        for change in 0..9 {
            let mut compare = Comparison {
                selected: Some(("session".into(), Canvas::Landscape, tap)),
                texture: None,
            };
            let mut frame = json!({"canvas":"landscape","sample_48k":1920,"captured_ms":now(),"tap":tap,"jpeg":STANDARD.encode(&jpeg)});
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(compare.show(ui, 1920, &public, &frame));
                    assert!(compare.texture.is_some());
                    let mut session = "session";
                    let mut active = Some(tap);
                    let mut playback = false;
                    match change {
                        0 => frame["sample_48k"] = 0.into(),
                        1 => frame["captured_ms"] = 0.into(),
                        2 => frame["canvas"] = "portrait".into(),
                        3 => frame["tap"]["epoch"] = 2.into(),
                        4 => frame["tap"]["run"] = 4.into(),
                        5 => active = None,
                        6 => active = Some(Tap::Recording { run: 3, epoch: 3 }),
                        7 => session = "new",
                        _ => playback = true,
                    }
                    compare.choose(ui, Some(session), Canvas::Landscape, active, playback);
                    compare.show(ui, 1920, &public, &frame);
                    assert!(compare.texture.is_none());
                });
            });
        }
    }
    #[test]
    fn discard_late_snapshots_on_cover_or_cut() {
        let mut s = json!({"preview":{"canvas":"landscape","captured_ms":100,"sample_48k":1920}});
        assert_eq!(valid_sample(&s, Canvas::Landscape, 102), Some(1920));
        assert!(valid_sample(&s, Canvas::Portrait, 102).is_none());
        assert!(valid_sample(&s, Canvas::Landscape, 99).is_none());
        assert!(valid_sample(&s, Canvas::Landscape, 3100).is_none());
        s["standby"] = json!({"pending":true});
        assert!(valid_sample(&s, Canvas::Landscape, 102).is_none());
        s["standby"] = json!({"pending":false,"sample_48k":1921});
        assert!(valid_sample(&s, Canvas::Landscape, 102).is_none());
        s["standby"] = Value::Null;
        s["scene"] = json!({"sample_48k":3840});
        assert!(valid_sample(&s, Canvas::Landscape, 102).is_none());
    }
    #[test]
    fn reject_wrong_shape_and_unbounded_thumbnail() {
        let mut buf = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut buf)
            .encode(
                &vec![127; 320 * 180 * 3],
                320,
                180,
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        let mut s = json!({"preview":{"jpeg":STANDARD.encode(buf)}});
        assert!(image(&s, Canvas::Landscape).is_some());
        assert!(image(&s, Canvas::Portrait).is_none());
        s["preview"]["jpeg"] = Value::String("a".repeat(65537));
        assert!(image(&s, Canvas::Landscape).is_none());
    }
}
