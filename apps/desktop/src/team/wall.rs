//! Team multiview. The roster belongs to a single authenticated membership.
//! A show can restart on a different node with the same numeric schedule ID.
mod feed;
#[cfg(test)]
mod tests;
use super::{
    Failure,
    console::media_return::{Decision, Return},
};
use eframe::egui;
use feed::{Fetch, Reading, Worker};
use orange_program::{
    canvas::Canvas,
    team::{
        LiveCue, PREVIEW_FRESH_MS, Role, Workspace,
        multiview::{Cursor, Item, Page, Picture, State},
    },
};
use std::{
    collections::BTreeMap,
    sync::mpsc,
    time::{Duration, Instant},
};
const TTL: Duration = Duration::from_millis(PREVIEW_FRESH_MS);
type Key = (i64, i32, Canvas);
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    team: i64,
    member: i64,
    role: Role,
}
impl From<&Workspace> for Scope {
    fn from(w: &Workspace) -> Self {
        Self {
            team: w.id,
            member: w.member.id,
            role: w.member.role,
        }
    }
}
struct Frame {
    sample: i64,
    expires: Instant,
    texture: egui::TextureHandle,
}
struct Restore {
    show: i64,
    generation: i32,
    form: Return,
}
struct Pending {
    generation: i32,
    revision: u64,
    backup: bool,
    began: Instant,
    queued: bool,
    receipt: mpsc::Receiver<Result<(), Failure>>,
}
#[derive(Default)]
pub(super) struct Panel {
    active: bool,
    scope: Option<Scope>,
    worker: Option<Worker>,
    waiting: bool,
    next: Option<Instant>,
    pages: Vec<i64>,
    current: Option<(Page, Instant)>,
    frames: BTreeMap<Key, Frame>,
    restore: Option<Restore>,
    pending: BTreeMap<i64, Pending>,
    error: String,
    offline: Option<String>,
}
impl Panel {
    fn after(&self) -> i64 {
        self.pages.last().copied().unwrap_or(0)
    }
    fn clear_page(&mut self) {
        self.frames.clear();
        self.current = None;
        self.restore = None;
    }
    fn reset_page(&mut self) {
        self.clear_page();
        self.worker = None;
        self.waiting = false;
        self.next = None;
        self.pending.clear();
        self.error.clear();
        self.offline = None;
    }
    fn apply(&mut self, mut reading: Reading, ctx: &egui::Context) {
        let now = Instant::now();
        if reading.began.elapsed() >= TTL {
            self.clear_page();
            return;
        }
        let mut frames = BTreeMap::new();
        if self.restore.as_ref().is_some_and(|r| {
            !reading.page.items.iter().any(|i| {
                i.show == r.show
                    && i.generation == r.generation
                    && i.controls.is_some_and(|c| r.form.matches(&c))
            })
        }) {
            self.restore = None;
        }
        self.pending.retain(|id, w| {
            let Some(item) = reading.page.items.iter().find(|i| i.show == *id) else {
                return false;
            };
            if item.generation != w.generation || item.state != State::Live {
                return false;
            }
            if reading.began > w.began
                && let Some(c) = item.controls
                && c.scene.revision > w.revision
            {
                if c.scene.backup != w.backup {
                    self.error = format!("场次 #{id} 的画面已由其他操作更新，请核对节点状态。");
                }
                return false;
            }
            true
        });
        for item in &reading.page.items {
            if self.pending.contains_key(&item.show) {
                continue;
            }
            for p in &item.previews {
                let Some((sample, age)) = p.sample_48k.zip(p.age_ms) else {
                    continue;
                };
                let expires = reading.began + Duration::from_millis(PREVIEW_FRESH_MS - age as u64);
                if expires <= now {
                    continue;
                }
                let key = (item.show, item.generation, p.canvas);
                if self
                    .frames
                    .get(&key)
                    .is_some_and(|last| last.sample > sample)
                {
                    continue;
                }
                if let Some(image) = reading.images.remove(&key)
                    && self
                        .frames
                        .get(&key)
                        .is_none_or(|last| last.sample < sample)
                {
                    let texture = if let Some(mut old) = self.frames.remove(&key) {
                        old.texture.set(image, egui::TextureOptions::LINEAR);
                        old.texture
                    } else {
                        ctx.load_texture("team-room-preview", image, egui::TextureOptions::LINEAR)
                    };
                    frames.insert(
                        key,
                        Frame {
                            sample,
                            expires,
                            texture,
                        },
                    );
                } else if let Some(mut old) = self.frames.remove(&key)
                    && old.sample == sample
                    && old.expires > now
                {
                    // A cursor-only reply must never extend the frame lifetime.
                    old.expires = old.expires.min(expires);
                    frames.insert(key, old);
                }
            }
        }
        self.frames = frames;
        self.offline = None;
        self.current = Some((reading.page, reading.began));
    }
    fn refresh(
        &mut self,
        ctx: &egui::Context,
        scope: Scope,
        base: &str,
        token: &str,
    ) -> Result<(), Failure> {
        let now = Instant::now();
        self.frames.retain(|_, f| f.expires > now);
        if self
            .current
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= TTL)
        {
            self.clear_page();
        }
        let mut invalid = false;
        self.pending.retain(|id, p| {
            if !p.queued {
                match p.receipt.try_recv() {
                    Ok(Ok(())) => p.queued = true,
                    Ok(Err(e)) => {
                        invalid |= matches!(
                            e.status,
                            Some(
                                reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
                            )
                        );
                        self.error = format!("场次 #{id} 切换未获确认，请核对节点状态。");
                        return false;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.error = "切换请求已中断，请核对节点状态。".into();
                        return false;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if p.began.elapsed() > Duration::from_secs(15) {
                self.error = format!("场次 #{id} 未收到节点切换回执，请打开直播中控核对。");
                return false;
            }
            true
        });
        if invalid {
            return Err(Failure {
                status: Some(reqwest::StatusCode::UNAUTHORIZED),
                text: "成员权限已变化".into(),
            });
        }
        if self.worker.is_none() {
            self.worker = Some(Worker::start(base, token, scope, ctx.clone())?);
        }
        match self.worker.as_ref().unwrap().recv.try_recv() {
            Ok(reply) => {
                self.waiting = false;
                self.apply(reply?, ctx);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                self.waiting = false;
                return Err(Failure::message("团队监看任务已结束"));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if !self.waiting && self.next.is_none_or(|t| now >= t) {
            let cursors = self
                .frames
                .iter()
                .map(|(&(show, generation, canvas), p)| Cursor {
                    show,
                    generation,
                    canvas,
                    sample_48k: p.sample,
                })
                .collect();
            let request = Fetch {
                after: self.after(),
                cursors,
                began: now,
            };
            self.worker
                .as_ref()
                .unwrap()
                .send
                .try_send(request)
                .map_err(|_| Failure::message("团队监看请求繁忙"))?;
            self.waiting = true;
            self.next =
                Some(now + Duration::from_millis(if self.pending.is_empty() { 800 } else { 450 }));
        }
        Ok(())
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        base: &str,
        token: &str,
    ) -> bool {
        let scope = Scope::from(workspace);
        if self.scope.is_some_and(|s| s != scope) {
            *self = Self::default();
        }
        ui.checkbox(&mut self.active, "开启团队多房间监看");
        if !self.active {
            if self.scope.is_some() {
                *self = Self::default();
            }
            return false;
        }
        self.scope = Some(scope);
        if let Err(e) = self.refresh(ui.ctx(), scope, base, token) {
            self.clear_page();
            if e.status == Some(reqwest::StatusCode::UNAUTHORIZED) {
                return true;
            }
            self.offline = Some(format!(
                "监看未更新。{}。请核对团队服务版本和连接。",
                e.text
            ));
            self.next = Some(Instant::now() + Duration::from_secs(2));
        }
        ui.ctx().request_repaint_after(Duration::from_millis(150));
        ui.weak("节点节目缩略图 · 静音 · 观众端播放情况需另行核对");
        let mut navigate = None;
        ui.horizontal_wrapped(|ui| {
            if !self.pages.is_empty() && ui.button("上一组直播").clicked() {
                navigate = Some(None);
            }
            ui.label(format!("第 {} 组", self.pages.len() + 1));
            if let Some((page, _)) = &self.current
                && page.more
                && let Some(last) = page.items.last()
                && ui.button("下一组直播").clicked()
            {
                navigate = Some(Some(last.show));
            }
            if ui.button("刷新监看").clicked() {
                self.next = None;
                self.error.clear();
            }
        });
        if let Some(direction) = navigate {
            if let Some(id) = direction {
                self.pages.push(id);
            } else {
                self.pages.pop();
            }
            self.reset_page();
            return false;
        }
        if let Some(message) = &self.offline {
            ui.colored_label(ui.visuals().warn_fg_color, message);
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.error);
        }
        let Some((page, began)) = &self.current else {
            ui.spinner();
            return false;
        };
        if page.items.is_empty() {
            ui.weak("当前组没有正在执行的排期。");
        }
        let mut command = None;
        let cols = if ui.available_width() > 830. && page.items.len() > 1 {
            2
        } else {
            1
        };
        for row in page.items.chunks(cols) {
            ui.columns(cols, |cells| {
                for (item, cell) in row.iter().zip(cells) {
                    cell.push_id((item.show, item.generation), |ui| {
                        ui.group(|ui| {
                            ui.set_min_width((ui.available_width() - 2.).max(0.));
                            if let Some(cue) = tile(
                                ui,
                                item,
                                *began,
                                &self.frames,
                                &mut self.restore,
                                self.pending.contains_key(&item.show),
                            ) {
                                command = Some((
                                    item.show,
                                    item.generation,
                                    item.controls.unwrap().scene.revision,
                                    cue,
                                ));
                            }
                        });
                    });
                }
            });
            ui.add_space(6.);
        }
        if let Some((id, generation, revision, cue)) = command
            && scope.role != Role::Viewer
            && began.elapsed() < TTL
        {
            let backup = matches!(cue, LiveCue::SwitchScene { backup: true, .. });
            match feed::switch(base, token, ui.ctx().clone(), id, generation, cue) {
                Ok(receipt) => {
                    self.restore = None;
                    self.frames.retain(|(show, _, _), _| *show != id);
                    self.pending.insert(
                        id,
                        Pending {
                            generation,
                            revision,
                            backup,
                            began: Instant::now(),
                            queued: false,
                            receipt,
                        },
                    );
                    self.next = None;
                    self.error.clear();
                }
                Err(e) => self.error = e.text,
            }
        }
        ui.separator();
        false
    }
}

fn tile(
    ui: &mut egui::Ui,
    item: &Item,
    began: Instant,
    frames: &BTreeMap<Key, Frame>,
    restore: &mut Option<Restore>,
    pending: bool,
) -> Option<LiveCue> {
    ui.strong(format!("#{} · {}", item.room, item.title));
    ui.weak(format!(
        "场次 #{} · 第 {} 代 · 结束 {} UTC",
        item.show, item.generation, item.ends_utc
    ));
    let state = match item.state {
        State::Live => "播出中",
        State::Waiting => "等待接管",
        State::Unreachable => "节点心跳已过期",
        State::Starting => "启动中",
        State::Stopping => "正在停止",
    };
    if item.state != State::Live {
        ui.colored_label(ui.visuals().warn_fg_color, state);
        return None;
    }
    if pending || item.picture == Some(Picture::Changing) {
        ui.label("等待节点确认画面…");
        return None;
    }
    let output = match item.picture {
        Some(Picture::Primary) => "主场景",
        Some(Picture::Backup) => "静音备用场景",
        Some(Picture::Slate) => "静音暂停画面",
        _ => state,
    };
    let label = format!(
        "{output} · 发送 {}/{} 路 · 重试 {} 路",
        item.sending, item.destinations, item.retrying
    );
    if item.retrying > 0 || item.sending < item.destinations {
        ui.colored_label(ui.visuals().warn_fg_color, label);
    } else {
        ui.label(label);
    }
    if item.audio_alerts > 0 || item.video_alerts > 0 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "本代未恢复的停发告警 · 音频 {} 条 · 视频 {} 条",
                item.audio_alerts, item.video_alerts
            ),
        );
    }
    let pictures = item
        .previews
        .iter()
        .filter_map(|p| frames.get(&(item.show, item.generation, p.canvas)))
        .collect::<Vec<_>>();
    if pictures.is_empty() {
        ui.weak("等待最新节目画面…");
    } else {
        ui.horizontal(|ui| {
            let aspect = pictures
                .iter()
                .map(|p| {
                    let v = p.texture.size_vec2();
                    v.x / v.y
                })
                .sum::<f32>();
            let width = (ui.available_width()
                - ui.spacing().item_spacing.x * (pictures.len() - 1) as f32)
                .max(1.);
            let height = (width / aspect).min(180.);
            for p in pictures {
                let size = p.texture.size_vec2();
                ui.add(
                    egui::Image::from_texture((p.texture.id(), size))
                        .fit_to_exact_size(size * (height / size.y)),
                )
                .on_hover_text(format!("节目时间 {:.2} 秒", p.sample as f64 / 48000.));
            }
        });
    }
    let c = item.controls?;
    if began.elapsed() >= TTL {
        return None;
    }
    if !c.scene.backup {
        if ui
            .button(if c.scene.custom_backup {
                "切到静音备用场景"
            } else {
                "切到静音暂停画面"
            })
            .on_hover_text("仅切换本场的全部输出，当前播报将停止。")
            .clicked()
        {
            return Some(LiveCue::SwitchScene {
                expected: c.scene.revision,
                backup: true,
            });
        }
    } else if let Some(loss) = c.scene.blocked_by {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{} 暂不可用，请核对来源。", loss.description()),
        );
    } else if c.media_return && c.media_fade.is_none() {
        ui.weak("等待节点更新素材音量。");
    } else if let Some(r) = restore
        .as_mut()
        .filter(|r| r.show == item.show && r.generation == item.generation)
    {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            *restore = None;
            return None;
        }
        match r.form.show(ui, &c, Some(began)) {
            Decision::Confirm(cue) => {
                *restore = None;
                return Some(cue);
            }
            Decision::Cancel => *restore = None,
            Decision::Wait => {}
        }
    } else if ui.button("恢复主场景…").clicked() {
        *restore = Some(Restore {
            show: item.show,
            generation: item.generation,
            form: Return::new(&c),
        });
    }
    None
}
