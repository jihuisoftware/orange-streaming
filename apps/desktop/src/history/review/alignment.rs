//! Manual comparison of visible contact and a recorded sound. No device
//! identifiers, file names, image data or waveforms are copied to the report.
mod still;
use super::{Player, SECOND, Screen, SyncWindow, clock, egui};
use egui::{Color32, Stroke, pos2, vec2};
use orange_program::calibration::manual::{Mark, Marks, PER_MS, suggest_onset};
use std::time::SystemTime;
#[cfg(test)]
pub(super) mod tests;

const VIDEO: Color32 = Color32::from_rgb(92, 210, 241);
const AUDIO: Color32 = Color32::from_rgb(255, 187, 77);

#[derive(Default)]
pub(super) struct Panel {
    generation: Option<u64>,
    // Invalidate marks when the underlying file has changed since the last seek.
    revision: Option<(u64, SystemTime)>,
    frame: usize,
    audio: Option<usize>,
    marks: Marks,
    note: &'static str,
    focus: Option<Mark>,
    still: Option<still::Panel>,
    studio_color: bool,
}

impl Player {
    pub(super) fn alignment_ui(&mut self, ui: &mut egui::Ui, screen: &Screen, archive: bool) {
        if !archive {
            self.alignment.close_still();
        }
        if let Some(panel) = &mut self.alignment.still {
            if panel.show(ui) {
                self.alignment.close_still();
            }
            return;
        }
        let clip = screen.window.as_deref();
        if let Some(w) = clip {
            self.alignment.select(self.request.generation, screen.at, w);
        }
        let at = clip.map_or(self.request.at, |w| w.frames[self.alignment.frame].0);
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("逐帧对齐音画 · 静音");
            leave = ui.button("返回静音回放").clicked();
        });
        if leave {
            self.alignment.focus = None;
            self.change(at, true, false);
            return;
        }
        let Some(w) = clip else {
            if let Some(reason) = screen.error {
                ui.colored_label(ui.visuals().warn_fg_color, reason);
            } else {
                ui.spinner();
                ui.label("正在读取附近的画面和音频波形…");
            }
            return;
        };
        let mut seek = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(w.start > 0, egui::Button::new("前移 1 秒"))
                .clicked()
            {
                seek = Some(screen.at.saturating_sub(SECOND));
            }
            if ui
                .add_enabled(w.end < w.duration, egui::Button::new("后移 1 秒"))
                .clicked()
            {
                seek = Some((screen.at + SECOND).min(w.duration - 1));
            }
            ui.weak(format!("{} 至 {}", clock(w.start), clock(w.end)));
        });
        ui.weak("找到双手刚接触的第一帧，再点下方波形中同一次拍手的起音。");
        self.alignment.controls(ui, w);
        self.paint_image(ui, Some(w.frames[self.alignment.frame].1.clone()));
        #[cfg(windows)]
        if archive && screen.revision.is_some() {
            ui.checkbox(&mut self.alignment.studio_color, "本机节目色彩（BT.601）")
                .on_hover_text(
                    "仅用于本机生成的节目录像原帧。外部转推请保留系统默认。不会改变回放或录像。",
                );
        }
        if archive
            && let Some(revision) = screen.revision
            && ui
                .button("查看原帧并另存 PNG…")
                .on_hover_text("读取当前选中帧的原始画幅，不含回放控件和波形")
                .clicked()
        {
            self.alignment.still = Some(still::Panel::open(
                ui.ctx(),
                self.path.clone(),
                revision,
                screen.window.as_ref().unwrap().clone(),
                self.alignment.frame,
                self.alignment.studio_color,
            ));
            return;
        }
        self.alignment.measure(ui, w);
        if let Some(mark) = self.alignment.history(ui) {
            self.alignment.focus = Some(mark);
            seek = Some(mark.video_sample.midpoint(mark.audio_sample));
        }
        if let Some(at) = seek {
            self.inspect(at);
        }
    }
}

impl Panel {
    pub(super) fn close_still(&mut self) {
        self.still = None;
    }
    fn select(&mut self, generation: u64, center: u64, w: &SyncWindow) {
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        self.note = "";
        if self
            .revision
            .replace(w.revision)
            .is_some_and(|r| r != w.revision)
        {
            self.marks = Marks::default();
            self.focus = None;
            self.note = "录像已变化，已清空原文件的标记。";
        }
        let mark = self.focus.take();
        self.frame = w
            .frames
            .partition_point(|(t, _)| *t <= mark.map_or(center, |m| m.video_sample))
            .saturating_sub(1);
        self.audio = mark
            .filter(|m| {
                m.video_sample == w.frames[self.frame].0
                    && (w.start..w.end).contains(&m.audio_sample)
            })
            .map(|m| ((m.audio_sample - w.start) / PER_MS) as usize);
    }

    fn controls(&mut self, ui: &mut egui::Ui, w: &SyncWindow) {
        let before = (self.frame, self.audio);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.frame > 0, egui::Button::new("上一帧"))
                .clicked()
            {
                self.frame -= 1;
            }
            if ui
                .add_enabled(self.frame + 1 < w.frames.len(), egui::Button::new("下一帧"))
                .clicked()
            {
                self.frame += 1;
            }
            ui.label(format!(
                "画面 {} · 第 {} / {} 帧",
                clock(w.frames[self.frame].0),
                self.frame + 1,
                w.frames.len()
            ));
        });
        ui.weak("上排选择画面，下排选择声音。两条竖线分别标示视频帧与声音起点。");
        self.waveform(ui, w);
        let mut missed = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("查找附近起音")
                .on_hover_text("查找一段安静之后的明显上升沿。请人工核对是否对应同一个动作。")
                .clicked()
            {
                let near = (w.frames[self.frame].0 - w.start) / PER_MS;
                if let Some(i) = suggest_onset(&w.peaks, near as usize) {
                    self.audio = Some(i);
                } else {
                    missed = true;
                }
            }
            if let Some(i) = &mut self.audio {
                if ui.add_enabled(*i > 0, egui::Button::new("−1 ms")).clicked() {
                    *i -= 1;
                }
                if ui
                    .add_enabled(*i + 1 < w.peaks.len(), egui::Button::new("+1 ms"))
                    .clicked()
                {
                    *i += 1;
                }
                ui.label(format!("声音 {}", clock(w.start + *i as u64 * PER_MS)));
            }
        });
        if before != (self.frame, self.audio) {
            self.note = "";
        }
        if missed {
            self.note = "未找到清晰的起音，可手动点选波形。";
        }
    }

    fn waveform(&mut self, ui: &mut egui::Ui, w: &SyncWindow) {
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width().max(32.), 100.),
            egui::Sense::click_and_drag(),
        );
        let width = rect.width();
        let range = (w.end - w.start) as f32;
        let x = |t: u64| rect.left() + width * (t - w.start) as f32 / range;
        let split = rect.top() + 22.;
        if (response.clicked() || response.dragged())
            && let Some(p) = response.interact_pointer_pos()
        {
            let step = (((p.x - rect.left()) / width).clamp(0., 1.) * range) as u64;
            let time = (w.start + step).min(w.end - 1);
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            if origin.y < split {
                self.frame = w
                    .frames
                    .partition_point(|(t, _)| *t <= time)
                    .saturating_sub(1);
            } else {
                self.audio = Some(((time - w.start) / PER_MS) as usize);
            }
        }
        let paint = ui.painter_at(rect);
        paint.rect_filled(rect, 4., Color32::from_rgb(24, 32, 43));
        let line = |at: f32, top: f32, bottom: f32, color: Color32, thick: f32| {
            paint.line_segment([pos2(at, top), pos2(at, bottom)], Stroke::new(thick, color));
        };
        for (i, (t, _)) in w.frames.iter().enumerate() {
            let l = x(*t);
            let r = x(w.frames.get(i + 1).map_or(w.end, |f| f.0));
            let band = egui::Rect::from_min_max(pos2(l, rect.top() + 3.), pos2(r, split - 3.));
            paint.rect_filled(
                band.shrink2(vec2(0.5f32.min(band.width() / 4.), 0.)),
                1.,
                if i == self.frame {
                    VIDEO
                } else {
                    Color32::from_rgb(60, 93, 115)
                },
            );
        }
        for n in 1..=20 {
            let t = w.start + n * SECOND / 10;
            if t >= w.end {
                break;
            }
            line(
                x(t),
                split,
                rect.bottom(),
                Color32::from_gray(if n % 5 == 0 { 94 } else { 55 }),
                1.,
            );
        }
        let mid = (split + rect.bottom()) * 0.5;
        paint.hline(
            rect.x_range(),
            mid,
            Stroke::new(1_f32, Color32::from_gray(98)),
        );
        let peak = f32::from(*w.peaks.iter().max().unwrap_or(&0)).max(256.);
        // Preserve even a one-millisecond transient on a narrow display.
        let columns = (width.ceil() as usize).clamp(1, w.peaks.len());
        for i in 0..columns {
            let lo = i * w.peaks.len() / columns;
            let hi = (i + 1) * w.peaks.len() / columns;
            let h = f32::from(*w.peaks[lo..hi].iter().max().unwrap()) / peak * 34.;
            if h > 0. {
                line(
                    x(w.start + lo as u64 * PER_MS),
                    mid - h,
                    mid + h,
                    Color32::from_rgb(144, 176, 190),
                    1.,
                );
            }
        }
        let v = x(w.frames[self.frame].0);
        line(v, rect.top(), rect.bottom(), VIDEO, 1.5);
        if let Some(i) = self.audio {
            let a = x(w.start + i as u64 * PER_MS);
            line(a, split, rect.bottom(), AUDIO, 2.);
            paint.circle_filled(pos2(a, split + 4.), 3.5, AUDIO);
        }
    }

    fn mark(&self, w: &SyncWindow) -> Option<Mark> {
        Some(Mark {
            video_sample: w.frames[self.frame].0,
            audio_sample: w.start + self.audio? as u64 * PER_MS,
        })
    }

    fn measure(&mut self, ui: &mut egui::Ui, w: &SyncWindow) {
        if let Some(m) = self.mark(w) {
            let lag = m.offset_ms();
            ui.horizontal_wrapped(|ui| {
                ui.strong(direction(lag));
                if ui
                    .add_enabled(
                        w.peaks.iter().any(|&p| p > 0),
                        egui::Button::new("记录这组标记"),
                    )
                    .clicked()
                {
                    self.note = match self.marks.insert(m) {
                        Ok(()) => "已记录。重复标记同一画面帧会更新它的声音位置。",
                        Err(e) => e,
                    };
                }
            });
            if lag.abs() > 1000. {
                ui.label("偏差超过一秒，请先核对此处的动作和声音是否配对。");
            } else if lag >= 1. {
                ui.label("可尝试增加采集图层的画面延迟，或减小音轨的已有延迟。");
            } else if lag <= -1. {
                ui.label("可尝试增加麦克风或系统声延迟，或减小画面的已有延迟。");
            }
        }
        if !self.note.is_empty() {
            ui.label(self.note);
        }
        if w.peaks.iter().all(|&p| p == 0) {
            ui.label("这一段没有可辨认的音频，请换个时间点。");
        }
        ui.weak("仅测量本文件，不修改节目设置。可在不同位置重复测量。关闭回放后标记清空。");
    }

    fn history(&mut self, ui: &mut egui::Ui) -> Option<Mark> {
        let summary = self.marks.summary()?;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} 组 · 中位{}",
                summary.marks.len(),
                direction(summary.median_ms)
            ));
            if ui.button("复制对齐报告").clicked()
                && let Ok(data) = serde_json::to_string_pretty(&summary)
            {
                ui.ctx().copy_text(data);
                self.note = "已复制手动标记和偏差统计，未包含路径、图像或波形。";
            }
        });
        ui.label(format!(
            "绝对偏差 P95 {:.1} ms · 超过 100 ms 的有 {} 组",
            summary.abs_p95_ms, summary.beyond_100ms
        ));
        if let Some(change) = summary.change_ms {
            ui.label(format!("后段相对前段的声音偏差变化 {change:+.1} ms"));
        }
        let (mut jump, mut remove) = (None, None);
        egui::ScrollArea::vertical()
            .id_salt("sync-marks")
            .max_height(120.)
            .show(ui, |ui| {
                for &m in summary.marks {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(clock(m.video_sample)).clicked() {
                            jump = Some(m);
                        }
                        ui.label(format!(
                            "声音 {} · {}",
                            clock(m.audio_sample),
                            direction(m.offset_ms())
                        ));
                        if ui.small_button("移除").clicked() {
                            remove = Some(m.video_sample);
                        }
                    });
                }
            });
        if let Some(sample) = remove {
            self.marks.remove(sample);
            self.note = "";
        }
        jump
    }
}

fn direction(ms: f64) -> String {
    if ms.abs() < 0.05 {
        "标记偏差小于 0.1 ms".into()
    } else {
        format!(
            "声音{} {:.1} ms",
            if ms > 0. { "晚" } else { "早" },
            ms.abs()
        )
    }
}
