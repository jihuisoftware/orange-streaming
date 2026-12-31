//! Opt-in, paged multiview for local rooms. Only the visible page requests
//! thumbnails. Never reuse pictures or recovery confirmation across sessions.
mod health;
#[cfg(test)]
mod tests;
mod wire;
use crate::production::monitor::now;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    room_monitor::{Mode, Recording, Report, Source, State},
};
use orange_sessions::RunningRoom;
use std::{
    collections::BTreeMap,
    sync::mpsc,
    time::{Duration, Instant},
};
use wire::{Change, Probe, Sample};

const MAX_AGE: Duration = Duration::from_millis(orange_program::team::PREVIEW_FRESH_MS);
const PAGE: usize = 4;
#[derive(Clone, PartialEq, Eq)]
struct Key {
    room: i64,
    session: String,
}
struct Picture {
    canvas: Canvas,
    captured: u64,
    sample: u64,
    texture: egui::TextureHandle,
}
struct View {
    at: Instant,
    report: Report,
    pictures: Vec<Picture>,
}
impl View {
    fn update(old: Option<Self>, sample: Sample, ctx: &egui::Context) -> Self {
        let mut previous = old.map(|v| v.pictures).unwrap_or_default();
        let mut pictures = Vec::new();
        for image in sample.pictures {
            let texture = if let Some(i) = previous.iter().position(|p| p.canvas == image.canvas) {
                let mut last = previous.swap_remove(i);
                if last.captured != image.captured || last.sample != image.sample {
                    last.texture.set(image.pixels, egui::TextureOptions::LINEAR);
                }
                last.texture
            } else {
                ctx.load_texture("room-programme", image.pixels, egui::TextureOptions::LINEAR)
            };
            pictures.push(Picture {
                canvas: image.canvas,
                captured: image.captured,
                sample: image.sample,
                texture,
            });
        }
        Self {
            at: sample.at,
            report: sample.report,
            pictures,
        }
    }
    fn show(&self, ui: &mut egui::Ui) {
        let report = &self.report;
        let source = match report.mode {
            Mode::Scene => format!("场景 #{}", report.scene.unwrap_or_default()),
            Mode::Actor => "虚拟形象".into(),
            Mode::Signal => "测试信号".into(),
            Mode::External => "外部转推".into(),
        };
        let state = match report.source {
            Source::Publishing => "播出中",
            Source::Preparing => "准备中",
            Source::Waiting => "等待输入",
            Source::Failed => "节目源失败",
        };
        let rec = match report.recording {
            Recording::Active => "录像中",
            Recording::Paused => "录像暂停",
            Recording::Starting => "录像准备中",
            Recording::Closing => "录像收尾中",
            Recording::Failed => "录像失败",
            Recording::Off => "未录像",
        };
        let duration = if report.duration_ms > 0 {
            format!(
                " {} 分 {:02} 秒",
                report.duration_ms / 60000,
                report.duration_ms / 1000 % 60
            )
        } else {
            String::new()
        };
        let label = format!("{source} · {state} · {rec}{duration}");
        if report.source == Source::Failed || report.recording == Recording::Failed {
            ui.colored_label(ui.visuals().error_fg_color, label);
        } else {
            ui.label(label);
        }
        if let Some(g) = report.gate {
            if g.pending {
                ui.colored_label(ui.visuals().warn_fg_color, "正在切换，请等待输出确认");
            } else if g.active {
                ui.colored_label(ui.visuals().warn_fg_color, "备用画面 · 全部输出静音");
            } else if report.scene_pending {
                ui.weak("正在切场");
            }
        }
        if let Some(canvas) = report.picture_policy.and_then(|v| v.clean_only) {
            ui.weak(format!("{} · 净版录像仅在本房间中控显示", canvas.label()));
        }
        if self.pictures.is_empty() {
            ui.weak(if report.mode == Mode::External {
                "原画转推 · 请在上游核对画面"
            } else if report.picture_policy.is_none() {
                "旧版媒体进程 · 仅显示状态，可在本房间中控核对画面"
            } else if report.picture_policy.is_some_and(|v| v.mask_pending) {
                "正在应用遮挡，暂不显示画面"
            } else if report.outputs.is_empty()
                && report
                    .picture_policy
                    .is_some_and(|v| v.clean_only.is_some())
            {
                "仅录制净版 · 总览不显示画面"
            } else {
                "等待最新节目画面…"
            });
        } else {
            ui.horizontal(|ui| {
                let aspect = self
                    .pictures
                    .iter()
                    .map(|p| {
                        let v = p.texture.size_vec2();
                        v.x / v.y
                    })
                    .sum::<f32>();
                let width = (ui.available_width()
                    - ui.spacing().item_spacing.x * (self.pictures.len() - 1) as f32)
                    .max(1.);
                let height = (width / aspect).min(180.);
                for image in &self.pictures {
                    let size = image.texture.size_vec2();
                    ui.add(
                        egui::Image::from_texture((image.texture.id(), size))
                            .fit_to_exact_size(size * (height / size.y)),
                    )
                    .on_hover_text(format!(
                        "{} · 节目 {:.2} 秒",
                        image.canvas.label(),
                        image.sample as f64 / 48000.
                    ));
                }
            });
        }
        let age = self.at.elapsed().as_millis() as u64;
        if report.outputs.is_empty() {
            ui.weak("仅本地输出");
        }
        if report.mode != Mode::External
            && report.picture_policy.is_some()
            && report.alerts.is_none()
        {
            ui.weak("当前媒体进程未提供无声和画面提醒。");
        }
        for d in &report.outputs {
            let sending = d.sending(age);
            let status = health::delivery(d, age);
            let mut line = format!(
                "目标 {} · {} · {} · {status}",
                d.slot,
                d.platform.name(),
                d.canvas.map_or("原画", Canvas::label)
            );
            if sending && d.track_gap(age).is_none() {
                if let Some(fps) = d.fps {
                    line.push_str(&format!(" · {fps:.1} fps"));
                }
                if let Some(rate) = d.kbps {
                    line.push_str(&format!(" · {rate} kbps"));
                }
            }
            if d.retries > 0 || d.skipped > 0 {
                line.push_str(&format!(" · 重试 {} 次 · 漏发 {} 帧", d.retries, d.skipped));
            }
            if d.track_gap(age).is_some() || (!sending && d.state != State::Disabled) {
                ui.colored_label(ui.visuals().warn_fg_color, line);
            } else {
                ui.label(line);
            }
        }
    }
}
struct Tile {
    key: Key,
    probe: Option<Probe>,
    view: Option<View>,
    action: Option<mpsc::Receiver<wire::Result<()>>>,
    acknowledgements: health::Panel,
    confirm: Option<Change>,
    failure: Option<&'static str>,
    note: Option<&'static str>,
}
impl Tile {
    fn new(row: &RunningRoom) -> Self {
        Self {
            key: Key {
                room: row.id,
                session: row.session.clone(),
            },
            probe: None,
            view: None,
            action: None,
            acknowledgements: Default::default(),
            confirm: None,
            failure: None,
            note: None,
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.action {
            match rx.try_recv() {
                Ok(result) => self.note = result.err(),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.note = Some("未收到操作确认，请打开直播中控核对。"),
            }
            self.action = None;
        }
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::open(self.key.clone(), ctx.clone()));
        if let Some(sample) = probe.poll() {
            match sample {
                Ok(data)
                    if data.report.matches(self.key.room, &self.key.session)
                        && data.at.elapsed() < MAX_AGE =>
                {
                    self.failure = None;
                    self.view = Some(View::update(self.view.take(), data, ctx));
                }
                other => {
                    self.failure = Some(other.err().unwrap_or("监看状态已过期"));
                    self.view = None;
                }
            }
        }
        if let Some(view) = &mut self.view {
            let clock = now();
            view.pictures.retain(|p| {
                clock
                    .checked_sub(p.captured)
                    .is_some_and(|ms| ms < orange_program::team::PREVIEW_FRESH_MS)
            });
            if view.at.elapsed() >= MAX_AGE {
                self.view = None;
                self.failure = Some("监看状态已过期，请检查中控。");
            }
        }
        let allowed = self
            .view
            .as_ref()
            .and_then(|v| Change::from_report(&v.report));
        if self.confirm != allowed {
            self.confirm = None;
        }
    }
    fn change(&mut self, change: Change, ctx: &egui::Context) {
        if self.action.is_some()
            || !self.view.as_ref().is_some_and(|v| {
                v.at.elapsed() < MAX_AGE && Change::from_report(&v.report) == Some(change)
            })
            || !change.cover && self.confirm != Some(change)
        {
            return;
        }
        self.confirm = None;
        // Discard every outstanding pre-cover reply and texture immediately.
        self.probe = None;
        self.acknowledgements = Default::default();
        self.view = None;
        self.failure = None;
        self.note = None;
        self.action = Some(change.submit(self.key.clone(), ctx.clone()));
    }
    fn show(&mut self, ui: &mut egui::Ui, name: &str, plan: Option<&str>) -> bool {
        let mut open = false;
        let key = egui::Id::new((self.key.room, &self.key.session));
        ui.push_id(key, |ui| {
            ui.group(|ui| {
                ui.set_min_width((ui.available_width() - 2.).max(0.));
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("#{} · {name}", self.key.room));
                    open = ui.button("进入中控").clicked();
                });
                if let Some(view) = &self.view {
                    view.show(ui);
                    self.acknowledgements.show(ui, &self.key, view);
                    if let Some(plan) = plan
                        && !view.report.gate.is_some_and(|g| g.active || g.pending)
                    {
                        ui.weak(plan);
                    }
                    if let Some(change) = Change::from_report(&view.report) {
                        if change.cover {
                            if ui
                                .button("紧急遮挡")
                                .on_hover_text("立即切到本房间的备用画面并静音全部输出")
                                .clicked()
                            {
                                self.change(change, ui.ctx());
                            }
                        } else if self.confirm == Some(change) {
                            ui.label(format!("恢复「{name}」当前节目并按混音设置输出声音？"));
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("确认恢复画面和声音").clicked() {
                                    self.change(change, ui.ctx());
                                }
                                if ui.button("取消恢复").clicked()
                                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                                {
                                    self.confirm = None;
                                }
                            });
                        } else if ui.button("恢复节目…").clicked() {
                            self.confirm = Some(change);
                        }
                    } else if view.report.gate.is_some_and(|g| g.blocked || g.fallback) {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "请进入中控检查来源和备用状态。",
                        );
                    }
                } else if let Some(e) = self.failure {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                } else if self.action.is_some() {
                    ui.label("等待画面和静音状态确认…");
                } else {
                    ui.label("正在接入本机监看…");
                }
                if let Some(e) = self.note {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            });
        });
        open
    }
}

#[derive(Default)]
pub(crate) struct Wall {
    enabled: bool,
    page: usize,
    tiles: BTreeMap<i64, Tile>,
}
impl Wall {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        rooms: &[(i64, String)],
        live: &[RunningRoom],
        fresh: bool,
    ) -> Option<i64> {
        ui.checkbox(&mut self.enabled, "开启多房间监看")
            .on_hover_text("只在总览中读取本机节目画面，不播放声音。");
        if !self.enabled || !fresh {
            self.tiles.clear();
            self.page = 0;
            return None;
        }
        let active = live
            .iter()
            .filter_map(|r| {
                let (_, name) = rooms.iter().find(|(id, _)| *id == r.id)?;
                (!r.stale).then_some((r, name.as_str()))
            })
            .collect::<Vec<_>>();
        if active.is_empty() {
            self.tiles.clear();
            self.page = 0;
            ui.weak("暂无可监看的本机直播。");
            return None;
        }
        ui.weak("仅显示本机编码前的节目画面。请在平台观看端核验实际播出。");
        let pages = active.len().div_ceil(PAGE);
        self.page = self.page.min(pages - 1);
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("上一组"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("第 {} / {pages} 组", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("下一组"))
                    .clicked()
                {
                    self.page += 1;
                }
            });
        }
        let visible = &active[self.page * PAGE..((self.page + 1) * PAGE).min(active.len())];
        self.tiles.retain(|id, tile| {
            visible
                .iter()
                .any(|(r, _)| r.id == *id && r.session == tile.key.session)
        });
        for (r, _) in visible {
            self.tiles
                .entry(r.id)
                .or_insert_with(|| Tile::new(r))
                .tick(ui.ctx());
        }
        health::summary(ui, self.tiles.values());
        let mut open = None;
        let columns = if ui.available_width() >= 840. && visible.len() > 1 {
            2
        } else {
            1
        };
        for row in visible.chunks(columns) {
            ui.columns(columns, |uis| {
                for ((r, name), cell) in row.iter().zip(uis) {
                    let tile = self.tiles.get_mut(&r.id).expect("visible tile");
                    if tile.show(cell, name, r.scene_plan.as_deref()) {
                        open = Some(r.id);
                    }
                }
            });
            ui.add_space(6.);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(150));
        ui.separator();
        open
    }
}
