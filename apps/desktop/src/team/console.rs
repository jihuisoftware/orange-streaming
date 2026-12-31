mod media_fade;
pub(super) mod media_return;
use orange_program::team::multiview::Controls;

fn controls(c: &Console) -> Option<Controls> {
    Some(Controls {
        scene: c.scene_control?,
        media_fade: c.media_fade,
        media_return: c.media_return,
    })
}
mod programme;
mod replies;
mod retry;
use eframe::egui;
use orange_program::team::{Action, AudienceFeed, AudienceOp, Console, LiveCue, Show};

#[derive(Default)]
struct Queue {
    only_shortlist: bool,
    topics: crate::shortlist::topics::Browser<i64>,
}

#[derive(Default)]
pub struct Panel {
    viewer: crate::viewing::Editor,
    programme: programme::Controls,
    media_fade: media_fade::Panel,
    forget: bool,
    queue: Queue,
    replies: replies::Panel,
    current: Option<Console>,
    text: String,
    model: String,
    review: String,
    retry: Option<(Vec<u8>, String)>,
    restore: Option<media_return::Return>,
    refreshed: Option<std::time::Instant>,
}
impl Panel {
    pub fn id(&self) -> Option<i64> {
        self.current.as_ref().map(|c| c.show)
    }
    pub fn scene_mode(&self, s: &Show) -> Option<&'static str> {
        let control = self
            .current
            .as_ref()
            .filter(|c| c.show == s.id && c.generation == s.attempts)?
            .scene_control?;
        if control.pending {
            return Some("pending");
        }
        Some(if !control.backup {
            "primary"
        } else if control.custom_backup {
            "backup"
        } else {
            "slate"
        })
    }
    pub fn waiting(&self) -> bool {
        self.current.as_ref().is_some_and(|c| {
            c.scene_control.is_some_and(|v| v.pending)
                || c.requests.iter().any(|q| {
                    q.kind == "scene_switch" && matches!(q.state.as_str(), "queued" | "claimed")
                })
        })
    }
    pub fn set(&mut self, c: Console) {
        self.refreshed = Some(std::time::Instant::now());
        let changed = self
            .current
            .as_ref()
            .is_none_or(|old| (old.show, old.generation) != (c.show, c.generation));
        if changed
            || self
                .current
                .as_ref()
                .and_then(|old| old.audience.as_ref())
                .map(|v| &v.video)
                != c.audience.as_ref().map(|v| &v.video)
        {
            self.queue = Default::default();
        }
        if changed {
            self.programme = Default::default();
        } else if self
            .current
            .as_ref()
            .and_then(|v| v.programme.as_ref())
            .map(|p| p.progress.revision)
            != c.programme.as_ref().map(|p| p.progress.revision)
            || c.scene_control.is_some_and(|s| s.pending)
        {
            self.programme.reset();
        }
        if changed
            || self
                .current
                .as_ref()
                .and_then(|c| c.scene_control)
                .map(|v| v.revision)
                != c.scene_control.map(|v| v.revision)
        {
            self.restore = None;
            self.media_fade.reset();
            self.programme.reset();
            self.replies = Default::default();
            self.review.clear();
            self.text.clear();
            self.retry = None;
            self.forget = false;
        }
        if changed
            || self
                .current
                .as_ref()
                .is_none_or(|old| old.turn != c.turn || old.draft != c.draft)
        {
            self.review = c.draft.clone().unwrap_or_default();
        }
        if self
            .restore
            .as_ref()
            .is_some_and(|v| controls(&c).is_none_or(|data| !v.matches(&data)))
        {
            self.restore = None;
        }
        self.media_fade.reconcile(&c);
        self.replies.sync(c.audience.as_ref());
        self.current = Some(c);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, s: &Show, status: &mut String) -> Option<Action> {
        if self.id() != Some(s.id) {
            return ui
                .button("打开团队直播中控")
                .clicked()
                .then_some(Action::Console { id: s.id });
        }
        let c = self.current.as_ref()?;
        if c.generation != s.attempts {
            return Some(Action::Console { id: s.id });
        }
        if let Some(cue) = retry::show(ui, c, self.refreshed) {
            return self.cue(s, status, cue);
        }
        crate::resources::live(ui, c.resources.as_ref());
        super::quality::live(ui, c.output_quality.as_ref(), &c.video_progress);
        if let Some(n) = c.usage_rejected.filter(|n| *n > 0) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "本代次已拒绝 {n} 条异常用量读数，最近一次为{}。以下累计值取自最后有效读数。",
                    super::billing::issue(c.usage_issue.as_deref())
                ),
            );
        }
        if let Some(recovery) = &c.recovery {
            super::recovery::show(ui, c.generation, recovery);
        }
        for target in &c.delivery {
            let conn = if target.state == "sending" {
                target.connection
            } else {
                0
            };
            let current = c.observations.iter().filter(|o| {
                o.generation == c.generation
                    && o.check.destination == target.destination
                    && o.check.connection == conn
            });
            let result = ui.push_id(("team-viewer", &target.destination), |ui| {
                ui.label(format!(
                    "{} · {} · {} · {}",
                    target.destination,
                    target.platform.name(),
                    target.transport.to_ascii_uppercase(),
                    match target.state.as_str() {
                        "sending" => track_label(target.tracks),
                        "connecting" => "连接中",
                        "waiting_keyframe" => "等待关键帧",
                        "retrying" => "重试中",
                        "stopped" => "已停止",
                        _ => "等待节目源",
                    }
                ));
                if let Some(t) = target.tracks {
                    ui.weak("节点最近一次上报");
                    crate::production::dashboard::tracks(ui, t);
                }
                crate::production::dashboard::link(
                    ui,
                    &target.state,
                    target.error_kind.as_deref(),
                    target.link,
                );
                if target.error_kind.as_deref() == Some("tls_handshake") {
                    ui.label("TLS 握手失败，请检查证书、主机名及服务端配置");
                }
                if let Some(m) = &target.meter {
                    ui.label(format!(
                        "本代次已发送 {} 帧 · {:.2} MiB · 重试 {} 次",
                        m.frames,
                        m.bytes as f64 / 1048576.,
                        m.retries
                    ));
                }
                if let Some(hash) = &target.ca_sha256 {
                    ui.collapsing("本场专用 CA 指纹", |ui| {
                        ui.monospace(hash);
                    });
                }
                let offer = c
                    .recovery
                    .as_ref()
                    .and_then(|r| {
                        r.targets
                            .iter()
                            .find(|lane| lane.destination == target.destination)
                    })
                    .and_then(|lane| lane.offer);
                self.viewer.show_with_recovery(
                    ui,
                    &format!("{}-{}", s.id, c.generation),
                    &target.destination,
                    conn,
                    current,
                    offer,
                )
            });
            if let Some((check, recognition)) = result.inner {
                return Some(Action::ViewerCheck {
                    id: s.id,
                    generation: c.generation,
                    check,
                    recognition,
                });
            }
        }
        if let Some(current) = controls(c) {
            let control = current.scene;
            if self.waiting() {
                ui.spinner();
                ui.label("正在等待节点确认首个切换画面…");
                if self
                    .refreshed
                    .is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(450))
                {
                    return Some(Action::Console { id: s.id });
                }
                return None;
            }
            if let Some(q) = c
                .requests
                .iter()
                .find(|q| q.kind == "scene_switch" && q.state != "accepted")
            {
                let last = c.requests.iter().find(|r| r.kind == "scene_switch");
                if last.is_some_and(|last| last.id == q.id) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("上次切换 #{} 未确认生效，请核对当前预览。", q.id),
                    );
                }
            }
            if let Some(at) = control.sample_48k {
                ui.weak(format!(
                    "画面版本 {} · 节目时间 {:.2} 秒 · 节点处理 {} ms",
                    control.revision,
                    at as f64 / 48000.,
                    control.elapsed_ms.unwrap_or(0)
                ));
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.restore = None;
            }
            if let Some(loss) = control.blocked_by {
                self.restore = None;
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{} 暂不可用。保持静音备用，请在节点本机核对来源。",
                        loss.description()
                    ),
                );
            } else if control.backup {
                if let Some(prompt) = &mut self.restore {
                    match prompt.show(ui, &current, self.refreshed) {
                        media_return::Decision::Confirm(cue) => {
                            self.restore = None;
                            return self.cue(s, status, cue);
                        }
                        media_return::Decision::Cancel => self.restore = None,
                        media_return::Decision::Wait if c.media_return => {
                            let gap = std::time::Duration::from_millis(1400);
                            ui.ctx().request_repaint_after(gap);
                            if ui.is_enabled()
                                && self.refreshed.is_none_or(|at| at.elapsed() >= gap)
                            {
                                return Some(Action::Console { id: s.id });
                            }
                        }
                        _ => {}
                    }
                } else if ui.button("恢复主场景…").clicked() {
                    self.restore = Some(media_return::Return::new(&current));
                }
            } else {
                let switch = ui
                    .horizontal_wrapped(|ui| {
                        let label = if control.custom_backup {
                            "切到静音备用场景"
                        } else {
                            "切到静音暂停画面"
                        };
                        let clicked = ui
                            .button(egui::RichText::new(label).color(ui.visuals().error_fg_color))
                            .clicked();
                        ui.weak("保持推流连接，取消当前播报并暂停节目单。");
                        clicked
                    })
                    .inner;
                if switch {
                    return self.cue(
                        s,
                        status,
                        LiveCue::SwitchScene {
                            expected: control.revision,
                            backup: true,
                        },
                    );
                }
            }
        } else if s.scene_digest.is_some()
            && matches!(s.scene_output.as_deref(), Some("backup" | "slate"))
        {
            ui.weak("本代次未准备好主场景，不能原地恢复。请检查素材和节点后重新排期。");
        }
        if s.scene_digest.is_some()
            && self.restore.is_none()
            && let Some(edit) = self.media_fade.show(ui, c, self.refreshed)
        {
            return self.cue(s, status, LiveCue::MediaFade { edit });
        }
        if s.scene_digest.is_some()
            && (!s.scene_host
                || self.scene_mode(s).or(s.scene_output.as_deref()) != Some("primary"))
        {
            ui.weak("本次播出没有在线主持角色。可整理候选评论或刷新线路状态。");
            if let Some(feed) = &c.audience
                && let Some(operation) = audience(
                    ui,
                    feed,
                    "",
                    0,
                    &mut self.forget,
                    &mut self.queue,
                    &mut self.replies,
                )
            {
                return Some(Action::Audience {
                    show: s.id,
                    generation: c.generation,
                    operation,
                });
            }
            if let Some(interval) = retry::poll(c).or_else(|| self.media_fade.poll(c)) {
                ui.ctx().request_repaint_after(interval);
                if ui.is_enabled() && self.refreshed.is_none_or(|t| t.elapsed() >= interval) {
                    return Some(Action::Console { id: s.id });
                }
            }
            return ui
                .button("刷新中控")
                .clicked()
                .then_some(Action::Console { id: s.id });
        }
        ui.label(format!(
            "执行代次 {} · 语音状态 {} · 模型请求剩余 {} 次",
            c.generation, c.state, c.remaining_calls
        ));
        if ui.button("刷新中控").clicked() {
            return Some(Action::Console { id: s.id });
        }
        if let Some(command) = self.programme.show(ui, c) {
            return self.cue(s, status, command);
        }
        crate::production::gestures::script(ui, c.gesture_cue);
        if let Some(gesture) = c.gesture {
            let free = !c
                .requests
                .iter()
                .any(|q| q.kind == "gesture" && matches!(q.state.as_str(), "queued" | "claimed"));
            if let Some(edit) =
                crate::production::gestures::show(ui, (s.id, c.generation), gesture, free)
            {
                return self.cue(s, status, LiveCue::Gesture { edit });
            }
        }
        ui.label("发言或问题");
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .desired_rows(2)
                .char_limit(2000),
        );
        ui.label("执行端已安装的 Ollama 模型");
        if let Some(tag) = &s.preferred_model {
            if s.model_state == Some(orange_program::team::preflight::ModelState::Present) {
                if ui.button(format!("填入排期模型 · {tag}")).clicked() {
                    self.model.clone_from(tag);
                }
            } else {
                ui.weak("当前未确认排期模型可用，请核对执行端或选择其他本地模型。");
            }
        }
        ui.text_edit_singleline(&mut self.model);
        if let Some(feed) = &c.audience
            && let Some(operation) = audience(
                ui,
                feed,
                &self.model,
                c.remaining_calls,
                &mut self.forget,
                &mut self.queue,
                &mut self.replies,
            )
        {
            return Some(Action::Audience {
                show: s.id,
                generation: c.generation,
                operation,
            });
        }
        let mut cue = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.text.trim().is_empty(), egui::Button::new("直接播报"))
                .clicked()
            {
                cue = Some(LiveCue::Speak {
                    text: self.text.trim().into(),
                });
            }
            if ui
                .add_enabled(
                    c.remaining_calls > 0
                        && !self.model.trim().is_empty()
                        && !self.text.trim().is_empty()
                        && self.text.chars().count() <= 800,
                    egui::Button::new("交给角色回答"),
                )
                .clicked()
            {
                cue = Some(LiveCue::Ask {
                    model: self.model.trim().into(),
                    question: self.text.trim().into(),
                });
            }
            if ui.button("打断本场播报").clicked() {
                cue = Some(LiveCue::Interrupt);
            }
        });
        if c.state == "awaiting_review" && c.draft.is_none() {
            ui.weak("当前答复已不可批准，请丢弃或刷新中控。");
            if ui.button("丢弃失效答复").clicked() {
                cue = Some(LiveCue::Review {
                    turn: c.turn,
                    text: None,
                });
            }
        }
        if c.state == "awaiting_review" && c.draft.is_some() {
            ui.label("待审回答");
            ui.text_edit_multiline(&mut self.review);
            if ui
                .add_enabled(
                    !self.review.trim().is_empty(),
                    egui::Button::new("批准编辑稿"),
                )
                .clicked()
            {
                cue = Some(LiveCue::Review {
                    turn: c.turn,
                    text: Some(self.review.trim().into()),
                });
            }
            if ui.button("丢弃回答").clicked() {
                cue = Some(LiveCue::Review {
                    turn: c.turn,
                    text: None,
                });
            }
        }
        if let Some(last) = c.requests.first() {
            ui.label(format!(
                "最近指令 #{} · {} · {}",
                last.id, last.kind, last.state
            ));
        }
        if cue.is_none()
            && let Some(interval) = retry::poll(c)
                .or_else(|| gesture_poll(c))
                .or_else(|| self.media_fade.poll(c))
                .or_else(|| self.programme.poll_after(c))
                .or_else(|| {
                    c.audience
                        .as_ref()?
                        .replies
                        .as_ref()
                        .map(|_| std::time::Duration::from_secs(2))
                })
        {
            ui.ctx().request_repaint_after(interval);
            if ui.is_enabled() && self.refreshed.is_none_or(|t| t.elapsed() >= interval) {
                return Some(Action::Console { id: s.id });
            }
        }
        self.cue(s, status, cue?)
    }
    fn cue(&mut self, s: &Show, status: &mut String, cue: LiveCue) -> Option<Action> {
        let fingerprint = serde_json::to_vec(&(s.id, s.attempts, &cue)).unwrap();
        if self
            .retry
            .as_ref()
            .is_none_or(|(last, _)| last != &fingerprint)
        {
            self.retry = crate::production::nonce()
                .ok()
                .map(|key| (fingerprint, key));
        }
        let Some((_, key)) = &self.retry else {
            *status = "无法生成指令编号".into();
            return None;
        };
        Some(Action::LiveCue {
            id: s.id,
            generation: s.attempts,
            request_id: key.clone(),
            cue,
        })
    }
    pub fn accepted(&mut self) {
        self.retry = None;
    }
}
fn gesture_poll(c: &Console) -> Option<std::time::Duration> {
    let active = c.gesture.is_some_and(|s| {
        s.pending
            || s.last
                .is_some_and(|e| e.phase == orange_program::gesture::Phase::Running)
    });
    (active
        || c.requests
            .iter()
            .any(|q| q.kind == "gesture" && matches!(q.state.as_str(), "queued" | "claimed")))
    .then_some(std::time::Duration::from_millis(350))
}

fn audience(
    ui: &mut egui::Ui,
    feed: &AudienceFeed,
    model: &str,
    remaining: i64,
    forget: &mut bool,
    queue: &mut Queue,
    replies: &mut replies::Panel,
) -> Option<AudienceOp> {
    let mut action = None;
    ui.group(|ui| {
        ui.strong("YouTube 观众评论");
        if let Some(op) = replies::withdrawals(ui, feed) {
            action = Some(op);
        }
        ui.weak("选答逐条独立处理，不引用连续问答。请在待审回答区核对后再播出。");
        let state = match feed.state.as_str() {
            "waiting" => "等待直播",
            "live" => "正在接收",
            "retry" => "等待重连",
            "ended" => "平台聊天已结束",
            "paused" => "已暂停",
            "denied" => "需要检查授权或配额",
            "error" => "接口异常",
            "closed" => "场次已结束",
            other => other,
        };
        ui.label(format!(
            "{} · {} · 收到 {} 条 · 待选 {} 条 · 略过或过期 {} 条",
            feed.video,
            state,
            feed.received,
            feed.pending.len(),
            feed.discarded
        ));
        if let Some(last) = &feed.last_page_utc {
            ui.label(format!("上次更新 {last} UTC"));
        }
        if !feed.online {
            ui.label("采集进程尚未报告心跳");
        }
        if !feed.reason.is_empty() {
            let detail = match feed.reason.as_str() {
                "network_error" | "provider_unavailable" => "平台暂时不可达，稍后重试",
                "rate_limited" => "已按平台要求延后下一次读取",
                "cursor_lost" => "评论分页失效，正在重新核对待选内容。请检查在途选答的撤回状态。",
                "awaiting_live_chat" => "等待平台开放本场聊天室",
                "api_quota" => "项目配额已耗尽，请检查 Google 项目配额",
                "not_owned_video" | "channel_changed" | "no_owned_channel" => {
                    "当前授权频道与本场视频不匹配"
                }
                "authorization_required" => "请检查或重新授予频道的只读权限",
                "token_expired" => "正在刷新访问令牌",
                "chat_ended" => "聊天室已结束",
                "chat_unavailable" => "聊天室未开放或已不可用",
                "video_not_found" => "找不到指定直播视频",
                "invalid_response" | "provider_rejected" => "接口响应异常，请检查平台配置",
                other => other,
            };
            ui.label(detail);
        }
        if feed.gaps > 0 {
            ui.label(format!(
                "评论分页失效过 {} 次，恢复期间可能漏读。请重新核对评论和候选顺序。",
                feed.gaps
            ));
        }
        ui.horizontal_wrapped(|ui| {
            let toggle = match feed.state.as_str() {
                "paused" | "denied" | "error" => Some(("恢复读取", AudienceOp::Resume)),
                "live" | "waiting" | "retry" => Some(("暂停读取", AudienceOp::Pause)),
                _ => None,
            };
            if let Some((label, op)) = toggle
                && ui.button(label).clicked()
            {
                action = Some(op);
            }
            if *forget {
                if ui.button("确认清除评论并断开").clicked() {
                    action = Some(AudienceOp::Forget);
                    *forget = false;
                }
                if ui.button("返回").clicked() {
                    *forget = false;
                }
            } else if ui.button("断开评论源").clicked() {
                *forget = true;
            }
        });
        if let Some(op) = replies.show(ui, feed) {
            action = Some(op);
        }
        let only_shortlist = &mut queue.only_shortlist;
        if let Some(order) = &feed.shortlist {
            if crate::shortlist::filter(ui, only_shortlist, order.ids.len(), true) {
                queue.topics.reset_filter();
            }
            if *only_shortlist && order.ids.is_empty() {
                ui.weak("没有待处理的候选评论。取消「只看候选」可以查看其他评论。");
            }
        } else {
            *only_shortlist = false;
        }
        let mut visible = None;
        if let Some(index) = &feed.topics {
            queue.topics.toggle(ui);
            if queue.topics.enabled {
                let groups = if *only_shortlist {
                    &index.shortlisted
                } else {
                    &index.pending
                };
                visible = Some(
                    queue
                        .topics
                        .show(ui, groups, |id| {
                            feed.pending
                                .iter()
                                .find(|v| v.id == id)
                                .map(|r| r.body.as_str())
                        })
                        .unwrap_or_default(),
                );
            }
        } else {
            queue.topics = Default::default();
        }
        egui::ScrollArea::vertical()
            .id_salt(("audience-queue", *only_shortlist, queue.topics.opened))
            .max_height(240.)
            .show(ui, |ui| {
                for comment in &feed.pending {
                    if visible
                        .as_ref()
                        .is_some_and(|ids| !ids.contains(&comment.id))
                    {
                        continue;
                    }
                    let at = feed
                        .shortlist
                        .as_ref()
                        .and_then(|q| q.ids.iter().position(|v| *v == comment.id));
                    if *only_shortlist && at.is_none() {
                        continue;
                    }
                    ui.push_id(comment.id, |ui| {
                        ui.label(format!("{} · {} UTC", comment.author, comment.posted_utc));
                        ui.label(&comment.body);
                        ui.horizontal_wrapped(|ui| {
                            replies.choose(ui, feed, comment.id);
                            let shared = feed
                                .replies
                                .as_ref()
                                .and_then(|v| v.draft.as_ref())
                                .is_some_and(|d| d.comment == comment.id);
                            if ui
                                .add_enabled(
                                    !shared && !model.trim().is_empty() && remaining > 0,
                                    egui::Button::new("选中并交给角色"),
                                )
                                .clicked()
                            {
                                action = Some(AudienceOp::Answer {
                                    comment: comment.id,
                                    model: model.trim().into(),
                                });
                            }
                            if ui.button("略过").clicked() {
                                action = Some(AudienceOp::Dismiss {
                                    comment: comment.id,
                                });
                            }
                        });
                        if let Some(order) = &feed.shortlist
                            && let Some(change) = ui
                                .push_id((order.revision, &order.ids), |ui| {
                                    crate::shortlist::buttons(
                                        ui,
                                        at,
                                        order.ids.len(),
                                        queue.topics.enabled,
                                    )
                                })
                                .inner
                        {
                            action = Some(AudienceOp::Shortlist {
                                comment: comment.id,
                                change,
                                expected: order.clone(),
                            });
                        }
                    });
                }
            });
        replies::receipt(ui, feed);
        if let Some(latest) = feed.selected.first() {
            ui.label(format!(
                "最近选答 #{} · 指令 #{} · {}",
                latest.comment, latest.cue, latest.state
            ));
        }
    });
    action
}

fn track_label(tracks: Option<orange_program::viewing::Tracks>) -> &'static str {
    use orange_program::viewing::Gap;
    let Some(t) = tracks else {
        return "发送中 · 分轨状态待核对";
    };
    match t.gap() {
        Some(Gap::Audio) => "节点上报音频停发",
        Some(Gap::Video) => "节点上报视频停发",
        Some(Gap::Both) => "节点上报音画停发",
        None if t.audio_age_ms.is_none() || t.video_age_ms.is_none() => "等待首批音画包",
        None => "节点上报音画发送中",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::team::{Comment, Reply};
    fn select(panel: &mut Panel, show: &Show) -> Action {
        click(panel, show, "选中并交给角色").expect("operator click must create a selection")
    }
    fn click(panel: &mut Panel, show: &Show, label: &str) -> Option<Action> {
        let ctx = egui::Context::default();
        let mut choice = None;
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(op) = panel.show(ui, show, &mut String::new()) {
                            choice = Some(op);
                        }
                    });
                },
            )
        };
        draw(vec![]);
        let frame = draw(vec![]);
        let point = frame
            .shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(t) = &item.shape
                    && t.galley.job.text == label
                {
                    let rect = t.visual_bounding_rect().intersect(item.clip_rect);
                    if rect.is_positive() {
                        return Some(rect.center());
                    }
                }
                None
            })
            .unwrap_or_else(|| panic!("missing visible console action {label}"));
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(point), button(true)]);
        draw(vec![button(false)]);
        choice
    }
    #[test]
    fn replacement_rundown_needs_an_explicit_choice_again_after_revision_change() {
        use orange_program::team::programme::Operation;
        let mut panel = Panel::default();
        let s:Show=serde_json::from_value(serde_json::json!({"id":7,"runner":"team","room":1,"route":1,
            "revision":2,"title":"demo","starts":0,"ends":100,"starts_utc":"","ends_utc":"","state":"sending","attempts":2,"sent":true})).unwrap();
        let desk = |revision: u64| {
            serde_json::from_value(serde_json::json!({"show":7,"generation":2,"remaining_calls":0,
            "turn":0,"state":"idle","requests":[],"programme":{"progress":{"state":"awaiting_segment","cycle":1,
            "count":2,"revision":revision,"index":null,"position_ms":0,"looping":false,"inserting":false},
            "fresh":true,"pending":false,"segments":[{"kind":"opening","title":"Greeting"},{"kind":"product","title":"Toys"}]}})).unwrap()
        };
        panel.set(desk(1));
        let select = |p: &mut Panel| {
            assert!(click(p, &s, "继续节目单").is_none());
            assert!(click(p, &s, "选择起播段落…").is_none());
            assert!(click(p, &s, "2 · 商品 · Toys").is_none());
        };
        select(&mut panel);
        panel.set(desk(2));
        select(&mut panel);
        assert!(matches!(
            click(&mut panel, &s, "确认从第 2 段播出"),
            Some(Action::LiveCue {
                generation: 2,
                cue: LiveCue::Programme {
                    expected: 2,
                    scene_revision: None,
                    operation: Operation::PlayFrom { index: 1 }
                },
                ..
            })
        ));
    }
    #[test]
    fn team_media_fade_works_without_a_presenter_and_clears_a_stale_choice() {
        let mut panel = Panel::default();
        let mut show: Show = serde_json::from_value(serde_json::json!({
            "id":7,"runner":"worker","room":1,"route":1,"revision":2,"scene_digest":"demo",
            "scene_output":"primary","title":"test","starts":0,"ends":100,"starts_utc":"",
            "ends_utc":"","state":"sending","attempts":1,"sent":true
        }))
        .unwrap();
        let snapshot = |generation: i32, scene: u64, revision: u64, fresh: bool, pending: bool| {
            serde_json::from_value(serde_json::json!({
                "show":7,"generation":generation,"remaining_calls":0,"turn":0,"state":"idle","requests":[],
                "scene_control":{"revision":scene,"backup":false,"custom_backup":true,"pending":false,"sample_48k":1920,"elapsed_ms":12},
                "media_fade":{"reading":{"scene_revision":scene,"revision":revision,"through_48k":48000,
                    "current":1000000,"target":1000000,"remaining_ms":0,"pending":false,"last":null},
                    "fresh":fresh,"pending":pending}
            })).unwrap()
        };
        panel.set(snapshot(1, 4, 0, true, false));
        assert!(click(&mut panel, &show, "团队素材音量").is_none());
        assert!(click(&mut panel, &show, "降至 25%").is_none());
        assert!(click(&mut panel, &show, "3 秒").is_none());
        panel.set(snapshot(1, 4, 0, true, false));
        let Some(Action::LiveCue {
            id: 7,
            generation: 1,
            request_id,
            cue: LiveCue::MediaFade { edit },
        }) = click(&mut panel, &show, "应用团队素材音量")
        else {
            panic!("no fade")
        };
        assert_eq!(
            (
                edit.scene_revision,
                edit.revision,
                edit.target,
                edit.fade_ms
            ),
            (4, 0, 25, 3000)
        );
        let Some(Action::LiveCue {
            request_id: retry, ..
        }) = click(&mut panel, &show, "应用团队素材音量")
        else {
            panic!("no retry")
        };
        assert_eq!(retry, request_id);
        panel.set(snapshot(1, 4, 1, true, false));
        assert!(click(&mut panel, &show, "应用团队素材音量").is_none());
        assert!(click(&mut panel, &show, "素材淡出").is_none());
        panel.set(snapshot(1, 4, 1, true, true));
        panel.set(snapshot(1, 4, 1, true, false));
        assert!(click(&mut panel, &show, "应用团队素材音量").is_none());
        assert!(click(&mut panel, &show, "素材淡出").is_none());
        panel.set(snapshot(1, 4, 1, false, false));
        panel.set(snapshot(1, 4, 1, true, false));
        assert!(click(&mut panel, &show, "应用团队素材音量").is_none());
        assert!(click(&mut panel, &show, "素材淡出").is_none());
        show.attempts = 2;
        panel.set(snapshot(2, 0, 0, true, false));
        assert!(click(&mut panel, &show, "团队素材音量").is_none());
        assert!(click(&mut panel, &show, "应用团队素材音量").is_none());
    }
    #[test]
    fn team_media_return_requires_a_choice_and_discards_changed_readings() {
        let mut panel = Panel::default();
        let show:Show=serde_json::from_value(serde_json::json!({"id":7,"runner":"worker","room":1,"route":1,"revision":2,"scene_digest":"demo",
            "scene_output":"slate","title":"test","starts":0,"ends":100,"starts_utc":"","ends_utc":"","state":"sending","attempts":2,"sent":true})).unwrap();
        let snapshot = |rev: u64, capable: bool, fresh: bool| {
            serde_json::from_value(serde_json::json!({"show":7,"generation":2,"remaining_calls":0,"turn":0,"state":"idle","requests":[],
                "scene_control":{"revision":4,"backup":true,"custom_backup":false,"pending":false,"sample_48k":1920,"elapsed_ms":12},
                "media_return":capable,"media_fade":{"reading":{"scene_revision":4,"revision":rev,"through_48k":48000,"current":322000,"target":322000,
                    "remaining_ms":0,"pending":false,"last":null},"fresh":fresh,"pending":false}})).unwrap()
        };
        panel.set(snapshot(1, true, true));
        for label in ["恢复主场景…", "确认恢复主场景", "从静音淡入", "50%", "3 秒"]
        {
            assert!(click(&mut panel, &show, label).is_none());
        }
        panel.set(snapshot(1, true, false));
        assert!(click(&mut panel, &show, "确认恢复主场景").is_none());
        panel.set(snapshot(1, true, true));
        assert!(
            matches!(click(&mut panel,&show,"确认恢复主场景"),Some(Action::LiveCue{generation:2,cue:LiveCue::ReturnMedia{edit},..}) if edit.target==50 && edit.fade_ms==3000 && edit.revision==1)
        );
        for label in ["恢复主场景…", "保持素材静音"] {
            assert!(click(&mut panel, &show, label).is_none());
        }
        panel.set(snapshot(2, true, true));
        assert!(panel.restore.is_none());
        for label in ["恢复主场景…", "沿用 32.2%"] {
            assert!(click(&mut panel, &show, label).is_none());
        }
        assert!(matches!(
            click(&mut panel, &show, "确认恢复主场景"),
            Some(Action::LiveCue {
                cue: LiveCue::SwitchScene {
                    expected: 4,
                    backup: false
                },
                ..
            })
        ));
        for label in ["恢复主场景…", "保持素材静音"] {
            assert!(click(&mut panel, &show, label).is_none());
        }
        panel.set(snapshot(2, false, true));
        assert!(panel.restore.is_none());
        assert!(click(&mut panel, &show, "恢复主场景…").is_none());
        assert!(matches!(
            click(&mut panel, &show, "确认恢复主场景"),
            Some(Action::LiveCue {
                cue: LiveCue::SwitchScene {
                    expected: 4,
                    backup: false
                },
                ..
            })
        ));
    }
    #[test]
    fn operator_must_reconfirm_a_return_after_a_revision_or_generation_change() {
        let mut panel = Panel::default();
        let mut show:Show=serde_json::from_value(serde_json::json!({"id":9,"runner":"worker","room":1,"route":1,"revision":2,"scene_digest":"demo",
            "title":"试播","starts":0,"ends":100,"starts_utc":"","ends_utc":"","state":"sending","attempts":1,"sent":true})).unwrap();
        let state = |revision: u64, backup: bool, generation: i32| {
            serde_json::from_value(serde_json::json!({
            "show":9,"generation":generation,"remaining_calls":0,"turn":0,"state":"idle","requests":[],
            "scene_control":{"revision":revision,"backup":backup,"custom_backup":true,"pending":false,"sample_48k":1920,"elapsed_ms":12}
        })).unwrap()
        };
        panel.set(state(0, false, 1));
        let Some(Action::LiveCue {
            generation: 1,
            cue:
                LiveCue::SwitchScene {
                    expected: 0,
                    backup: true,
                },
            ..
        }) = click(&mut panel, &show, "切到静音备用场景")
        else {
            panic!("missing standby command")
        };
        panel.set(state(1, true, 1));
        assert!(click(&mut panel, &show, "恢复主场景…").is_none());
        assert!(click(&mut panel, &show, "取消恢复").is_none());
        assert!(click(&mut panel, &show, "恢复主场景…").is_none());
        panel.set(state(3, true, 1));
        assert!(panel.restore.is_none());
        assert!(click(&mut panel, &show, "恢复主场景…").is_none());
        panel.set(state(0, true, 2));
        show.attempts = 2;
        assert!(panel.restore.is_none());
        assert!(click(&mut panel, &show, "恢复主场景…").is_none());
        assert!(matches!(
            click(&mut panel, &show, "确认恢复主场景"),
            Some(Action::LiveCue {
                generation: 2,
                cue: LiveCue::SwitchScene {
                    expected: 0,
                    backup: false
                },
                ..
            })
        ));
    }
    #[test]
    fn clicking_question_preserves_its_team_show_and_generation() {
        let mut panel = Panel {
            model: "local-model".into(),
            ..Default::default()
        };
        let show:Show=serde_json::from_value(serde_json::json!({"id":9,"runner":"runner","room":1,"route":1,"revision":2,
            "title":"试播","starts":0,"ends":100,"starts_utc":"","ends_utc":"","state":"sending","attempts":4,"sent":true})).unwrap();
        panel.set(Console {
            media_return: false,
            media_fade: None,
            gesture_cue: None,
            gesture: None,
            programme: None,
            recovery: None,
            video_progress: vec![],
            output_quality: None,
            resources: None,
            usage_rejected: Some(3),
            usage_issue: Some("counter_regression".into()),
            scene_control: None,
            delivery: vec![],
            observations: vec![],
            show: 9,
            generation: 4,
            remaining_calls: 5,
            turn: 0,
            state: "idle".into(),
            draft: None,
            requests: vec![],
            audience: Some(AudienceFeed {
                topics: None,
                replies: None,
                shortlist: None,
                video: "fixture_123".into(),
                state: "live".into(),
                reason: String::new(),
                last_page_utc: None,
                online: true,
                received: 1,
                discarded: 0,
                gaps: 0,
                pending: vec![Comment {
                    id: 71,
                    author: "读者".into(),
                    body: "杯子是什么颜色？".into(),
                    posted_utc: "12:00".into(),
                }],
                selected: vec![],
            }),
        });
        assert!(
            matches!(select(&mut panel,&show),Action::Audience{show:9,generation:4,operation:AudienceOp::Answer{comment:71,model}} if model=="local-model")
        );
        // The legacy feed above had no index. A ranked group exposes only
        // the original operations and cannot grant a reply on its own.
        let feed = panel.current.as_mut().unwrap().audience.as_mut().unwrap();
        feed.pending.push(Comment {
            id: 72,
            author: "另一个读者".into(),
            body: "杯子是什么颜色?".into(),
            posted_utc: "12:01".into(),
        });
        feed.topics = Some(orange_program::team::shortlist::topics::Index {
            pending: vec![orange_program::team::shortlist::topics::Group {
                accounts: 2,
                ids: vec![71, 72],
            }],
            shortlisted: vec![],
        });
        assert!(click(&mut panel, &show, "多人同问").is_none());
        assert!(click(&mut panel, &show, "查看原文").is_none());
        assert_eq!(panel.queue.topics.opened, Some(71));
        assert!(matches!(
            select(&mut panel, &show),
            Action::Audience {
                show: 9,
                generation: 4,
                operation: AudienceOp::Answer { comment: 71, .. }
            }
        ));
        assert!(click(&mut panel, &show, "返回同问列表").is_none());
        assert!(click(&mut panel, &show, "多人同问").is_none());
        let feed = panel.current.as_mut().unwrap().audience.as_mut().unwrap();
        feed.pending.pop();
        feed.topics = None;
        let order = orange_program::team::shortlist::Order {
            revision: 3,
            ids: vec![],
        };
        panel
            .current
            .as_mut()
            .unwrap()
            .audience
            .as_mut()
            .unwrap()
            .shortlist = Some(order.clone());
        assert!(
            matches!(click(&mut panel,&show,"加入候选"),Some(Action::Audience{show:9,generation:4,operation:AudienceOp::Shortlist{comment:71,change:orange_program::team::shortlist::Change::Add,expected}}) if expected==order)
        );
        assert!(
            panel
                .current
                .as_ref()
                .unwrap()
                .audience
                .as_ref()
                .unwrap()
                .shortlist
                .as_ref()
                .unwrap()
                .ids
                .is_empty()
        );
        panel
            .current
            .as_mut()
            .unwrap()
            .audience
            .as_mut()
            .unwrap()
            .shortlist = None;
        panel
            .current
            .as_mut()
            .unwrap()
            .audience
            .as_mut()
            .unwrap()
            .selected
            .push(orange_program::team::Selection {
                comment: 54,
                cue: 99,
                can_withdraw: true,
                withdrawn: false,
                silence: None,
                operator_reply: None,
                state: "accepted".into(),
            });
        assert!(matches!(
            click(&mut panel, &show, "撤回这条选答"),
            Some(Action::Audience {
                show: 9,
                generation: 4,
                operation: AudienceOp::WithdrawAnswer {
                    comment: 54,
                    receipt: 99
                }
            })
        ));
        panel
            .current
            .as_mut()
            .unwrap()
            .audience
            .as_mut()
            .unwrap()
            .selected
            .clear();
        let mut preferred = show;
        preferred.preferred_model = Some("fixture:3b".into());
        preferred.model_state = Some(orange_program::team::preflight::ModelState::Present);
        assert!(click(&mut panel, &preferred, "填入排期模型 · fixture:3b").is_none());
        assert_eq!(panel.model, "fixture:3b");
    }
    fn with_live_console(
        prefix: &str,
        verify: impl FnOnce(&Show, Console, &dyn Fn(Action) -> Reply),
    ) {
        let url = super::super::endpoint(&std::env::var("ORANGE_TEST_TEAM_BASE").unwrap())
            .map_err(|e| e.text)
            .unwrap();
        let key = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
        let id = std::env::var(format!("{prefix}_SHOW"))
            .unwrap()
            .parse()
            .unwrap();
        let room = std::env::var(format!("{prefix}_ROOM"))
            .unwrap()
            .parse()
            .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let api = |op| {
            rt.block_on(super::super::call(url.clone(), key.clone(), op))
                .map_err(|e| e.text)
                .unwrap()
        };
        let Reply::Calendar(calendar) = api(Action::Calendar { room }) else {
            panic!("missing calendar")
        };
        let show = calendar.shows.iter().find(|s| s.id == id).unwrap();
        let Reply::Console(desk) = api(Action::Console { id }) else {
            panic!("missing console")
        };
        verify(show, desk, &api);
    }
    #[test]
    #[ignore = "requires the team retry exercise and a live publisher"]
    fn native_team_retry_wakes_one_wait() {
        use std::time::{Duration, Instant};
        with_live_console("ORANGE_RETRY", |show, desk, api| {
            let ticket: u64 = std::env::var("ORANGE_RETRY_TICKET")
                .unwrap()
                .parse()
                .unwrap();
            assert!(show.scene_digest.is_some() && !show.scene_host);
            let lane = desk
                .delivery
                .iter()
                .find(|t| t.destination == "out0")
                .unwrap();
            let offer = lane.retry.clone().expect("active ticket");
            assert_eq!(ticket, offer.wait.ticket);
            assert!(
                desk.delivery
                    .iter()
                    .filter(|d| d.destination != "out0")
                    .all(|d| d.retry.is_none())
            );
            let mut panel = Panel::default();
            panel.set(desk);
            let action = click(&mut panel, show, "立即重试").expect("retry action");
            assert!(
                matches!(&action,Action::LiveCue{generation:1,cue:LiveCue::RetryOutput{wait},..} if *wait==offer.wait)
            );
            let copy = serde_json::to_vec(&action).unwrap();
            let started = Instant::now();
            let Reply::CueQueued(queued) = api(action) else {
                panic!("retry queue")
            };
            assert_eq!(queued.requests[0].kind, "retry_output");
            assert!(
                queued
                    .delivery
                    .iter()
                    .all(|d| d.retry.as_ref().is_none_or(|r| r.wait != offer.wait))
            );
            let receipt = queued.requests[0].id;
            // A dropped HTTP reply must allow replay with the same request ID.
            let Reply::CueQueued(second) = api(serde_json::from_slice(&copy).unwrap()) else {
                panic!("idempotent replay")
            };
            assert_eq!(second.requests[0].id, receipt);
            loop {
                let Reply::Console(updated) = api(Action::Console { id: show.id }) else {
                    panic!("retry result")
                };
                let row = updated.requests.iter().find(|r| r.id == receipt).unwrap();
                match row.state.as_str() {
                    "accepted" => break,
                    "queued" | "claimed" => {}
                    state => panic!("publisher did not shorten the wait: {state}"),
                }
                assert!(started.elapsed() < Duration::from_secs(7));
                std::thread::sleep(Duration::from_millis(65));
            }
            let ack_ms = started.elapsed().as_millis();
            assert!(ack_ms < u128::from(offer.remaining_ms));
            eprintln!(
                "Team retry desk evidence {}",
                serde_json::json!({"pointer":true,"idempotent":true,"host_free":true,
                    "receipt":receipt,"ticket":ticket,"remaining_ms":offer.remaining_ms,"accepted_ms":ack_ms})
            );
        });
    }
    fn return_through_console(mute: bool) {
        with_live_console("ORANGE_FADE", |show, desk, api| {
            assert!(desk.media_return && desk.scene_control.unwrap().backup);
            assert_eq!(desk.generation, 2);
            let r = desk.media_fade.unwrap().reading;
            assert_eq!(r.current, 1_000_000);
            let mut panel = Panel::default();
            panel.set(desk);
            for label in [
                "恢复主场景…",
                "确认恢复主场景",
                "保持素材静音",
                "取消恢复",
                "恢复主场景…",
            ] {
                assert!(click(&mut panel, show, label).is_none());
            }
            if mute {
                assert!(click(&mut panel, show, "保持素材静音").is_none());
            } else {
                for label in ["从静音淡入", "100%", "1 秒"] {
                    assert!(click(&mut panel, show, label).is_none());
                }
            }
            let action = click(&mut panel, show, "确认恢复主场景").unwrap();
            let Action::LiveCue {
                generation: 2,
                cue: LiveCue::ReturnMedia { edit },
                request_id,
                ..
            } = &action
            else {
                panic!("wrong return action")
            };
            assert_eq!(
                (edit.target, edit.fade_ms),
                if mute { (0, 0) } else { (100, 1000) }
            );
            assert_eq!(
                (edit.revision, edit.scene_revision),
                (r.revision, r.scene_revision)
            );
            let retry = Action::LiveCue {
                id: show.id,
                generation: 2,
                cue: LiveCue::ReturnMedia { edit: *edit },
                request_id: request_id.clone(),
            };
            let Reply::CueQueued(next) = api(action) else {
                panic!("missing return receipt")
            };
            assert_eq!(next.requests[0].kind, "scene_switch");
            let Reply::CueQueued(second) = api(retry) else {
                panic!("retry must be safe")
            };
            assert_eq!(next.requests[0].id, second.requests[0].id);
        });
    }
    #[test]
    #[ignore = "called from the isolated team media fixture"]
    fn native_operator_fades_in_on_the_first_primary_frame() {
        return_through_console(false);
    }
    #[test]
    #[ignore = "called from the isolated team media fixture"]
    fn native_operator_keeps_media_silent_on_return() {
        return_through_console(true);
    }
    #[test]
    #[ignore = "called from the isolated team media fixture"]
    fn native_operator_restores_the_team_media_gain() {
        with_live_console("ORANGE_FADE", |show, desk, api| {
            assert_eq!(desk.generation, 2);
            assert_eq!(desk.media_fade.unwrap().reading.current, 500000);
            let mut panel = Panel::default();
            panel.set(desk);
            for label in ["团队素材音量", "恢复原音量", "半秒"] {
                assert!(click(&mut panel, show, label).is_none());
            }
            let action = click(&mut panel, show, "应用团队素材音量").unwrap();
            assert!(
                matches!(&action,Action::LiveCue{generation:2,cue:LiveCue::MediaFade{edit},..} if edit.target==100 && edit.fade_ms==500)
            );
            let Reply::CueQueued(next) = api(action) else {
                panic!("missing fade receipt")
            };
            assert_eq!(next.requests[0].kind, "media_fade");
        });
    }
    #[test]
    #[ignore = "run against the real temporary team service while its fixture show is live"]
    fn native_operator_selects_visible_question() {
        with_live_console("ORANGE_CHAT", |show, desk, api| {
            assert_eq!(desk.audience.as_ref().unwrap().pending.len(), 1);
            let mut panel = Panel {
                model: std::env::var("ORANGE_TEST_TEAM_MODEL").unwrap(),
                ..Default::default()
            };
            panel.set(desk);
            let Reply::Console(accepted) = api(select(&mut panel, show)) else {
                panic!("missing audience receipt")
            };
            assert_eq!(accepted.audience.unwrap().selected.len(), 1);
        });
    }
}
