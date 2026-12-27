//! Session-scoped live device selection. No device name is sent to the worker.
use eframe::egui;
use orange_capture::audio::{self, Devices, Kind};
use orange_program::mix::Levels;
use serde_json::{Value, json};
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct Panel {
    session: String,
    version: u64,
    scan: Option<(Kind, mpsc::Receiver<Result<Devices, &'static str>>)>,
    choices: Option<(Kind, Devices)>,
    selected: Option<(Kind, (String, String))>,
    error: Option<&'static str>,
}
pub(crate) enum Request {
    Change(u64, Kind, Option<String>),
    Cancel(u64),
}
impl Request {
    pub fn command(self) -> Value {
        match self {
            Self::Change(expected, kind, device) => {
                json!({"command":"switch_audio_input","expected":expected,
                "input":if kind==Kind::Microphone{"microphone"}else{"system"},"device":device})
            }
            Self::Cancel(expected) => json!({"command":"cancel_audio_input","expected":expected}),
        }
    }
}
fn label(kind: Kind) -> &'static str {
    if kind == Kind::Microphone {
        "麦克风"
    } else {
        "系统声音"
    }
}
fn sends(l: Levels, kind: Kind) -> String {
    let mic = kind == Kind::Microphone;
    let f = if mic { l.microphone } else { l.system };
    let routes = [
        ("推流", l.routes.stream),
        ("录制", l.routes.recording),
        ("监听", l.routes.monitor),
    ]
    .into_iter()
    .filter_map(|(name, c)| if mic { c.microphone } else { c.system }.then_some(name))
    .collect::<Vec<_>>();
    let dest = if routes.is_empty() {
        "未送出".to_string()
    } else {
        routes.join("、")
    };
    let gain = if l.mute_all || f.gain() == 0 {
        "静音".to_owned()
    } else {
        format!("音量 {}%", f.percent)
    };
    format!("沿用本场设置 · {gain} · {dest}")
}
impl Panel {
    fn read(&mut self, ctx: egui::Context, kind: Kind) {
        let (tx, rx) = mpsc::channel();
        self.scan = Some((kind, rx));
        self.choices = None;
        self.selected = None;
        self.error = None;
        std::thread::spawn(move || {
            let _ = tx.send(audio::devices(kind));
            ctx.request_repaint();
        });
    }
    fn poll(&mut self) {
        let Some((kind, rx)) = self.scan.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(devices)) if !devices.is_empty() => self.choices = Some((kind, devices)),
            Err(mpsc::TryRecvError::Empty) => self.scan = Some((kind, rx)),
            _ => self.error = Some("未找到该类设备，请检查连接与权限。"),
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        mix: &Value,
        preview: Option<[Option<(String, String)>; 2]>,
    ) -> Option<Request> {
        if mix["switchable"] != true {
            return None;
        }
        let version = mix["version"].as_u64()?;
        let levels: Levels = serde_json::from_value(mix["levels"].clone()).ok()?;
        if session != self.session || self.version != version {
            *self = Self {
                session: session.into(),
                version,
                ..Self::default()
            };
        }
        let change = &mix["input_change"];
        let input = if change["input"] == "system" {
            "系统声音"
        } else {
            "麦克风"
        };
        match change["state"].as_str() {
            Some("pending") => {
                let cancel = ui
                    .horizontal_wrapped(|ui| {
                        ui.label(format!("正在检查新{input}，原输入保持不变…"));
                        ui.button("取消切换").clicked()
                    })
                    .inner;
                return cancel.then_some(Request::Cancel(version));
            }
            Some("timeout" | "unavailable") => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("未收到新{input}的有效音频，保留原输入。请检查权限或设备后重试。"),
                );
            }
            Some("cancelled") => {
                ui.label("已取消音频输入切换。");
            }
            Some("connected") => {
                ui.label(format!("本场已接入{input}。"));
            }
            Some("disconnected") => {
                ui.label(format!("本场已断开{input}。"));
            }
            _ => {}
        }
        if mix["applied_version"] != version {
            return None;
        }
        self.poll();
        let mut action = None;
        ui.collapsing("切换播出音频设备", |ui| {
            let monitored = mix["monitor_attached"] == true;
            for (i, (kind, key)) in [(Kind::Microphone, "microphone"), (Kind::System, "system")]
                .into_iter()
                .enumerate()
            {
                ui.horizontal_wrapped(|ui| {
                    let title = label(kind);
                    ui.strong(title);
                    let allowed = kind != Kind::System || !monitored;
                    if let Some(devices) = &preview {
                        if let Some(device) = &devices[i] {
                            if ui
                                .add_enabled(
                                    allowed,
                                    egui::Button::new(format!("选用预览 · {}", device.1)),
                                )
                                .clicked()
                            {
                                self.selected = Some((kind, device.clone()));
                            }
                        } else {
                            ui.weak("可在调音台先连接预览设备");
                        }
                    } else if ui
                        .add_enabled(
                            allowed && self.scan.is_none(),
                            egui::Button::new(format!("读取{title}设备")),
                        )
                        .clicked()
                    {
                        self.read(ui.ctx().clone(), kind);
                    }
                    if !mix[key].is_null() && ui.button(format!("断开本场{title}")).clicked() {
                        action = Some(Request::Change(version, kind, None));
                    }
                });
            }
            if monitored {
                ui.weak("更换系统声音前请先关闭节目监听，避免监听回声。");
            }
            if self.scan.is_some() {
                ui.spinner();
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            }
            if let Some((kind, devices)) = &self.choices {
                for (index, device) in devices.iter().enumerate() {
                    if ui
                        .button(format!("{} {} · {}", label(*kind), index + 1, device.1))
                        .clicked()
                    {
                        self.selected = Some((*kind, device.clone()));
                    }
                }
            }
            if let Some((kind, device)) = &self.selected {
                let index = usize::from(*kind == Kind::System);
                if (*kind == Kind::System && monitored)
                    || preview
                        .as_ref()
                        .is_some_and(|v| v[index].as_ref() != Some(device))
                {
                    self.selected = None;
                    return;
                }
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("确认后将采集{} · {}", label(*kind), device.1),
                );
                ui.label(sends(levels, *kind));
                if let Some(s) = super::input_mute::status(mix)
                    && if *kind == Kind::Microphone {
                        s.locks().microphone
                    } else {
                        s.locks().system
                    }
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "输入已锁定静音，换设备后仍保持静音。",
                    );
                }
                if *kind == Kind::System {
                    ui.weak("可能包含其他应用、通话和通知。");
                }
                if ui.button("确认接入本场").clicked() {
                    action = Some(Request::Change(version, *kind, Some(device.0.clone())));
                }
                if ui.button("取消选择").clicked() {
                    self.selected = None;
                    self.choices = None;
                }
            }
        });
        if action.is_some() {
            self.selected = None;
            self.choices = None;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2};

    fn draw(
        ctx: &egui::Context,
        panel: &mut Panel,
        mix: &Value,
        events: Vec<Event>,
        preview: bool,
    ) -> (egui::FullOutput, Option<Value>) {
        let mut cmd = None;
        let out = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let devices =
                        preview.then(|| [Some(("local-id".into(), "预览麦克风".into())), None]);
                    if let Some(request) = panel.show(ui, "session", mix, devices) {
                        cmd = Some(request.command());
                    }
                });
            },
        );
        (out, cmd)
    }
    fn click(
        ctx: &egui::Context,
        panel: &mut Panel,
        mix: &Value,
        button: &str,
        preview: bool,
    ) -> Option<Value> {
        let _ = draw(ctx, panel, mix, vec![], preview);
        let (out, cmd) = draw(ctx, panel, mix, vec![], preview);
        assert!(cmd.is_none());
        let pos: Pos2 = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == button
                {
                    Some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("missing control {button}"));
        let event = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = draw(
            ctx,
            panel,
            mix,
            vec![Event::PointerMoved(pos), event(true)],
            preview,
        );
        draw(ctx, panel, mix, vec![event(false)], preview).1
    }

    #[test]
    fn device_edit_requires_fresh_confirmation_and_binds_one_port() {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut panel = Panel::default();
        let mut mix =
            json!({"version":2,"applied_version":2,"levels":Levels::default(),"switchable":true});
        assert!(click(&ctx, &mut panel, &mix, "切换播出音频设备", true).is_none());
        assert!(click(&ctx, &mut panel, &mix, "选用预览 · 预览麦克风", true).is_none());
        assert!(panel.selected.is_some());
        mix["version"] = json!(3);
        mix["applied_version"] = json!(3);
        let _ = draw(&ctx, &mut panel, &mix, vec![], true);
        assert!(panel.selected.is_none());
        assert!(click(&ctx, &mut panel, &mix, "选用预览 · 预览麦克风", true).is_none());
        let cmd = click(&ctx, &mut panel, &mix, "确认接入本场", true).unwrap();
        assert_eq!(
            cmd,
            json!({"command":"switch_audio_input","expected":3,"input":"microphone","device":"local-id"})
        );
        mix["version"] = json!(4);
        mix["input_change"] = json!({"state":"pending","input":"microphone"});
        assert_eq!(
            click(&ctx, &mut panel, &mix, "取消切换", true).unwrap(),
            json!({"command":"cancel_audio_input","expected":4})
        );
        mix["version"] = json!(5);
        mix["applied_version"] = json!(5);
        mix["input_change"] = Value::Null;
        mix["system"] = json!({"state":"ready"});
        let cmd = click(&ctx, &mut panel, &mix, "断开本场系统声音", false).unwrap();
        assert_eq!(
            cmd,
            json!({"command":"switch_audio_input","expected":5,"input":"system","device":null})
        );
    }
}
