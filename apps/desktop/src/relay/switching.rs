//! Session-scoped takes for Windows rooms. Slow media preparation runs
//! separately from snapshot polling, standby and the input mute channel.
#[cfg(test)]
mod tests;
use super::{Manager, Snapshot, request, transitions};
use crate::production::{automation, mix_memory::take, preload, transition_preview};
use eframe::egui;
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Flight {
    // Only preload and arm_scene have cancellable reservation tickets.
    slot: Option<String>,
    cancel: Arc<AtomicBool>,
    reply: mpsc::Receiver<Result<(), String>>,
}

fn accepted(kind: &str, reply: &Value, slot: Option<&str>) -> bool {
    match kind {
        "preload_scene" => slot.is_some() && reply["preloaded"].as_str() == slot,
        "release_preload" => reply["released"] == true,
        "arm_scene" => reply["armed"].is_u64(),
        "automatic_scene" | "adjust_automatic_delay" => reply["schedule_revision"].is_u64(),
        "take_scene" => reply["accepted"].is_u64(),
        _ => false,
    }
}

impl Flight {
    fn submit(address: SocketAddr, token: String, session: String, mut command: Value) -> Self {
        let (tx, reply) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let kind = command["command"].as_str().unwrap_or_default().to_owned();
        let slot = command["slot"].as_str().map(str::to_owned);
        let ticket = slot.clone();
        command["session_id"] = session.clone().into();
        std::thread::spawn(move || {
            let result = request(address, &token, command)
                .map_err(|e| e.to_string())
                .and_then(|r| {
                    if r.is_some_and(|v| accepted(&kind, &v, ticket.as_deref())) {
                        Ok(())
                    } else {
                        Err("未收到切场操作确认，请核对中控监看。".into())
                    }
                });
            // Cancellation may have arrived before the worker reserved
            // the slot. Release again after the reply, using the same ID.
            let outcome = if flag.load(Ordering::Acquire)
                && let Some(id) = ticket
            {
                request(
                    address,
                    &token,
                    json!({"command":"release_preload","session_id":session,"slot":id}),
                )
                .map_err(|e| e.to_string())
                .and_then(|r| {
                    if r.is_some_and(|v| v["released"] == true) {
                        Ok(())
                    } else {
                        Err("取消预载未获确认，请检查中控。".into())
                    }
                })
            } else {
                result
            };
            let _ = tx.send(outcome);
        });
        Self {
            slot,
            cancel,
            reply,
        }
    }
}

pub(super) struct Desk {
    address: SocketAddr,
    token: String,
    session: Option<String>,
    mix_take: take::Panel,
    preload: preload::Panel,
    automatic: automation::Panel,
    pub rehearsal: transition_preview::Preview,
    pub manual: transitions::Panel,
    loading: Option<Flight>,
    releasing: Option<Flight>,
    refresh: Option<Instant>,
    error: Option<String>,
}
impl Desk {
    pub fn new(m: &Manager) -> Self {
        Self {
            address: m.address,
            token: m.token.clone(),
            session: None,
            mix_take: Default::default(),
            preload: Default::default(),
            automatic: Default::default(),
            rehearsal: Default::default(),
            manual: Default::default(),
            loading: None,
            releasing: None,
            refresh: None,
            error: None,
        }
    }
    pub fn leave(&mut self) {
        self.automatic.clear();
        self.mix_take = Default::default();
        self.rehearsal.close();
    }
    pub fn poll(&mut self, s: Option<&Snapshot>) {
        let id = s.and_then(|v| v.session_id.as_deref());
        if id != self.session.as_deref() {
            self.session = id.map(str::to_owned);
            self.mix_take = Default::default();
            self.automatic = Default::default();
            self.preload = Default::default();
            self.loading = None;
            self.releasing = None;
            self.error = None;
            self.refresh = None;
        }
        if self
            .refresh
            .is_some_and(|at| s.is_some_and(|s| s.received >= at))
        {
            self.refresh = None;
        }
        for pending in [&mut self.loading, &mut self.releasing] {
            let Some(flight) = pending else {
                continue;
            };
            match flight.reply.try_recv() {
                Ok(Err(e)) => self.error = Some(e),
                Ok(Ok(())) => {}
                Err(mpsc::TryRecvError::Empty) => continue,
                Err(_) => self.error = Some("切场控制线程已退出，请检查中控。".into()),
            }
            *pending = None;
            // A successful socket response alone is not a fresh preview.
            self.refresh = Some(Instant::now());
        }
    }
    fn pending(&self) -> bool {
        self.loading.is_some() || self.releasing.is_some() || self.refresh.is_some()
    }
    pub fn locks_playlist(&self, s: &Snapshot) -> bool {
        self.pending()
            || self.automatic.reviewing()
            || s.scene["automatic"]["event"]["phase"] == "armed"
            || s.scene["preload"].is_object()
    }
    fn submit(&mut self, cmd: Value) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let release = cmd["command"] == "release_preload";
        if release {
            if self.releasing.is_some() {
                return;
            }
            if let Some(job) = &self.loading
                && job.slot.as_deref() == cmd["slot"].as_str()
                && job.slot.is_some()
            {
                job.cancel.store(true, Ordering::Release);
            }
        } else if self.pending() {
            return;
        }
        self.error = None;
        let work = Flight::submit(self.address, self.token.clone(), session, cmd);
        if release {
            self.releasing = Some(work);
        } else {
            self.loading = Some(work);
        }
    }
    /// The operator can cancel an in-progress load while inputs are being
    /// opened. A confirmed schedule remains owned by the programme clock.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        mut editor: Option<&mut super::scenes::Editor>,
        enabled: bool,
        previewing: bool,
    ) {
        let mut state = json!({"session_id":s.session_id,"source":s.source,"scene":s.scene,"standby":s.standby});
        let mut linked = std::mem::take(&mut self.mix_take);
        let stale = s.received.elapsed() >= Duration::from_secs(3);
        let connected = s.session_id.is_some() && s.session_id == self.session && !stale;
        let available = enabled && connected && !self.pending();
        let recalling = editor.as_mut().is_some_and(|desk| {
            desk.recent_scenes(
                ui,
                s.session_id.as_deref(),
                &s.scene,
                available
                    && !previewing
                    && !self.automatic.reviewing()
                    && s.source == "publishing"
                    && state["standby"]["pending"] == false,
            )
        });
        let preview = editor.and_then(|e| e.ready());
        let loading = self.loading.as_ref().and_then(|job| job.slot.as_deref());
        let mut outgoing = None;
        let mut control = preload::Control::Room(&mut outgoing);
        let armed = self.automatic.active(ui, &mut control, &state, available);
        if armed {
            self.preload = Default::default();
        } else if s.scene["playlist"]["active"] == true {
            self.preload = Default::default();
            self.automatic.clear();
        } else {
            let compatible =
                preview.is_none_or(|p| p.host().is_none_or(|key| s.host["digest"] == key));
            let can_prepare = available
                && compatible
                && s.scene["pending"] == false
                && state["standby"]["pending"] == false;
            let take = ui
                .add_enabled_ui(connected && self.releasing.is_none(), |ui| {
                    self.preload
                        .show(ui, &mut control, &state, loading, preview, can_prepare)
                })
                .inner;
            if !matches!(take, preload::Take::Loaded(_)) || !can_prepare {
                self.automatic.clear();
            }
            if !compatible {
                ui.label("本场未预留这个版本的形象，请使用本场绑定的角色或下场再切入。");
            } else if let Some(draft) = preview {
                let manual = can_prepare
                    && !matches!(take, preload::Take::Disabled)
                    && !self.automatic.reviewing();
                if matches!(take, preload::Take::Loaded(_)) {
                    state["mix"] = s.mix.clone();
                }
                let decision = linked.controls(
                    ui,
                    &state,
                    draft,
                    &take,
                    &mut self.manual,
                    take::Controls {
                        manual,
                        supported: s.scene.get("transition").is_some(),
                        label: "切到直播",
                        allow_key: !previewing && !recalling,
                        allow_mix: !previewing && !recalling,
                    },
                );
                self.mix_take = linked;
                if let Some(cmd) = decision.command {
                    control.send(cmd);
                } else if can_prepare
                    && !previewing
                    && !recalling
                    && !decision.occupied
                    && state["standby"]["active"] == false
                    && let preload::Take::Loaded(id) = take
                {
                    self.automatic.schedule(
                        ui,
                        &mut control,
                        &state,
                        draft,
                        &id,
                        self.manual.selected(),
                    );
                }
            }
        }
        if let Some(command) = outgoing {
            self.submit(command);
        }
        if stale {
            ui.weak("场景状态已过期，请等待中控刷新。");
        } else if self.pending() {
            ui.spinner();
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }
}
