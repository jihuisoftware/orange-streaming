//! Local estimates stay in the window. They never modify a launch payload.
use eframe::egui;
use orange_program::preflight::{Capacity, Report};
use serde_json::Value;

pub(crate) struct Planner {
    minutes: u32,
    upstream: u32,
    upload: u32,
}

impl Default for Planner {
    fn default() -> Self {
        Self {
            minutes: 60,
            upstream: 0,
            upload: 0,
        }
    }
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.2} GiB", bytes as f64 / (1u64 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.1} MiB", bytes as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KiB", bytes.div_ceil(1024))
    }
}

impl Planner {
    pub(crate) fn review(&mut self, ui: &mut egui::Ui, report: &Report) {
        let Some(plan) = report.capacity else { return };
        if plan.destinations == 0 && plan.recording.is_none() {
            return;
        }
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("流量与录像估算");
                ui.label("计划时长");
                ui.add(
                    egui::DragValue::new(&mut self.minutes)
                        .range(1..=1440)
                        .suffix(" 分钟"),
                );
            });
            if plan.video_kbps.is_none() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("上游音视频合计");
                    ui.add(
                        egui::DragValue::new(&mut self.upstream)
                            .range(0..=u32::MAX)
                            .speed(50.)
                            .suffix(" kbps"),
                    );
                    ui.weak("按外部编码器的设置填写，0 表示未知。");
                });
            }
            if plan.destinations > plan.loopback {
                ui.horizontal_wrapped(|ui| {
                    ui.label("可用上行");
                    ui.add(
                        egui::DragValue::new(&mut self.upload)
                            .range(0..=u32::MAX)
                            .speed(100.)
                            .suffix(" kbps"),
                    );
                    ui.weak("选填，0 表示不比较");
                });
            }
            self.estimate(ui, plan);
        });
    }

    fn estimate(&self, ui: &mut egui::Ui, plan: Capacity) {
        let Some(estimate) = plan.estimate(self.minutes, self.upstream) else {
            ui.weak("缺少上游码率，暂不估算。开始发送后可查看实际媒体速率。");
            return;
        };
        if plan.destinations > 0 {
            ui.label(format!(
                "推流 {} 路 × {} kbps，合计 {} kbps",
                plan.destinations, estimate.per_stream_kbps, estimate.total_kbps
            ));
            if plan.loopback > 0 {
                ui.weak(format!(
                    "其中 {} 路本机回环，不计入网络上行。",
                    plan.loopback
                ));
            }
            if estimate.network_kbps > 0 {
                ui.label(format!(
                    "预计网络上行 {} kbps · 本场约 {}",
                    estimate.network_kbps,
                    size(estimate.network_bytes)
                ));
                self.warn(ui, estimate.network_kbps);
            }
        } else {
            ui.label("未启用推流，不占用推流上行。");
        }
        if let Some(space) = plan.recording
            && let Some(bytes) = estimate.recording_bytes
        {
            let text = if space.keep_recent.is_some() {
                "滚动录像占用约"
            } else {
                "本场录像约"
            };
            let available = space.usable_bytes.map_or_else(
                || "未取得可用空间".to_owned(),
                |b| format!("扣除预留后可用 {}", size(b)),
            );
            ui.label(format!("{text} {} · {available}", size(bytes)));
            if let Some(shortfall) = estimate.recording_shortfall.filter(|n| *n > 0) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "按计划时长估算，录像空间还差约 {}。请换目录或调整录制设置。",
                        size(shortfall)
                    ),
                );
            }
            if space.keep_recent.is_some() {
                ui.weak("按保留段和正在写入的一段估算。等待关键帧或旧段删除失败会增加实际占用。");
            }
        }
        if plan.video_kbps.is_some() {
            ui.weak(format!(
                "按目标视频码率和 AAC {} kbps 计算，静音也包含音轨。",
                orange_program::video::AAC_KBPS
            ));
        }
        ui.weak("未进行网络测速。请为码率波动、传输协议和录像封装留出余量。");
    }

    fn warn(&self, ui: &mut egui::Ui, kbps: u64) {
        if self.upload != 0 && kbps >= u64::from(self.upload) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "媒体合计已达到或超过填写的上行 {} kbps。请检查可用带宽和推流路数。",
                    self.upload
                ),
            );
        }
    }

    pub(crate) fn live(&self, ui: &mut egui::Ui, rates: Rates) {
        if rates.enabled == 0 {
            return;
        }
        if rates.measured == 0 {
            ui.weak("推流合计 · 等待新的发送速率");
            return;
        }
        let label = if rates.enabled == rates.measured {
            "推流合计"
        } else {
            "推流小计"
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{label} {} kbps", rates.total));
            ui.label(format!("已计入 {}/{} 路", rates.measured, rates.enabled));
            if rates.local > 0 && !rates.unknown {
                ui.label(format!("扣除本机回环后 {} kbps", rates.network));
            }
        })
        .response
        .on_hover_text("仅汇总最近 3 秒有进度的已启用线路。媒体速率不含协议开销。");
        if !rates.unknown {
            self.warn(ui, rates.network);
        }
    }
}

/// The latest independent per-connection rate samples are not necessarily
/// simultaneous. Never imply that destinations without a sample are free.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Rates {
    pub enabled: usize,
    pub measured: usize,
    pub total: u64,
    pub network: u64,
    local: usize,
    unknown: bool,
}

impl Rates {
    pub fn add(&mut self, enabled: bool, rate: Option<u64>, local: Option<bool>) {
        if !enabled {
            return;
        }
        self.enabled += 1;
        let Some(rate) = rate else { return };
        self.measured += 1;
        self.total = self.total.saturating_add(rate);
        match local {
            Some(true) => self.local += 1,
            Some(false) => self.network = self.network.saturating_add(rate),
            None => self.unknown = true,
        }
    }

    pub(super) fn snapshot(s: &Value) -> Self {
        let mut rates = Self::default();
        for d in s["destinations"].as_array().into_iter().flatten() {
            rates.add(
                d["enabled"] == true,
                super::watch::connection(d).and_then(|_| d["quality"]["media_kbps"].as_u64()),
                d["loopback"].as_bool(),
            );
        }
        rates
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::preflight::Space;
    use serde_json::json;

    fn labels(mut paint: impl FnMut(&mut egui::Ui)) -> String {
        let ctx = egui::Context::default();
        let result = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440., 700.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui));
            },
        );
        result
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn combined_media_warnings_use_network_copies_and_available_space() {
        let mut report: Report = serde_json::from_value(json!({"checks":[]})).unwrap();
        let mut planner = Planner {
            minutes: 60,
            upload: 5000,
            upstream: 0,
        };
        assert!(labels(|ui| planner.review(ui, &report)).is_empty());
        report.capacity = Some(Capacity {
            destinations: 2,
            loopback: 0,
            video_kbps: Some(2500),
            recording: Some(Space {
                usable_bytes: Some(1_000_000_000),
                segment_seconds: 60,
                keep_recent: None,
            }),
        });
        let text = labels(|ui| planner.review(ui, &report));
        for expect in [
            "合计 5192 kbps",
            "上行 5000 kbps",
            "还差约 160.4 MiB",
            "AAC 96 kbps",
        ] {
            assert!(text.contains(expect), "{text}");
        }
        report.capacity.as_mut().unwrap().loopback = 1;
        planner.minutes = 10;
        let text = labels(|ui| planner.review(ui, &report));
        assert!(text.contains("网络上行 2596 kbps"));
        assert!(!text.contains("还差") && !text.contains("已达到"));
        report.capacity.as_mut().unwrap().video_kbps = None;
        let text = labels(|ui| planner.review(ui, &report));
        assert!(text.contains("缺少上游码率") && !text.contains("2596"));
        planner.upstream = 3400;
        let text = labels(|ui| planner.review(ui, &report));
        assert!(text.contains("合计 6800 kbps") && !text.contains("AAC 96"));
    }

    #[test]
    fn live_rates_ignore_stale_disabled_and_reconnecting_targets_and_report_partial_data() {
        let mut s = json!({"destinations":[]});
        let active = json!({"enabled":true,"connection":3,"state":"sending","loopback":false,
            "progress_age_ms":3000,"quality":{"media_kbps":4200}});
        let mut outputs = vec![active; 6];
        outputs[1]["loopback"] = true.into();
        outputs[2]["progress_age_ms"] = 3001.into();
        outputs[3]["enabled"] = false.into();
        outputs[4]["state"] = "retrying".into();
        outputs[5]["quality"] = json!({});
        s["destinations"] = json!(outputs);
        let rates = Rates::snapshot(&s);
        assert_eq!(
            (rates.enabled, rates.measured, rates.total, rates.network),
            (5, 2, 8400, 4200)
        );
        let mut planner = Planner {
            upload: 4500,
            ..Default::default()
        };
        let text = labels(|ui| planner.live(ui, Rates::snapshot(&s)));
        assert!(
            text.contains("推流小计 8400 kbps")
                && text.contains("2/5 路")
                && !text.contains("已达到"),
            "{text}"
        );
        planner.upload = 4200;
        assert!(labels(|ui| planner.live(ui, Rates::snapshot(&s))).contains("已达到"));
        s["destinations"][0]["loopback"] = Value::Null;
        let old = labels(|ui| planner.live(ui, Rates::snapshot(&s)));
        assert!(!old.contains("已达到") && !old.contains("扣除本机回环"));
        assert!(labels(|ui| planner.live(ui, Rates::default())).is_empty());
    }
}
