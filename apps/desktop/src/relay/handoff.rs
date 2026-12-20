//! A separate control connection keeps takeover available even when the normal
//! manager is waiting for a slow scene to preload.
use super::{Snapshot, request};
use eframe::egui;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, Deserialize)]
pub(super) struct Status {
    pub revision: u64,
    human: bool,
    pending: bool,
    sample_48k: Option<u64>,
}
pub(super) struct Panel {
    address: SocketAddr,
    token: String,
    waiting: Option<mpsc::Receiver<io::Result<Status>>>,
    confirmed: Option<Status>,
    error: Option<String>,
}
fn set(
    address: SocketAddr,
    token: &str,
    session: &str,
    expected: u64,
    human: bool,
) -> io::Result<Status> {
    let send =
        |cmd| request(address, token, cmd)?.ok_or_else(|| io::Error::other("暂时无法连接媒体进程"));
    let ack = send(
        json!({"command":"set_handoff","session_id":session,"expected":expected,"human":human}),
    )?;
    let target = ack["revision"]
        .as_u64()
        .ok_or_else(|| io::Error::other("未收到交接请求确认"))?;
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let snap = send(json!({"command":"snapshot"}))?;
        if snap["session_id"] != session {
            return Err(io::Error::other("场次已更换"));
        }
        let status: Status =
            serde_json::from_value(snap["handoff"].clone()).map_err(io::Error::other)?;
        if status.revision >= target && !status.pending {
            return Ok(status);
        }
        if Instant::now() >= until {
            return Err(io::Error::other("尚未收到节目输出确认，请核对直播状态"));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn microphone(mix: &Value) -> &'static str {
    if mix["levels"]["mute_all"] == true {
        "全场静音中，观众听不到节目声音。"
    } else if mix["microphone"].is_null() {
        "本场未采集节目麦克风，接管不会打开麦克风。"
    } else if mix["levels"]["microphone"]["muted"] == true
        || mix["levels"]["microphone"]["percent"] == 0
    {
        "节目麦克风已静音，请在节目混音中检查。"
    } else if mix["levels"]["routes"]["stream"]["microphone"] == false
        && mix["levels"]["routes"]["recording"]["microphone"] == false
    {
        "节目麦克风未送入推流或录像，请检查音频路由。"
    } else if mix["levels"]["routes"]["stream"]["microphone"] == false {
        "麦克风未送入推流，请检查录像与监听电平。"
    } else if mix["levels"]["routes"]["recording"]["microphone"] == false {
        "麦克风未送入录像，请检查推流与监听电平。"
    } else if mix["microphone"]["state"] != "正在采集" {
        "麦克风尚未正常采集，请检查设备和输入电平。"
    } else {
        "正在采集节目麦克风，请核对输出电平。"
    }
}
impl Panel {
    pub fn new(address: SocketAddr, token: String) -> Self {
        Self {
            address,
            token,
            waiting: None,
            confirmed: None,
            error: None,
        }
    }
    pub fn reset(&mut self) {
        self.waiting = None;
        self.confirmed = None;
        self.error = None;
    }
    fn start(&mut self, ctx: egui::Context, session: String, status: Status) {
        let (tx, rx) = mpsc::channel();
        self.waiting = Some(rx);
        self.error = None;
        let address = self.address;
        let token = self.token.clone();
        std::thread::spawn(move || {
            let _ = tx.send(set(
                address,
                &token,
                &session,
                status.revision,
                !status.human,
            ));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, s: &Snapshot) -> bool {
        let (Some(session), Some(reported)) = (&s.session_id, s.handoff) else {
            return false;
        };
        if s.source != "publishing" {
            return false;
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(Ok(state)) => {
                    self.confirmed = Some(state);
                    self.waiting = None;
                }
                Ok(Err(e)) => {
                    self.error = Some(e.to_string());
                    self.waiting = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("主持交接连接中断".into());
                    self.waiting = None;
                }
            }
        }
        if self.confirmed.is_none_or(|old| {
            reported.revision > old.revision
                || (reported.revision == old.revision && !reported.pending)
        }) {
            self.confirmed = Some(reported);
        }
        let state = self.confirmed.unwrap();
        let waiting = self.waiting.is_some() || state.pending;
        let shortcut=!waiting && !state.human && !ui.ctx().wants_keyboard_input()
            && ui.input(|i|i.focused && i.events.iter().any(|e|matches!(e,
                egui::Event::Key{key:egui::Key::F7,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
        ui.group(|ui|{
            ui.horizontal_wrapped(|ui|{
                let label=if state.human {"交还角色"}else{"真人接管  F7"};
                if ui.add_enabled(!waiting,egui::Button::new(label))
                    .on_hover_text("接管会取消当前问答和插播、暂停节目单，保留原混音设置。交还后按节目单原先状态继续。")
                    .clicked() || shortcut {
                    self.start(ui.ctx().clone(),session.clone(),state);
                }
                if waiting || self.waiting.is_some() {
                    ui.spinner();
                    ui.label("正在等待节目确认交接…");
                } else if state.human {
                    ui.strong("真人已接管 · 角色停播");
                } else {
                    ui.label("角色可播报");
                }
                if !waiting && let Some(sample)=state.sample_48k {
                    ui.weak(format!("上次交接于节目 {:.2} 秒",sample as f64/48000.));
                }
            });
            if let Some(e)=&self.error {ui.colored_label(ui.visuals().error_fg_color,e);}
            if state.human || waiting || self.waiting.is_some(){
                ui.label(microphone(&s.mix));
                if let Some(t)=s.rundown["position_ms"].as_u64() {
                    ui.weak(format!("节目单暂停在本段 {:.1} 秒。原先手动暂停的段落交还后仍保持暂停。",t as f64/1000.));
                }
            }
        });
        // Never show a stale review draft after a rapid takeover and return.
        state.human
            || waiting
            || self.waiting.is_some()
            || reported.revision != state.revision
            || reported.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn f7_waits_for_output_and_never_releases_a_human_on_repeated_press() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut panel = Panel::new(address, "demo".into());
        let status = |revision, human, pending| json!({"revision":revision,"human":human,"pending":pending,"sample_48k":1920});
        let s: Snapshot = serde_json::from_value(json!({
            "session_id":"current","source":"publishing","mode":"scene","destinations":[],
            "handoff":status(0,false,false)
        }))
        .unwrap();
        let task = std::thread::spawn(move || {
            let mut messages = vec![];
            for response in [
                json!({"revision":1,"human":true}),
                json!({"session_id":"current","handoff":status(1,true,true)}),
                json!({"session_id":"current","handoff":status(1,true,false)}),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&socket).read_line(&mut line).unwrap();
                messages.push(serde_json::from_str::<Value>(&line).unwrap());
                writeln!(socket, "{response}").unwrap();
            }
            messages
        });
        let ctx = egui::Context::default();
        let frame = |panel: &mut Panel, press: bool| {
            let mut blocked = false;
            let mut input = egui::RawInput::default();
            if press {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::F7,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| blocked = panel.show(ui, &s));
            });
            blocked
        };
        assert!(frame(&mut panel, true));
        let until = Instant::now() + Duration::from_secs(4);
        while panel.waiting.is_some() {
            assert!(Instant::now() < until);
            assert!(frame(&mut panel, false));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(panel.confirmed.unwrap().human);
        assert!(frame(&mut panel, true));
        assert!(panel.waiting.is_none());
        let commands = task.join().unwrap();
        assert_eq!(
            commands[0],
            json!({"command":"set_handoff","human":true,"expected":0,"session_id":"current","token":"demo"})
        );
        assert_eq!(commands[1]["command"], "snapshot");
        assert_eq!(commands[2]["command"], "snapshot");
        panel.reset();
        assert!(!frame(&mut panel, false));
    }
    #[test]
    fn microphone_messages_distinguish_disconnected_and_muted_inputs() {
        let mut mix =
            json!({"levels":{"mute_all":false,"microphone":{"percent":80,"muted":false}}});
        assert!(microphone(&mix).contains("未采集"));
        mix["microphone"] = json!({"state":"正在采集"});
        assert!(microphone(&mix).contains("正在采集"));
        mix["levels"]["microphone"]["muted"] = json!(true);
        assert!(microphone(&mix).contains("已静音"));
        mix["levels"]["mute_all"] = json!(true);
        assert!(microphone(&mix).contains("全场静音"));
    }
}
