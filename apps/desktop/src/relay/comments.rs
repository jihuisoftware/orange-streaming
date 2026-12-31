//! A Windows room owns its collectors only while this desk is present.
//! The playout process owns the selection sequence across reconnects.
use super::{Action, Manager, Snapshot, request};
use crate::production::chat::{Desk, Presenter};
use eframe::egui;
use orange_program::materials::Catalog;
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::mpsc, time::Duration};

mod graphics;
#[cfg(test)]
mod tests;

pub(super) struct Panel {
    address: SocketAddr,
    token: String,
    active: Option<Session>,
}
struct Session {
    id: String,
    desk: Desk,
    control: Control,
    catalog_changed: bool,
    guided: crate::production::chat::guided::Panel,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.desk.release_with(|cmd| self.control.send(cmd));
    }
}

// One FIFO for submissions and removals. A quick deletion cannot overtake
// a slow selection. Only the matching local acknowledgement can authorize
// review or withdrawal, even if another desk used the same sequence number.
type Ack = (u64, u64);
enum ControlReply {
    Selection(Result<Ack, &'static str>),
    Redirect(Ack, bool),
}
struct Control {
    graphics: Option<graphics::Graphics>,
    commands: mpsc::SyncSender<Value>,
    replies: mpsc::Receiver<ControlReply>,
    accepted: Option<Ack>,
    error: Option<&'static str>,
}
impl Control {
    fn new(address: SocketAddr, token: String, session: String, scene: bool) -> Self {
        let graphics =
            scene.then(|| graphics::Graphics::new(address, token.clone(), session.clone()));
        let (commands, requests) = mpsc::sync_channel::<Value>(8);
        let (send, replies) = mpsc::channel();
        std::thread::spawn(move || {
            let mut owner: Option<Ack> = None;
            for mut cmd in requests {
                let kind = cmd["command"].as_str().unwrap_or_default();
                if kind == "renew_comment" {
                    if owner.is_some_and(|(n, g)| cmd["number"] == n && cmd["generation"] == g) {
                        cmd["session_id"] = session.clone().into();
                        let _ = request(address, &token, cmd);
                    }
                    continue;
                }
                let withdrawal = kind == "withdraw_comment";
                if kind == "take_draft" {
                    // Losing a race to model completion must not revoke our
                    // ownership of the resulting review or its withdrawal.
                    if let Some((n, g)) = owner
                        && cmd["comment"]["number"] == n
                        && cmd["generation"] == g
                        && cmd["comment"]["room_output"] == true
                    {
                        cmd["session_id"] = session.clone().into();
                        let confirmed = request(address, &token, cmd)
                            .ok()
                            .flatten()
                            .is_some_and(|response| response["draft_taken"] == g);
                        let _ = send.send(ControlReply::Redirect((n, g), confirmed));
                    }
                    continue;
                }
                if withdrawal {
                    if owner.is_none_or(|(n, _)| cmd["number"] != n) {
                        continue;
                    }
                } else if !matches!(kind, "ask" | "prepare_answer")
                    || cmd["comment"]["room_output"] != true
                {
                    continue;
                }
                let number = cmd["comment"]["number"].as_u64();
                cmd["session_id"] = session.clone().into();
                let reply = request(address, &token, cmd);
                if withdrawal {
                    if !reply.is_ok_and(|v| {
                        v.is_some_and(|ack| owner.is_some_and(|(n, _)| ack["withdrawn"] == n))
                    }) {
                        let _ = send.send(ControlReply::Selection(Err(
                            "撤回未获确认，请核对本场播报并在必要时打断。",
                        )));
                    }
                    owner = None;
                    continue;
                }
                owner = reply
                    .ok()
                    .flatten()
                    .and_then(|r| Some((number?, r["generation"].as_u64()?)));
                let _ = send.send(ControlReply::Selection(
                    owner.ok_or("选答未获确认，请核对主持、评论和线路状态。"),
                ));
            }
        });
        Self {
            graphics,
            commands,
            replies,
            accepted: None,
            error: None,
        }
    }
    fn send(&mut self, cmd: Value) -> bool {
        if cmd["command"] == "renew_comment" {
            return self
                .accepted
                .is_some_and(|(n, g)| cmd["number"] == n && cmd["generation"] == g)
                && self.commands.try_send(cmd).is_ok();
        }
        if cmd["command"] == "take_draft" {
            return self
                .accepted
                .is_some_and(|(n, g)| cmd["comment"]["number"] == n && cmd["generation"] == g)
                && self.commands.try_send(cmd).is_ok();
        }
        if matches!(
            cmd["command"].as_str(),
            Some("show_card" | "renew_card" | "hide_card")
        ) {
            return self.graphics.as_mut().is_some_and(|g| g.send(cmd));
        }
        // A removal on another channel can reference an earlier choice.
        // Do not clear the current review while the control thread ignores it.
        let relevant = cmd["command"] != "withdraw_comment"
            || self.accepted.is_none_or(|(n, _)| cmd["number"] == n);
        if self.commands.try_send(cmd).is_err() {
            return false;
        }
        if relevant {
            self.accepted = None;
            self.error = None;
        }
        true
    }
    fn tick(&mut self) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                ControlReply::Redirect(ack, confirmed) => {
                    if self.accepted == Some(ack) {
                        self.error =
                            (!confirmed).then_some("转人工未获确认，请核对当前草稿和剩余时间。");
                    }
                }
                ControlReply::Selection(Ok(ack)) => self.accepted = Some(ack),
                ControlReply::Selection(Err(e)) => {
                    self.accepted = None;
                    self.error = Some(e);
                }
            }
        }
    }
}
impl Snapshot {
    fn comment_state(&self) -> Value {
        let age = self.received.elapsed().as_millis() as u64;
        let routes=self.destinations.iter().map(|d|json!({
            "destination":d.destination,"enabled":d.enabled,"state":d.state,"connection":d.connection,
            "progress_age_ms":d.progress_age_ms.map(|n|n.saturating_add(age))
        })).collect::<Vec<_>>();
        json!({
            "session_id":self.session_id,"source":if age<3000{self.source.as_str()}else{"stale"},"mode":self.mode,
            "card":self.card,"gesture":self.gesture,
            "room_comments":self.room_comments,"comment_watch":self.room_comments["watch"],"material_qa":self.material_qa,
            "dialogue_memory":self.dialogue_memory,"mix":{"question_input":self.mix["question_input"]},
            "manual_answer_version":self.manual_answer_version,"answer_sources_version":self.answer_sources_version,
            "scene":{"version":self.scene["version"],"renderer_pid":self.scene["renderer_pid"],
                "pending":self.scene["pending"],"host_present":self.scene["host_present"]},
            "programme":{"renderer_pid":self.programme["renderer_pid"],"rendering":self.programme["rendering"],"profile":self.programme["profile"]},
            "cue":self.cue,"standby":self.standby,"handoff":self.handoff,"destinations":routes
        })
    }
    fn selection_revision(&self) -> Option<u64> {
        if self.mix["question_input"]["ticket"]
            .as_u64()
            .is_some_and(|id| id != 0)
            || self.dialogue_memory["busy"] == true
            || matches!(
                self.cue["state"].as_str(),
                Some("thinking" | "synthesizing" | "speaking" | "approved" | "awaiting_review")
            )
        {
            return None;
        }
        self.voice_state()?;
        Some(self.handoff?.revision)
    }
}
impl Panel {
    pub fn new(manager: &Manager) -> Self {
        Self {
            address: manager.address,
            token: manager.token.clone(),
            active: None,
        }
    }
    pub fn close(&mut self) {
        self.active = None;
    }
    pub fn poll(&mut self, s: Option<&Snapshot>, library: &Catalog) {
        let Some(s) = s.filter(|s| {
            s.room_comments["version"] == 1 && s.session_id.is_some() && s.source != "failed"
        }) else {
            self.close();
            return;
        };
        let id = s.session_id.as_deref().unwrap();
        if self.active.as_ref().is_none_or(|v| v.id != id) {
            self.close();
            let targets = s
                .destinations
                .iter()
                .filter_map(|d| {
                    let n = d
                        .destination
                        .strip_prefix("output-")?
                        .parse::<usize>()
                        .ok()?;
                    (d.platform.studio_comments()
                        && (1..=16).contains(&n)
                        && d.destination == format!("output-{n}"))
                    .then_some((n, d.platform))
                })
                .collect::<Vec<_>>();
            let graphics = s.mode == "scene" && s.card["room_lease"] == true;
            if targets.is_empty() && !graphics && s.material_qa["version"] != 1 {
                return;
            }
            let mut desk =
                Desk::from_platforms(targets, s.room_comments["last"].as_u64().unwrap_or(0));
            let mut catalog_changed = false;
            if let Some(hash) = s.room_comments["catalog"].as_str() {
                if library.broadcast_digest() == hash {
                    desk.bind_materials(&library.cards);
                } else {
                    catalog_changed = true;
                }
            } else if graphics {
                // A host-free scene has no remote speaker catalogue.
                // Only locally approved text can be offered for a card.
                desk.bind_materials(&library.cards);
            }
            self.active = Some(Session {
                id: id.into(),
                desk,
                control: Control::new(self.address, self.token.clone(), id.into(), graphics),
                catalog_changed,
                guided: Default::default(),
            });
        }
        let session = self.active.as_mut().unwrap();
        session.control.tick();
        if let Some(g) = &mut session.control.graphics {
            g.tick(&s.card);
        }
        session
            .desk
            .poll(&s.comment_state(), false, |cmd| session.control.send(cmd));
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        enabled: bool,
        warmed: Option<(&str, Duration)>,
    ) {
        let Some(session) = self
            .active
            .as_mut()
            .filter(|v| Some(&v.id) == s.session_id.as_ref())
        else {
            return;
        };
        session.desk.status_summary(ui);
        if let Some(error) = session.control.error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        if session.catalog_changed {
            ui.weak("房间资料与开播版本不同，本次接回不提供资料选择与快捷话术。");
        }
        let speaker = (s.manual_answer_version == Some(1)).then(|| Presenter {
            revision: if enabled {
                s.selection_revision()
            } else {
                None
            },
            warmed,
        });
        session
            .desk
            .show_with(ui, &s.comment_state(), speaker, |cmd| {
                session.control.send(cmd)
            });
    }
    pub fn materials(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        model: &str,
        enabled: bool,
    ) -> (bool, Option<Action>) {
        let Some(session) = self
            .active
            .as_mut()
            .filter(|v| Some(&v.id) == s.session_id.as_ref())
        else {
            return (false, None);
        };
        let (active, cmd) =
            session
                .guided
                .show(ui, &session.desk, &s.comment_state(), model, enabled);
        (active, cmd.map(Action::Material))
    }
    pub fn editing_card(&self) -> bool {
        self.active.as_ref().is_some_and(|v| v.desk.editing_card())
    }
    pub fn graphics(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        editor: &mut super::scenes::Editor,
    ) {
        let Some(session) = self
            .active
            .as_mut()
            .filter(|v| Some(&v.id) == s.session_id.as_ref())
        else {
            return;
        };
        let Some(control) = session.control.graphics.as_mut() else {
            return;
        };
        if let Some(error) = control.error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        session
            .desk
            .graphics_with(ui, &s.comment_state(), None, editor, |cmd| {
                control.send(cmd)
            });
    }
    pub fn card_deck(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        store: &crate::room::RoomStore,
        panel: &mut crate::production::card_deck::Panel,
    ) {
        let Some(session) = self
            .active
            .as_mut()
            .filter(|r| Some(&r.id) == s.session_id.as_ref())
        else {
            return;
        };
        let Some(graphics) = session.control.graphics.as_mut() else {
            return;
        };
        let state = s.comment_state();
        let Ok(resolution) =
            serde_json::from_value(state["programme"]["profile"]["resolution"].clone())
        else {
            return;
        };
        panel.show_with(
            ui,
            resolution,
            session.desk.card_materials(),
            Some(&state),
            session.desk.editing_card(),
            crate::production::card_deck::Output::Room {
                store,
                send: &mut |cmd| graphics.send(cmd),
            },
        );
    }
    fn answer_editor(&self, ui: &mut egui::Ui, s: &Snapshot, text: &mut String) -> bool {
        let origin = &s.cue["comment"];
        if origin.is_null() {
            return s.cue["guide"].is_null();
        }
        let Some(session) = self
            .active
            .as_ref()
            .filter(|v| Some(&v.id) == s.session_id.as_ref())
        else {
            return false;
        };
        if origin["room_output"] != true
            || !session
                .control
                .accepted
                .is_some_and(|(n, g)| origin["number"] == n && s.cue["generation"] == g)
        {
            return false;
        }
        session.desk.answer_editor(ui, &s.comment_state(), text)
    }
    pub fn review(
        &self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        id: u64,
        busy: bool,
        text: &mut String,
    ) -> Option<Action> {
        let comment = &s.cue["comment"];
        if let Some(label) = Desk::selection_label(comment) {
            ui.strong(label);
        }
        let available = s.received.elapsed() < Duration::from_secs(3)
            && s.cue["review_remaining_ms"] != 0
            && self.answer_editor(ui, s, text);
        if !available {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "等待最新选答与原评论确认。已撤回、断线或超时的回答不能批准。",
            );
        } else {
            if s.cue["draft_recovery"] == "model_error" {
                ui.strong("模型未能生成回答 · 请人工拟答或丢弃");
            } else if s.cue["draft_recovery"] == "operator" {
                ui.strong("已停止生成 · 请人工拟答或丢弃");
            } else if s.cue["manual"] == true {
                ui.strong("人工拟答 · 不调用模型");
            } else {
                ui.label("待审核回答");
            }
            if let Some(ms) = s.cue["review_remaining_ms"].as_u64() {
                ui.weak(format!("审核剩余 {} 秒", ms.div_ceil(1000)));
            }
            if !comment.is_null() && comment["target"] != 0 {
                ui.weak("批准后向所有节目目标播报，可能进入录像。不会在聊天室发帖。");
            }
            ui.add(
                egui::TextEdit::multiline(text)
                    .desired_rows(3)
                    .char_limit(2000),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy && available && !text.trim().is_empty(),
                    egui::Button::new("批准并播出"),
                )
                .clicked()
            {
                Some(Action::Review(id, Some(text.trim().into())))
            } else if ui
                .add_enabled(!busy, egui::Button::new("丢弃回答"))
                .clicked()
            {
                Some(Action::Review(id, None))
            } else {
                None
            }
        })
        .inner
    }
}
