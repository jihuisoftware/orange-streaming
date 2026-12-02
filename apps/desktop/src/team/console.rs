use eframe::egui;
use orange_program::team::{Action, AudienceFeed, AudienceOp, Console, LiveCue, Show};

#[derive(Default)]
pub struct Panel {
    viewer: crate::viewing::Editor,
    forget: bool,
    current: Option<Console>,
    text: String,
    model: String,
    review: String,
    retry: Option<(Vec<u8>, String)>,
}
impl Panel {
    pub fn id(&self) -> Option<i64> {
        self.current.as_ref().map(|c| c.show)
    }
    pub fn set(&mut self, c: Console) {
        let changed = self
            .current
            .as_ref()
            .is_none_or(|old| (old.show, old.generation) != (c.show, c.generation));
        if changed {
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
                        "sending" => "正在发送",
                        "connecting" => "连接中",
                        "waiting_keyframe" => "等待关键帧",
                        "retrying" => "重试中",
                        "stopped" => "已停止",
                        _ => "等待节目源",
                    }
                ));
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
                self.viewer.show(
                    ui,
                    &format!("{}-{}", s.id, c.generation),
                    &target.destination,
                    conn,
                    current,
                )
            });
            if let Some(check) = result.inner {
                return Some(Action::ViewerCheck {
                    id: s.id,
                    generation: c.generation,
                    check,
                });
            }
        }
        ui.label(format!(
            "执行代次 {} · 语音状态 {} · 模型请求剩余 {} 次",
            c.generation, c.state, c.remaining_calls
        ));
        if ui.button("刷新中控").clicked() {
            return Some(Action::Console { id: s.id });
        }
        ui.label("发言或问题");
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .desired_rows(2)
                .char_limit(2000),
        );
        ui.label("执行端已安装的 Ollama 模型");
        ui.text_edit_singleline(&mut self.model);
        if let Some(feed) = &c.audience
            && let Some(operation) =
                audience(ui, feed, &self.model, c.remaining_calls, &mut self.forget)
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
        let cue = cue?;
        let fingerprint = serde_json::to_vec(&(s.id, s.attempts, &cue)).unwrap();
        if self
            .retry
            .as_ref()
            .is_none_or(|(last, _)| last != &fingerprint)
        {
            self.retry = crate::secrets::token().ok().map(|key| (fingerprint, key));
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
fn audience(
    ui: &mut egui::Ui,
    feed: &AudienceFeed,
    model: &str,
    remaining: i64,
    forget: &mut bool,
) -> Option<AudienceOp> {
    let mut action = None;
    ui.group(|ui| {
        ui.strong("YouTube 观众评论");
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
                "cursor_lost" => "正在重建分页游标",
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
                "分页游标失效过 {} 次；恢复期间可能缺少评论",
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
        egui::ScrollArea::vertical()
            .id_salt("audience-queue")
            .max_height(240.)
            .show(ui, |ui| {
                for comment in &feed.pending {
                    ui.push_id(comment.id, |ui| {
                        ui.label(format!("{} · {} UTC", comment.author, comment.posted_utc));
                        ui.label(&comment.body);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !model.trim().is_empty() && remaining > 0,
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
                    });
                }
            });
        if let Some(latest) = feed.selected.first() {
            ui.label(format!(
                "最近选答 #{} · 指令 #{} · {}",
                latest.comment, latest.cue, latest.state
            ));
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::team::{Comment, Reply};
    fn select(panel: &mut Panel, show: &Show) -> Action {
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
                    && t.galley.job.text == "选中并交给角色"
                {
                    let rect = t.visual_bounding_rect().intersect(item.clip_rect);
                    if rect.is_positive() {
                        return Some(rect.center());
                    }
                }
                None
            })
            .expect("visible audience action");
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(point), button(true)]);
        draw(vec![button(false)]);
        choice.expect("operator click must create a selection")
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
    }
    #[test]
    #[ignore = "run against the real temporary team service while its fixture show is live"]
    fn native_operator_selects_visible_question() {
        let url = super::super::endpoint(&std::env::var("ORANGE_TEST_TEAM_BASE").unwrap())
            .map_err(|e| e.text)
            .unwrap();
        let key = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
        let id = std::env::var("ORANGE_CHAT_SHOW").unwrap().parse().unwrap();
        let room = std::env::var("ORANGE_CHAT_ROOM").unwrap().parse().unwrap();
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
    }
}
