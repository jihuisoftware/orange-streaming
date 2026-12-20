use eframe::egui;
use orange_program::calibration::{Report, Span};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
};

type Result = std::result::Result<Report, &'static str>;
struct Job {
    progress: Arc<AtomicU8>,
    receiver: mpsc::Receiver<Result>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.store(255, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(crate) struct Panel {
    job: Option<Job>,
    selected: Option<PathBuf>,
    report: Option<Result>,
    manual: bool,
    full: bool,
    minute: Option<u64>,
}
impl Panel {
    fn start(&mut self, ctx: &egui::Context, path: PathBuf, manual: bool) {
        let (tx, receiver) = mpsc::channel();
        let progress = Arc::new(AtomicU8::new(0));
        self.job = Some(Job {
            progress: progress.clone(),
            receiver,
        });
        self.selected = Some(path.clone());
        self.manual = manual;
        self.report = None;
        self.minute = None;
        let span = if self.full { Span::Full } else { Span::Quick };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = orange_capture::player::measure_sync_span(&path, span, |percent| {
                if progress.load(Ordering::Relaxed) == 255 {
                    return false;
                }
                progress.fetch_max(percent, Ordering::Relaxed);
                true
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    #[cfg(windows)]
    pub fn control(&mut self, ui: &mut egui::Ui, path: &str) {
        if ui
            .add_enabled(self.job.is_none(), egui::Button::new("检测音画同步"))
            .clicked()
        {
            self.start(ui.ctx(), PathBuf::from(path), false);
        }
    }
    #[cfg(any(windows, test))]
    pub fn detail(&mut self, ui: &mut egui::Ui, path: &str) {
        if !self.manual && self.selected.as_deref() == Some(std::path::Path::new(path)) {
            self.show(ui);
        }
    }
    pub fn tools(&mut self, ui: &mut egui::Ui) {
        if let Some(job) = &self.job {
            match job.receiver.try_recv() {
                Ok(result) => {
                    self.report = Some(result);
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.report = Some(Err("检测线程已退出"));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(150));
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new("检测测试信号 MP4…"))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("MP4", &["mp4"])
                    .pick_file()
            {
                self.start(ui.ctx(), path, true);
            }
            ui.add_enabled(
                self.job.is_none(),
                egui::Checkbox::new(&mut self.full, "检测完整文件（最多 24 小时）"),
            );
            ui.weak(if self.full {
                "逐帧解码单个 MP4，耗时与文件长度有关，可中途取消。"
            } else {
                "默认快检前 120 秒。仅适用于本软件的全屏测试色条和同步提示音。"
            });
            if let Some(job) = &self.job {
                let value = job.progress.load(Ordering::Relaxed);
                if value == 255 {
                    ui.label("正在取消…");
                } else {
                    ui.add(
                        egui::ProgressBar::new(f32::from(value) / 100.)
                            .desired_width(120.)
                            .show_percentage(),
                    );
                    if ui.button("取消检测").clicked() {
                        job.progress.store(255, Ordering::Relaxed);
                    }
                }
            }
        });
        if self.manual
            && let Some(path) = &self.selected
        {
            ui.label(format!("检测文件 · {}", path.display()));
            self.show(ui);
        }
    }
    fn show(&mut self, ui: &mut egui::Ui) {
        let Some(result) = &self.report else { return };
        ui.group(|ui|{
            let report=match result{
                Ok(r)=>r,
                Err(e)=>{ui.colored_label(ui.visuals().warn_fg_color,*e);return;}
            };
            let value=report.median_ms;
            let direction=if value.abs()<4.{format!("中位偏差 {value:+.1} ms")}
            else if value>0.{format!("中位偏差 · 声音晚 {:.1} ms",value)}else{format!("中位偏差 · 声音早 {:.1} ms",-value)};
            ui.horizontal_wrapped(|ui|{
                ui.strong(direction);
                ui.label(format!("绝对偏差 P95 {:.1} ms · 配对 {} 次 · 分析 {:.1} 秒{}",report.abs_p95_ms,report.pairs.len(),report.duration_ms as f64/1000.,if report.truncated{"（只检查片头）"}else{""}));
                if ui.button("复制检测数据").clicked() && let Ok(data)=serde_json::to_string_pretty(report){
                    ui.ctx().copy_text(data);
                }
            });
            if report.minutes.len()>2{
                ui.horizontal_wrapped(|ui|{
                    ui.strong("分时偏差");
                    if self.minute.is_some() && ui.button("返回全段").clicked(){self.minute=None;}
                    ui.weak("选择一分钟查看各次闪帧。");
                });
                let row_height=ui.text_style_height(&egui::TextStyle::Body)+5.;
                egui::ScrollArea::vertical().id_salt("sync_minutes").max_height(125.).show_rows(ui,row_height,report.minutes.len(),|ui,rows|{
                    for index in rows{
                        let w=&report.minutes[index];
                        let value=|v:Option<f64>|v.map_or("—".into(),|v|format!("{v:.1}"));
                        let text=format!("{:02}:{:02}:00   配对 {}   中位 {} ms   P95 {} ms   超出 100 ms {} 次   估计缺失 {} 次",index/60,index%60,w.pairs,value(w.median_ms),value(w.abs_p95_ms),w.beyond_100ms,w.missed);
                        let colour=if w.beyond_100ms+w.missed>0{ui.visuals().warn_fg_color}else{ui.visuals().text_color()};
                        ui.selectable_value(&mut self.minute,Some(w.minute),egui::RichText::new(text).color(colour));
                    }
                });
            }
            chart(ui,report,self.minute);
            if let Some(change)=report.change_ms{
                ui.label(format!("后段与前段中位数相差 {change:+.1} ms，正值表示声音相对画面变晚。"));
            }
            if report.missing>0{ui.colored_label(ui.visuals().warn_fg_color,format!("至少 {} 次脉冲缺失或未匹配，请检查是否有停顿或被静音。",report.missing));}
            if report.abs_p95_ms>100.{ui.colored_label(ui.visuals().warn_fg_color,"本段绝对偏差 P95 超过 100 ms，请检查输出和延迟设置。");}
            ui.weak("按 1 秒周期配对，偏差需小于半秒。仅代表所选文件，不能推断实际麦克风、摄像头或平台播放延迟。");
        });
    }
}

fn chart(ui: &mut egui::Ui, report: &Report, minute: Option<u64>) {
    use egui::{Align2, FontId, Stroke, pos2, vec2};
    let from = minute.unwrap_or(0) * 60000;
    let to = if minute.is_some() {
        (from + 60000).min(report.duration_ms)
    } else {
        report.duration_ms
    };
    let left = report
        .pairs
        .partition_point(|p| p.flash_sample < (from * 48) as i64);
    let right = report
        .pairs
        .partition_point(|p| p.flash_sample < (to * 48) as i64);
    let pairs = &report.pairs[left..right];
    if pairs.is_empty() {
        ui.weak("该时段没有配对事件。");
        return;
    }
    let summary = pairs.len() > 600;
    ui.weak(if summary {
        "每分钟偏差范围及中位数 · 阴影区为 ±100 ms"
    } else {
        "每次闪帧与提示音的偏差 · 阴影区为 ±100 ms"
    });
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 128.), egui::Sense::hover());
    if rect.width() < 150. || report.pairs.is_empty() {
        return;
    }
    let graph = egui::Rect::from_min_max(rect.min + vec2(60., 12.), rect.max - vec2(10., 22.));
    let p = ui.painter_at(rect);
    let normal = ui.visuals().text_color();
    let accent = ui.visuals().selection.stroke.color;
    let warn = ui.visuals().warn_fg_color;
    let limit = pairs
        .iter()
        .map(|m| m.offset_ms.abs() as f32)
        .fold(125., f32::max)
        * 1.1;
    let y = |ms: f32| graph.center().y - ms * graph.height() / (2. * limit);
    let time = (to - from).max(1) as f32 / 1000.;
    let x = |samples: i64| {
        graph.left() + graph.width() * (samples - (from * 48) as i64) as f32 / (time * 48000.)
    };
    p.rect_filled(
        egui::Rect::from_min_max(pos2(graph.left(), y(100.)), pos2(graph.right(), y(-100.))),
        3.,
        accent.gamma_multiply(0.12),
    );
    for (v, label) in [(100., "晚 100"), (0., "0 ms"), (-100., "早 100")] {
        p.hline(
            graph.x_range(),
            y(v),
            Stroke::new(
                1_f32,
                normal.gamma_multiply(if v == 0. { 0.55 } else { 0.22 }),
            ),
        );
        p.text(
            pos2(graph.left() - 5., y(v)),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(11.),
            normal,
        );
    }
    for (at, align, label) in [
        (graph.left(), Align2::LEFT_TOP, format!("{} s", from / 1000)),
        (
            graph.right(),
            Align2::RIGHT_TOP,
            format!("{:.1} s", to as f64 / 1000.),
        ),
    ] {
        p.text(
            pos2(at, graph.bottom() + 4.),
            align,
            label,
            FontId::proportional(11.),
            normal,
        );
    }
    let point = |m: &orange_program::calibration::Measurement| {
        pos2(x(m.flash_sample), y(m.offset_ms as f32))
    };
    if summary {
        for m in &report.minutes {
            if let (Some(min), Some(max), Some(mid)) = (m.min_ms, m.max_ms, m.median_ms) {
                let centre = ((m.minute * 60000) + (m.minute * 60000 + 60000).min(to)) * 24;
                let xx = x(centre as i64);
                let colour = if m.beyond_100ms > 0 { warn } else { accent };
                p.line_segment(
                    [pos2(xx, y(min as f32)), pos2(xx, y(max as f32))],
                    Stroke::new(1.4_f32, colour),
                );
                p.circle_filled(pos2(xx, y(mid as f32)), 1.6, colour);
            }
        }
        return;
    }
    for w in pairs.windows(2) {
        if w[1].flash_sample - w[0].flash_sample <= 72000 {
            p.line_segment(
                [point(&w[0]), point(&w[1])],
                Stroke::new(1.4_f32, normal.gamma_multiply(0.6)),
            );
        }
    }
    for m in pairs {
        p.circle_filled(
            point(m),
            2.8,
            if m.offset_ms.abs() > 100. {
                warn
            } else {
                accent
            },
        );
    }
    if let Some(cursor) = response.hover_pos()
        && let Some(near) = pairs.iter().min_by(|a, b| {
            (point(a).x - cursor.x)
                .abs()
                .total_cmp(&(point(b).x - cursor.x).abs())
        })
    {
        p.circle_stroke(point(near), 5., Stroke::new(1_f32, normal));
        response.on_hover_text(format!(
            "{:.3} 秒 · 声音相对画面 {:+.1} ms",
            near.flash_sample as f64 / 48000.,
            near.offset_ms
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::calibration::Measurement;
    #[test]
    fn long_recording_can_focus_one_minute_and_keeps_the_gap_visible() {
        let mut panel = Panel {
            manual: true,
            selected: Some("session.mp4".into()),
            ..Default::default()
        };
        let r = Report {
            duration_ms: 720000,
            truncated: false,
            flashes: 720,
            tones: 660,
            missing: 60,
            median_ms: 0.,
            abs_p95_ms: 180.,
            change_ms: Some(180.),
            pairs: (1..720)
                .filter(|i| !(120..180).contains(i))
                .map(|i| Measurement {
                    flash_sample: i * 48000,
                    offset_ms: if i >= 660 { 180. } else { 0. },
                })
                .collect(),
            minutes: (0..12)
                .map(|minute| orange_program::calibration::Window {
                    minute,
                    pairs: if minute == 2 { 0 } else { 60 },
                    missed: if minute == 2 { 60 } else { 0 },
                    median_ms: Some(0.),
                    min_ms: Some(0.),
                    max_ms: Some(180.),
                    abs_p95_ms: Some(180.),
                    beyond_100ms: 2,
                })
                .collect(),
        };
        panel.report = Some(Ok(r));
        let ctx = egui::Context::default();
        let mut draw = |minute| {
            panel.minute = minute;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 1100.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| panel.tools(ui));
                },
            )
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = s.shape {
                    Some(t.galley.job.text.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
        };
        assert!(draw(None).contains("每分钟偏差范围"));
        assert!(draw(Some(2)).contains("该时段没有配对事件"));
        let late = draw(Some(11));
        assert!(late.contains("660 s") && late.contains("720.0 s") && late.contains("返回全段"));
    }
    #[test]
    fn report_is_attached_to_the_selected_recording_and_shows_outliers() {
        let mut panel = Panel {
            selected: Some("private.mp4".into()),
            report: Some(Ok(Report {
                minutes: vec![],
                duration_ms: 120000,
                truncated: true,
                flashes: 119,
                tones: 118,
                missing: 1,
                median_ms: -40.,
                abs_p95_ms: 120.,
                change_ms: Some(60.),
                pairs: (1..=118)
                    .map(|i| Measurement {
                        flash_sample: i * 48000,
                        offset_ms: if i % 5 == 0 { 120. } else { -40. },
                    })
                    .collect(),
            })),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut draw = |path| {
            ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.detail(ui, path));
            })
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = s.shape {
                    Some(t.galley.job.text.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
        };
        let visible = draw("private.mp4");
        assert!(
            visible.contains("声音早 40.0")
                && visible.contains("只检查片头")
                && visible.contains("超过 100 ms")
                && visible.contains("未匹配"),
            "{visible}"
        );
        assert!(!draw("another.mp4").contains("中位偏差"));
        let json = serde_json::to_string(panel.report.as_ref().unwrap().as_ref().unwrap()).unwrap();
        assert!(!json.contains("private"));
    }
}
