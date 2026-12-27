//! Windows rooms share the studio's capture, interruption and release
//! checks. Keep the room session and presenter identity on every request.
use super::{Manager, Snapshot};
use crate::production::{
    host::{Questions, VoiceRoute},
    worker::QuestionChannel,
};
use eframe::egui;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};

#[cfg(test)]
mod tests;

pub(super) struct Panel {
    addr: SocketAddr,
    token: String,
    voice: Questions,
}
impl Snapshot {
    pub(super) fn voice_state(&self) -> Option<Value> {
        if self.source != "publishing"
            || self.received.elapsed() >= Duration::from_secs(3)
            || !matches!(self.mode.as_str(), "native" | "scene")
            || self.standby?.clock_gate().is_none()
            || self.cue["state"] == "awaiting_review"
        {
            return None;
        }
        let renderer = if self.mode == "native" {
            if self.programme["rendering"] != true {
                return None;
            }
            self.programme["renderer_pid"].as_u64()?
        } else {
            if self.scene["pending"] != false || self.scene["host_present"] != true {
                return None;
            }
            self.scene["renderer_pid"].as_u64()?
        };
        if renderer == 0 || !self.handoff?.can_ask() {
            return None;
        }
        // Only expose the fields needed by the shared dictation controller.
        // An older room worker may have the studio-only ticket field.
        let capable = self.voice_input["version"] == 1;
        Some(json!({
            "source":self.source,"session_id":self.session_id.as_deref()?,
            "mode":self.mode,"voice_input":self.voice_input,
            "handoff":self.handoff,"standby":self.standby,
            "programme":{"rendering":self.programme["rendering"],"renderer_pid":renderer},
            "scene":{"version":self.scene["version"],"renderer_pid":renderer,
                "host_present":self.scene["host_present"],"pending":self.scene["pending"]},
            "cue":{"generation":self.cue["generation"],"state":self.cue["state"],"silenced":self.cue["silenced"]},
            "rundown":{"state":self.rundown["state"]},
            "dialogue_memory":self.dialogue_memory,
            "mix":{"version":self.mix["version"],"switchable":self.mix["switchable"],
                "input_mute":self.mix["input_mute"],
                "question_input":capable.then_some(&self.mix["question_input"])}
        }))
    }
}
impl Panel {
    pub fn new(manager: &Manager) -> Self {
        Self {
            addr: manager.address,
            token: manager.token.clone(),
            voice: Questions::default(),
        }
    }
    pub fn cancel(&mut self) {
        self.voice.close();
    }
    /// Keep the chosen model and release policy while the manager sends a
    /// command. Leaving this view clears automatic submission.
    pub fn drop_capture(&mut self) {
        self.voice.cancel();
    }
    pub fn listening(&self) -> bool {
        self.voice.monitoring_pause()
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        model: &str,
        target: &mut String,
    ) -> Option<Value> {
        let Some(state) = s.voice_state() else {
            self.cancel();
            ui.weak(if s.cue["state"] == "awaiting_review" {
                "请先批准或丢弃待审回答。"
            } else {
                "等待本场主持与音频状态就绪。"
            });
            return None;
        };
        self.voice.guard(ui.ctx(), Some(&state));
        if !ui.is_enabled() || ui.input(|i| !i.focused) {
            self.cancel();
            return None;
        }
        let session = s.session_id.as_deref()?;
        let route = |empty: bool| {
            let review = s.voice_input["review"].as_bool()?;
            (s.voice_input["version"] == 1 && empty && !model.trim().is_empty()).then(|| {
                VoiceRoute {
                    model: model.trim().to_owned(),
                    review,
                    audience: false,
                }
            })
        };
        self.voice.mode(ui, route(target.is_empty()));
        self.voice.show(
            ui,
            &state,
            target,
            Some(QuestionChannel::Room {
                addr: self.addr,
                token: &self.token,
                session,
            }),
        );
        if self.listening() {
            ui.weak("提问期间暂停本机节目监听。");
        }
        if let (Some(n), Some(ms), Some(total)) = (
            s.dictation_timing["generation"].as_u64(),
            s.dictation_timing["transcription_ms"].as_u64(),
            s.dictation_timing["onset_ms"].as_u64(),
        ) {
            let review = if s.dictation_timing["reviewed"] == true {
                "（含人工审核）"
            } else {
                ""
            };
            ui.weak(format!(
                "松键提问 #{n} · 转写 {ms} ms · 节目首音 {total} ms{review}"
            ));
        }
        self.voice.submission(&state, route(target.is_empty()))
    }
}
