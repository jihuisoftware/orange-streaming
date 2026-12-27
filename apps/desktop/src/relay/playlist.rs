//! Room playlist transport. Keep snapshots, card renewals and emergency
//! controls responsive during card rasterization or source preparation.
#[cfg(test)]
mod tests;
use super::{Manager, Snapshot, request, scenes::Editor};
use crate::{
    production::playlist::{Control, Panel},
    room::RoomStore,
};
use eframe::egui;
use orange_program::scene::card::Spec;
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::mpsc, time::Duration};

pub(super) struct Desk {
    pub list: Panel,
    address: SocketAddr,
    token: String,
    session: Option<String>,
    waiting: Option<mpsc::Receiver<Result<(), String>>>,
    error: Option<String>,
}
impl Desk {
    pub fn new(m: &Manager) -> Self {
        Self {
            list: Default::default(),
            address: m.address,
            token: m.token.clone(),
            session: None,
            waiting: None,
            error: None,
        }
    }
    fn submit(&mut self, mut cmd: Value) {
        let Some(id) = self.session.as_ref() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.waiting = Some(rx);
        self.error = None;
        cmd["session_id"] = id.clone().into();
        let address = self.address;
        let token = self.token.clone();
        std::thread::spawn(move || {
            let kind = cmd["command"].as_str().unwrap_or_default().to_owned();
            let result = request(address, &token, cmd)
                .map_err(|e| e.to_string())
                .and_then(|r| {
                    let ok = r.is_some_and(|reply| match kind.as_str() {
                        "start_playlist" | "edit_playlist" => reply["playlist_run"].is_u64(),
                        "hide_scene_card" => reply["dismissed"] == true,
                        "mute_narration" => reply["muted"] == true,
                        _ => false,
                    });
                    if ok {
                        Ok(())
                    } else {
                        Err("未收到轮播操作确认，请检查本场状态。".into())
                    }
                });
            let _ = tx.send(result);
        });
    }
    fn poll(&mut self, id: Option<&str>) {
        if self.session.as_deref() != id {
            self.session = id.map(str::to_owned);
            self.waiting = None;
            self.error = None;
            self.list.clear_review();
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(r) => self.error = r.err(),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.error = Some("轮播控制线程已退出，请核对节目监看。".into()),
            }
            self.waiting = None;
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &Editor,
        store: &RoomStore,
        cards: &[Spec],
        live: Option<&Snapshot>,
        enabled: bool,
    ) -> bool {
        self.poll(live.and_then(|s| s.session_id.as_deref()));
        if let Some(s) = live
            && s.scene["playlist_version"] != 1
        {
            ui.weak("本场使用的媒体进程不支持房间轮播，请更新后重新开播。");
            return false;
        }
        let state = live.map(|s| {
            json!({
                "session_id":s.session_id,"source":s.source,"mode":s.mode,"scene":s.scene,
                "standby":s.standby,"host":s.host,"handoff":s.handoff,"card":s.card,
                "mix":{"levels":s.mix["levels"]},"media_fade":s.media_fade
            })
        });
        let stale = live.is_some_and(|s| s.received.elapsed() >= Duration::from_secs(3));
        let ready = enabled && !stale && self.waiting.is_none();
        let mut command = None;
        let showing = ui
            .add_enabled_ui(ready, |ui| {
                self.list.show_with(
                    ui,
                    editor,
                    state.as_ref(),
                    ready,
                    cards,
                    Control::Room {
                        store,
                        command: &mut command,
                    },
                )
            })
            .inner;
        if let Some(cmd) = command
            && ready
        {
            self.submit(cmd);
        }
        if let Some(message) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, message);
        }
        if stale {
            ui.weak("轮播状态已过期，请等待中控刷新。");
        } else if self.waiting.is_some() {
            ui.spinner();
        }
        showing || self.waiting.is_some()
    }
}
