//! A separate control connection keeps takeover available even when the normal
//! manager is waiting for a slow scene to preload.
use super::{Snapshot, request};
use crate::programme::handback::{self, Target};
use eframe::egui;
use serde::Deserialize;
#[cfg(test)]
use serde_json::Value;
use serde_json::json;
use std::{
    io,
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, Deserialize, serde::Serialize)]
pub(super) struct Status {
    pub revision: u64,
    human: bool,
    pending: bool,
    sample_48k: Option<u64>,
}
impl Status {
    pub(super) fn can_ask(self) -> bool {
        !self.human && !self.pending
    }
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
    selection: Option<Target>,
) -> io::Result<Status> {
    let send =
        |cmd| request(address, token, cmd)?.ok_or_else(|| io::Error::other("暂时无法连接媒体进程"));
    let mut command = match selection {
        Some(target) => target.command(expected),
        None => json!({"command":"set_handoff","expected":expected,"human":human}),
    };
    command["session_id"] = json!(session);
    let ack = send(command)?;
    let target = ack["revision"]
        .as_u64()
        .ok_or_else(|| io::Error::other("未收到交接请求确认"))?;
    if let Some(edit) = selection
        && (ack["human"] != !edit.play
            || Some(target) != expected.checked_add(u64::from(edit.play)))
    {
        return Err(io::Error::other("交还目标已变化，请重新核对节目单"));
    }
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

use crate::production::host::microphone;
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
    fn start(
        &mut self,
        ctx: egui::Context,
        session: String,
        status: Status,
        selection: Option<Target>,
    ) {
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
                selection,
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
                    self.start(ui.ctx().clone(),session.clone(),state,None);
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
        if state.human
            && !waiting
            && self.waiting.is_none()
            && state.revision == reported.revision
            && !reported.pending
            && s.received.elapsed() < Duration::from_secs(3)
            && let Some(target) = handback::controls(ui, &s.rundown)
        {
            self.start(ui.ctx().clone(), session.clone(), state, Some(target));
        }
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
    #[ignore = "Windows room, local Mandarin voice, packaged workers and temporary recording"]
    fn windows_room_returns_to_a_prepared_segment_after_reopening_the_controls() {
        use crate::{
            production::tests::path,
            relay::{
                Action, Mix, NativeStart, Recording, StartSource,
                live_tests::{Session, click, manager},
            },
        };
        let home = path("ORANGE_OUTPUT_TEST_HOME");
        assert_eq!(path("LOCALAPPDATA"), home);
        let dir = home.join("room-script-return");
        std::fs::create_dir(&dir).unwrap();
        let manager = manager();
        let id = crate::secrets::token().unwrap();
        let actor = "orange-duck";
        let source=StartSource::Actor(Box::new(NativeStart{
            name:"小橘".into(),opening:"欢迎来到我们的直播间。现在我们开始介绍今天的节目。".repeat(4),
            asset:orange_avatar::Asset::Builtin{id:actor.into()},
            rundown:serde_json::from_value(json!({"items":[
                {"title":"简介","text":"这个段落不会被选中。"},
                {"title":"答疑","kind":"interaction","text":"接下来我们一起回答观众提出的问题。".repeat(4)}
            ]})).unwrap(),
        }));
        let session = orange_sessions::Launch {
            id: id.clone(),
            room_id: 1,
            revision: 1,
            title: "Presenter return".into(),
            actor_key: actor.into(),
        };
        let recording: Recording = serde_json::from_value(
            json!({"directory":dir,"container":"mp4","segment_seconds":120,"canvas":"landscape"}),
        )
        .unwrap();
        manager
            .start(
                vec![],
                source,
                Some(session),
                Some(recording),
                Some(Mix::default()),
                None,
            )
            .unwrap()
            .unwrap();
        let mut run = Session(&manager, id);
        let live = run.wait(|s| {
            s.rundown["state"] == "playing"
                && s.rundown["position_ms"].as_u64().unwrap_or_default() > 900
        });
        assert_eq!(live.rundown["index"], 0);
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let new_panel = || Panel::new(manager.address, manager.token.clone());
        let mut desk = new_panel();
        let press = |d: &mut Panel, s: &Snapshot, label: &str| {
            let _: Option<()> = click(label, |events| {
                let out = ctx.run(
                    egui::RawInput {
                        events,
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            d.show(ui, s);
                        });
                    },
                );
                (out, None)
            });
        };
        press(&mut desk, &live, "真人接管");
        let held = run.wait(|s| s.handoff.is_some_and(|h| h.human && !h.pending));
        press(&mut desk, &held, "选择交还段落");
        press(&mut desk, &held, "预备第 3 段 · 答疑");
        let ready = run.wait(|s| s.rundown["handback"]["state"] == "ready");
        assert_eq!(
            ready.rundown["cursor_samples"],
            held.rundown["cursor_samples"]
        );
        assert_eq!(ready.rundown["index"], 0);
        assert_eq!(ready.rundown["handback"]["index"], 2);
        assert!(ready.handoff.unwrap().human);
        drop(desk);
        let mut desk = new_panel();
        press(&mut desk, &ready, "交还并从本段开头播出");
        let after = run.wait(|s| {
            s.handoff.is_some_and(|h| !h.human && !h.pending)
                && s.rundown["position_ms"].as_u64().unwrap_or_default() > 850
        });
        assert_eq!(after.rundown["index"], 2);
        assert_eq!(after.recording["run"], live.recording["run"]);
        assert!(after.rundown["handback"].is_null());
        let returned = after.handoff.unwrap().sample_48k.unwrap();
        let sample = after.rundown["sample_48k"].as_u64().unwrap();
        assert_eq!(
            sample + 1920 - after.rundown["cursor_samples"].as_u64().unwrap(),
            returned
        );
        run.send(Action::Stop).unwrap();
        let history =
            orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        assert_eq!(
            history
                .events
                .iter()
                .filter(|(_, _, kind, detail)| kind == "script"
                    && detail.starts_with("return_selected · 3 ·"))
                .count(),
            1
        );
        eprintln!(
            "Room return evidence {}",
            json!({"takeover":held.handoff.unwrap().sample_48k,"returned":returned,
            "held_cursor":held.rundown["cursor_samples"],"segment":3,"reopened_controls":true,"sealed_recording":true})
        );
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
