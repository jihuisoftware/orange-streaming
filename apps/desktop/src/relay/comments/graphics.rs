//! A separate, bounded FIFO keeps font preparation off the moderation
//! path. A room can stay live after this desk has closed. Renew only
//! displays submitted by this particular controller.
use super::{SocketAddr, Value, json, mpsc, request};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

enum Reply {
    Shown(String),
    Hidden(String),
    Edited,
    ReadingFailed,
    Failed,
}
pub(super) struct Graphics {
    commands: mpsc::SyncSender<Value>,
    replies: mpsc::Receiver<Reply>,
    closing: Arc<AtomicBool>,
    owned: Option<String>,
    ping: Option<Instant>,
    pub error: Option<&'static str>,
}
impl Drop for Graphics {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
    }
}
impl Graphics {
    pub fn new(address: SocketAddr, token: String, session: String) -> Self {
        let (commands, requests) = mpsc::sync_channel::<Value>(8);
        let (send, replies) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let stop = closing.clone();
        std::thread::spawn(move || {
            let mut active: Option<String> = None;
            let call = |mut cmd: Value| {
                cmd["session_id"] = session.clone().into();
                request(address, &token, cmd).ok().flatten()
            };
            for cmd in requests {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let reply = match cmd["command"].as_str() {
                    Some("show_card") => {
                        let Some(id) = cmd["edit"]["id"].as_str().map(str::to_owned) else {
                            continue;
                        };
                        let reading = cmd["edit"]["read_aloud"].is_array();
                        if call(cmd).is_some_and(|v| v["card_revision"].is_u64()) {
                            active = Some(id.clone());
                            Reply::Shown(id)
                        } else if reading {
                            Reply::ReadingFailed
                        } else {
                            Reply::Failed
                        }
                    }
                    Some("edit_card_deck") => {
                        if active.as_ref().is_some_and(|id| cmd["id"] == *id)
                            && call(cmd).is_some_and(|v| v["deck_updated"] == true)
                        {
                            Reply::Edited
                        } else {
                            Reply::Failed
                        }
                    }
                    Some("renew_card") => {
                        if active.as_ref().is_some_and(|id| cmd["id"] == *id) {
                            // The next snapshot is authoritative. Never extend a
                            // lease locally on a delayed or duplicate heartbeat.
                            let _ = call(cmd);
                        }
                        continue;
                    }
                    Some("hide_card") => {
                        let Some(id) = cmd["id"].as_str().map(str::to_owned) else {
                            continue;
                        };
                        if call(cmd).is_none() {
                            Reply::Failed
                        } else {
                            if active.as_ref() == Some(&id) {
                                active = None;
                            }
                            Reply::Hidden(id)
                        }
                    }
                    _ => continue,
                };
                let _ = send.send(reply);
            }
            // Hide only our own last confirmed display. The worker also
            // expires it without a final request if the UI process crashes.
            if let Some(id) = active {
                let _ = call(json!({"command":"hide_card","id":id}));
            }
        });
        Self {
            commands,
            replies,
            closing,
            owned: None,
            ping: None,
            error: None,
        }
    }
    pub fn send(&mut self, cmd: Value) -> bool {
        self.commands.try_send(cmd).is_ok()
    }
    pub fn tick(&mut self, card: &Value) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Shown(id) => {
                    self.owned = Some(id);
                    self.ping = None;
                    self.error = None;
                }
                Reply::Edited => self.error = None,
                Reply::Hidden(id) => {
                    if self.owned.as_ref() == Some(&id) {
                        self.owned = None;
                    }
                    self.error = None;
                }
                Reply::ReadingFailed => {
                    self.error =
                        Some("未确认朗读上屏，请核对节目、普通话音色和显示时长，或减少朗读张数。")
                }
                Reply::Failed => {
                    self.error = Some("信息卡操作未获确认，请核对节目画面、评论连接和场景状态。")
                }
            }
        }
        // Moderated comments and open polls already have source-aware
        // renewals. An unconditional heartbeat would undo moderation.
        if let Some(cmd) = self.renewal(card)
            && self.send(cmd)
        {
            self.ping = Some(Instant::now());
        }
    }
    fn renewal(&self, card: &Value) -> Option<Value> {
        let id = self.owned.as_ref()?;
        if card["id"] != *id
            || card["room_lease"] != true
            || !card["origin"].is_null()
            || (card["poll"].is_object() && !card["poll"]["counts"].is_array())
            || self
                .ping
                .is_some_and(|p| p.elapsed() < Duration::from_millis(650))
        {
            return None;
        }
        Some(json!({"command":"renew_card","id":id,"issued_ms":card["now_ms"].as_u64()?}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn room_cards_renew_only_owned_manual_displays_and_closed_results() {
        let (commands, _rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::channel();
        let mut control = Graphics {
            commands,
            replies,
            closing: Arc::new(AtomicBool::new(false)),
            owned: None,
            ping: None,
            error: None,
        };
        let mut card = json!({"room_lease":true,"id":"live","now_ms":51});
        assert!(control.renewal(&card).is_none());
        tx.send(Reply::Shown("live".into())).unwrap();
        control.tick(&card);
        assert_eq!(
            _rx.try_recv().unwrap(),
            json!({"command":"renew_card","id":"live","issued_ms":51})
        );
        assert!(control.renewal(&card).is_none());
        control.ping = None;
        card["id"] = "replacement".into();
        assert!(control.renewal(&card).is_none());
        card["id"] = "live".into();
        card["origin"] = json!({"target":1,"connection":10});
        assert!(control.renewal(&card).is_none());
        card["origin"] = Value::Null;
        card["poll"] = json!({"counts":null});
        assert!(control.renewal(&card).is_none());
        card["poll"]["counts"] = json!([1, 2]);
        assert!(control.renewal(&card).is_some());
        tx.send(Reply::Hidden("live".into())).unwrap();
        control.tick(&card);
        assert!(control.renewal(&card).is_none());
    }
}
