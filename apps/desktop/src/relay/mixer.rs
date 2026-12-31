#[cfg(test)]
mod picture;
use super::{Action, Snapshot, Source};
use eframe::egui;
use orange_capture::audio::{self, Devices, Kind};
use orange_program::mix::{Channels, Effects, Fader, Levels, MAX_MS, Meter, Mix, Routes};
use serde_json::Value;
use std::sync::mpsc;

#[derive(Default)]
struct Picker {
    selected: Option<(String, String)>,
    choices: Devices,
    reading: Option<mpsc::Receiver<Result<Devices, &'static str>>>,
    error: Option<&'static str>,
}
impl Picker {
    fn show(&mut self, ui: &mut egui::Ui, kind: Kind, label: &str, fader: &mut Fader) {
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(result) => {
                    self.reading = None;
                    match result {
                        Ok(devices) => {
                            self.choices = devices;
                            self.error = if self.choices.is_empty() {
                                Some("未找到可用设备")
                            } else {
                                None
                            };
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.reading = None;
                    self.error = Some("设备读取中断");
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.push_id(label, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                if ui
                    .add_enabled(self.reading.is_none(), egui::Button::new("读取设备"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    self.reading = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(audio::devices(kind));
                        ctx.request_repaint();
                    });
                }
                egui::ComboBox::from_id_salt("device")
                    .selected_text(self.selected.as_ref().map_or("关闭", |d| d.1.as_str()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.selected, None, "关闭");
                        for (i, device) in self.choices.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected,
                                Some(device.clone()),
                                format!("{}. {}", i + 1, device.1),
                            );
                        }
                    });
                if let Some(e) = self.error {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            });
            if self.selected.is_some() {
                controls(ui, label, fader, None);
            }
        });
    }
}
#[derive(Default)]
pub(super) struct Panel {
    input_mute: crate::production::input_mute::Panel,
    memory: crate::production::mix_memory::Panel,
    inputs: crate::production::inputs::Panel,
    mic: Picker,
    system: Picker,
    levels: Levels,
    editing: Option<(String, u64, Levels)>,
}
impl Panel {
    pub fn selection(&self) -> Mix {
        Mix {
            microphone: self.mic.selected.as_ref().map(|d| d.0.clone()),
            system: self.system.selected.as_ref().map(|d| d.0.clone()),
            levels: self.levels,
        }
    }
    pub fn take(&mut self) -> Mix {
        self.editing = None;
        Mix {
            microphone: self.mic.selected.take().map(|d| d.0),
            system: self.system.selected.take().map(|d| d.0),
            levels: std::mem::take(&mut self.levels),
        }
    }
    pub fn setup(&mut self, ui: &mut egui::Ui, source: Source) {
        ui.collapsing("节目混音 · 麦克风与系统声音",|ui|{
            ui.label("选择设备后，开始本场时采集声音。仅用于语音提问的麦克风请保持关闭。系统声音包括所选播放设备上的其他应用和通知。");
            if source==Source::Scene {
                scene_controls(ui,&mut self.levels,None,true);
            } else {
                controls(ui,"节目原声",&mut self.levels.programme,None);
            }
            self.mic.show(ui,Kind::Microphone,"麦克风",&mut self.levels.microphone);
            self.system.show(ui,Kind::System,"系统声音",&mut self.levels.system);
            routing(ui,&mut self.levels.routes,source,self.mic.selected.is_some(),self.system.selected.is_some());
            processing(ui,&mut self.levels.effects,source,self.mic.selected.is_some(),self.system.selected.is_some());
            crate::compression::controls(ui,&mut self.levels.effects,source!=Source::Pattern);
            crate::compression::equalizer::controls(ui,&mut self.levels.effects,source!=Source::Pattern);
        });
        for (title, picker) in [("麦克风", &self.mic), ("系统声音", &self.system)] {
            if let Some((_, name)) = &picker.selected {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("本场将采集{title} · {name}"),
                );
            }
        }
    }
    pub fn live(&mut self, ui: &mut egui::Ui, s: &Snapshot, busy: bool) -> Option<Action> {
        let version = s.mix["version"].as_u64()?;
        let id = s.session_id.as_ref()?;
        if let Some(edit) = crate::production::dashboard::silence::controls(
            ui,
            &s.mix,
            !busy
                && s.source == "publishing"
                && s.received.elapsed() < std::time::Duration::from_secs(3),
        ) {
            return Some(Action::SilenceWatch(edit));
        }
        if let Some(edit) = crate::production::dashboard::picture::controls(
            ui,
            &s.mix,
            !busy
                && s.source == "publishing"
                && s.received.elapsed() < std::time::Duration::from_secs(3),
        ) {
            return Some(Action::PictureWatch(edit));
        }
        let levels: Levels = serde_json::from_value(s.mix["levels"].clone()).ok()?;
        let separate = s.mix["outputs"].is_object();
        let meter: Meter = serde_json::from_value(if separate && s.destinations.is_empty() {
            s.mix["outputs"]["recording"].clone()
        } else {
            s.mix["meter"].clone()
        })
        .ok()?;
        if self
            .editing
            .as_ref()
            .is_none_or(|(sid, v, _)| sid != id || *v != version)
        {
            self.editing = Some((id.clone(), version, levels));
        }
        let draft = &mut self.editing.as_mut()?.2;
        let mut action = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("节目混音");
                if !separate {
                    output_meter(ui, meter);
                }
                let button = if levels.mute_all {
                    "解除全场静音"
                } else {
                    "全场静音"
                };
                if ui.add_enabled(!busy, egui::Button::new(button)).clicked() {
                    action = Some(Action::SetLevels(
                        version,
                        Levels {
                            mute_all: !levels.mute_all,
                            ..levels
                        },
                    ));
                }
                if levels.mute_all {
                    ui.colored_label(ui.visuals().warn_fg_color, "节目输出已静音");
                }
            });
            if let Some(edit) = self.memory.show(
                ui,
                id,
                &s.mix,
                s.standby.and_then(super::standby::Status::clock_gate),
                !busy
                    && *draft == levels
                    && s.source == "publishing"
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::MixMemory(edit));
            }
            if s.source == "publishing"
                && let Some(edit) = self.input_mute.show(
                    ui,
                    id,
                    &s.mix,
                    s.standby.and_then(super::standby::Status::clock_gate),
                    !busy && s.received.elapsed() < std::time::Duration::from_secs(3),
                    false,
                )
            {
                action = Some(Action::InputMute(edit));
            }
            if separate {
                ui.horizontal_wrapped(|ui| {
                    for (key, name) in [
                        ("stream", "推流"),
                        ("recording", "录像"),
                        ("monitor", "监听"),
                    ] {
                        if let Ok(m) = serde_json::from_value(s.mix["outputs"][key].clone()) {
                            ui.horizontal(|ui| {
                                ui.label(name);
                                output_meter(ui, m);
                            });
                        }
                    }
                });
                crate::loudness::live(ui, &s.mix["outputs"]);
                if levels.routes.stream != levels.routes.recording
                    || levels.routes.monitor != levels.routes.stream
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "各路声音选择不同，请核对下方音频路由。",
                    );
                }
            }
            if s.mode == "scene" && s.mix["meter"]["presenter"].is_number() {
                scene_controls(ui, draft, Some(meter), s.mix["custom_ducking"] == true);
                crate::ducking::live_detector(ui, &s.mix, levels);
            } else {
                controls(ui, "节目原声", &mut draft.programme, Some(meter.programme));
            }
            for (key, name, fader, level) in [
                (
                    "microphone",
                    "麦克风",
                    &mut draft.microphone,
                    meter.microphone,
                ),
                ("system", "系统声音", &mut draft.system, meter.system),
            ] {
                if !s.mix[key].is_null() {
                    controls(ui, name, fader, Some(level));
                    health(ui, &s.mix[key]);
                }
            }
            if !s.mix["microphone"].is_null() || !s.mix["system"].is_null() {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("停止本场麦克风和系统采集"))
                        .clicked()
                    {
                        action = Some(Action::DisconnectAudioInputs);
                    }
                    ui.weak("静音仍采集，断开后将停止本场对应输入。");
                });
            }
            if s.mix["meter"]["limit_reduction_percent"].is_number() {
                if meter.mic_reduction_percent > 0 {
                    ui.weak(format!(
                        "麦克风降噪 · 当前降低 {}%",
                        meter.mic_reduction_percent
                    ));
                }
                let source = match s.mode.as_str() {
                    "native" => Source::Actor,
                    "scene" => Source::Scene,
                    _ => Source::Pattern,
                };
                if separate {
                    routing(
                        ui,
                        &mut draft.routes,
                        source,
                        !s.mix["microphone"].is_null(),
                        !s.mix["system"].is_null(),
                    );
                }
                processing(
                    ui,
                    &mut draft.effects,
                    source,
                    !s.mix["microphone"].is_null(),
                    !s.mix["system"].is_null(),
                );
                if s.mix["speech_compression"] == 1 {
                    crate::compression::controls(ui, &mut draft.effects, source != Source::Pattern);
                }
                if s.mix["speech_eq"] == 1 {
                    crate::compression::equalizer::controls(
                        ui,
                        &mut draft.effects,
                        source != Source::Pattern,
                    );
                }
            }
            if let Some(request) = ui
                .add_enabled_ui(!busy && *draft == levels, |ui| {
                    self.inputs.show(ui, id, &s.mix, None)
                })
                .inner
            {
                action = Some(Action::SwitchInput(request));
            }
            if *draft != levels {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("应用混音"))
                        .clicked()
                    {
                        action = Some(Action::SetLevels(version, *draft));
                    }
                    if ui.button("撤销调整").clicked() {
                        *draft = levels;
                    }
                });
            }
        });
        action
    }
}

fn output_meter(ui: &mut egui::Ui, meter: Meter) {
    peak(ui, meter.output);
    crate::ducking::meter(ui, meter);
    crate::compression::meter(ui, meter);
    if meter.clipped {
        ui.colored_label(ui.visuals().error_fg_color, "削波，请降低增益");
    }
    if meter.limit_reduction_percent > 0 {
        ui.label(format!("限幅降低 {}%", meter.limit_reduction_percent));
    }
}

fn routing(ui: &mut egui::Ui, routes: &mut Routes, source: Source, mic: bool, system: bool) {
    egui::CollapsingHeader::new("音频路由 · 推流、录像与监听")
        .default_open(*routes!=Routes::default())
        .show(ui,|ui|{
            ui.label("勾选要送往各处的声音。音量和静音对三列都生效，字幕与画面不随之隐藏。");
            egui::Grid::new("audio-sends").num_columns(5).striped(true).spacing([22.,6.]).show(ui,|ui|{
                for heading in ["来源","推流","录像","监听","快速选择"] {ui.strong(heading);}
                ui.end_row();
                let first=match source {
                    Source::Scene=>"素材与测试音",
                    Source::Actor=>"角色语音",
                    _=>"节目原声",
                };
                type Lane=fn(&mut Channels)->&mut bool;
                let rows:[(&str,bool,Lane);4]=[
                    (first,true,|c|&mut c.programme),
                    ("角色语音",source==Source::Scene,|c|&mut c.presenter),
                    ("麦克风",mic,|c|&mut c.microphone),
                    ("系统声音",system,|c|&mut c.system),
                ];
                for (name,show,lane) in rows {
                    if !show {continue;}
                    ui.label(name);
                    for (dest,col) in [("推流",&mut routes.stream),("录像",&mut routes.recording),("监听",&mut routes.monitor)]{
                        ui.checkbox(lane(col),"").on_hover_text(format!("{name} → {dest}"));
                    }
                    if ui.small_button(format!("只听{name}")).clicked(){
                        routes.monitor=Channels{programme:false,presenter:false,microphone:false,system:false};
                        *lane(&mut routes.monitor)=true;
                    }
                    ui.end_row();
                }
            });
            ui.horizontal_wrapped(|ui|{
                if ui.button("监听选用推流音轨").clicked(){routes.monitor=routes.stream;}
                if ui.button("监听选用录像音轨").clicked(){routes.monitor=routes.recording;}
            });
            ui.weak("电平显示混音结果，不代表正在发送、录像或播放。监听还需点击「开启节目监听」。取消勾选不会停止设备采集。");
        });
}

fn processing(ui: &mut egui::Ui, fx: &mut Effects, source: Source, mic: bool, system: bool) {
    ui.collapsing("降噪、限幅与音画同步",|ui|{
        if mic {
            let mut enabled=fx.noise_floor_db.is_some();
            if ui.checkbox(&mut enabled,"麦克风基础降噪").changed(){
                fx.noise_floor_db=enabled.then_some(-45);
            }
            if let Some(db)=&mut fx.noise_floor_db {
                ui.add(egui::Slider::new(db,-65..=-25).text("降噪阈值").suffix(" dBFS"));
                ui.weak("过滤低频震动，减弱说话间隙的底噪。轻声说话被削弱时，请调低阈值。");
            }
        }
        let mut enabled=fx.ceiling_db.is_some();
        if ui.checkbox(&mut enabled,"节目输出限幅").changed() {
            fx.ceiling_db=enabled.then_some(-3);
        }
        if let Some(db)=&mut fx.ceiling_db {
            ui.add(egui::Slider::new(db,-18..=-1).text("峰值上限").suffix(" dBFS"));
            ui.weak("在编码前限制混音峰值。若持续触发，请调低各路音量。");
        }
        ui.separator();
        ui.label("声音早于画面时，增加对应音轨的延迟。");
        let mut delay=|label:&str,value:&mut u16|{
            ui.horizontal(|ui|{
                ui.label(label);
                ui.add(egui::DragValue::new(value).range(0..=MAX_MS).suffix(" ms"));
            });
        };
        if source!=Source::Actor {delay("素材与测试音",&mut fx.media_ms);}
        if source==Source::Pattern {delay("测试画面",&mut fx.test_video_ms);}
        if source!=Source::Pattern {delay("角色语音",&mut fx.presenter_ms);}
        if mic {delay("麦克风",&mut fx.mic_ms);}
        if system {delay("系统声音",&mut fx.system_ms);}
        if source==Source::Pattern{ui.weak("声音落后时可延后测试画面。打开同步提示音并录制 10 秒以上的 MP4，结束后可在场次记录中检测。");}
        if source==Source::Scene{ui.weak("声音落后时可在场景制作中单独设置摄像头、窗口和显示器图层的画面延迟。");}
        ui.weak("延迟范围 0–1000 ms。角色从下一轮播报或节目段开始生效。其他音轨调整时会清空该路缓存，可能短暂静音。");
        if ui.button("重置音频处理").clicked() {*fx=Effects::default();}
    });
}
fn scene_controls(ui: &mut egui::Ui, levels: &mut Levels, meter: Option<Meter>, supported: bool) {
    controls(
        ui,
        "素材与测试音",
        &mut levels.programme,
        meter.map(|m| m.programme),
    );
    controls(
        ui,
        "角色语音",
        &mut levels.presenter,
        meter.map(|m| m.presenter),
    );
    crate::ducking::controls(ui, levels, supported);
}
fn controls(ui: &mut egui::Ui, name: &str, level: &mut Fader, value: Option<u16>) {
    ui.push_id(name, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(name);
            ui.add(egui::Slider::new(&mut level.percent, 0..=150).suffix(" %"));
            ui.checkbox(&mut level.muted, "静音");
            if let Some(v) = value {
                peak(ui, v);
            }
        });
    });
}
fn peak(ui: &mut egui::Ui, value: u16) {
    let db = 20. * (f32::from(value.max(1)) / 32768.).log10();
    let label = if value == 0 {
        "静音".into()
    } else {
        format!("{db:.1} dBFS")
    };
    ui.add(
        egui::ProgressBar::new(((db + 60.) / 60.).clamp(0., 1.))
            .desired_width(115.)
            .text(label),
    );
}
fn health(ui: &mut egui::Ui, track: &Value) {
    crate::production::dashboard::input_health(ui, track);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "packaged Windows worker, isolated room and two local receivers"]
    fn room_silence_watch_ignores_a_paused_recorder_and_suspends_during_cover() {
        use crate::{
            production::tests::{finish, path},
            relay::{
                Scene,
                live_tests::{click, local_scene, manager},
                request,
            },
        };
        use orange_program::mix::silence::{Bus, Edit};
        let folder = path("ORANGE_OUTPUT_TEST_HOME").join("room-silence");
        std::fs::create_dir(&folder).unwrap();
        let manager = manager();
        let mut scene = Scene::new(1, "Silence".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        scene.tone = false;
        let (mut run, mut sinks, before) = local_scene(&manager, &folder, 1, 1, scene, true);
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut panel = Panel::default();
        let mut press = |s: &Snapshot, label: &str| {
            click(label, |events| {
                let mut op = None;
                let frame = ctx.run(
                    egui::RawInput {
                        events,
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            op = panel.live(ui, s, false);
                        });
                    },
                );
                (frame, op)
            })
        };
        assert!(press(&before, "节目混音响度 · LUFS").is_none());
        assert!(press(&before, "无声提醒").is_none());
        let Some(Action::SilenceWatch(edit)) = press(&before, "3 秒") else {
            panic!("missing watch edit")
        };
        assert_eq!(
            edit,
            Edit::Set {
                bus: Bus::Stream,
                seconds: 3,
                expected: 0
            }
        );
        run.send(Action::SilenceWatch(edit)).unwrap();
        run.send(Action::SilenceWatch(Edit::Set {
            bus: Bus::Recording,
            seconds: 3,
            expected: 1,
        }))
        .unwrap();
        let partial = run.wait(|s| {
            s.mix["silence_watch"]["recording"]["elapsed_ms"]
                .as_u64()
                .unwrap_or_default()
                > 700
        });
        let number = partial.recording["run"].as_u64();
        run.send(Action::PauseRecording(true, number)).unwrap();
        let alert = run.wait(|s| {
            s.recording["state"] == "paused" && s.mix["silence_watch"]["stream"]["phase"] == "alert"
        });
        let paused = &alert.mix["outputs"]["recording"]["loudness"];
        assert!(paused["tenths"].as_u64().unwrap() >= 30);
        assert!(paused["integrated"].is_null());
        assert_eq!(alert.mix["silence_watch"]["recording"]["phase"], "inactive");
        assert_eq!(alert.mix["silence_watch"]["recording"]["incidents"], 0);
        let Some(Action::SilenceWatch(ack)) = press(&alert, "知道了 · 推流") else {
            panic!("missing acknowledgement")
        };
        run.send(Action::SilenceWatch(ack)).unwrap();
        assert!(run.send(Action::SilenceWatch(ack)).is_err());
        run.send(Action::PauseRecording(false, number)).unwrap();
        let again = run.wait(|s| s.mix["silence_watch"]["recording"]["phase"] == "alert");
        assert_eq!(
            again.mix["silence_watch"]["stream"]["phase"],
            "acknowledged"
        );
        assert_eq!(again.mix["silence_watch"]["recording"]["incidents"], 1);
        let covered = request(
            manager.address,
            &manager.token,
            json!({"command":"set_standby","session_id":run.1,
            "expected":again.standby.unwrap().clock_gate().unwrap(),"active":true}),
        )
        .unwrap()
        .unwrap();
        assert!(covered["revision"].is_u64());
        let held = run.wait(|s| {
            s.mix["silence_watch"]["recording"]["phase"] == "muted"
                && s.mix["silence_watch"]["stream"]["phase"] == "muted"
        });
        assert_eq!(held.mix["version"], before.mix["version"]);
        for lane in &before.destinations {
            let after = held
                .destinations
                .iter()
                .find(|d| d.destination == lane.destination)
                .unwrap();
            assert_eq!(after.current(0), Some(lane.connection));
            assert!(after.media_bytes > lane.media_bytes);
        }
        run.send(Action::Stop).unwrap();
        for sink in &mut sinks {
            finish(sink);
        }
        let record =
            orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        let reports = record
            .events
            .iter()
            .filter(|(_, _, kind, _)| kind == "mix_loudness")
            .collect::<Vec<_>>();
        assert_eq!(reports.len(), 1);
        let report: orange_program::mix::loudness::Report =
            serde_json::from_str(&reports[0].3).unwrap();
        assert!(report.valid() && report.finished && report.recording.integrated.is_none());
        assert_eq!(record.recordings.len(), 2);
        assert!(record.recordings.iter().all(|r| r.complete));
        let events = record
            .events
            .iter()
            .filter(|(_, _, k, _)| k == "silence_watch")
            .count();
        assert_eq!(events, 5);
        eprintln!(
            "Room silence evidence {}",
            json!({"events":events,"held":held.mix["silence_watch"],"paused":alert.mix["silence_watch"],
            "resumed":again.mix["silence_watch"],"same_connections":true,"parts":record.recordings.len()})
        );
    }
    #[test]
    fn processing_controls_set_apply_and_clear_without_touching_faders() {
        let mut panel = Panel::default();
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut initial = Levels::default();
        initial.microphone.percent = 77;
        let mut snapshot:Snapshot=serde_json::from_value(json!({
            "session_id":"scene-audio","source":"publishing","mode":"scene","destinations":[],
            "mix":{"levels":initial,"meter":Meter::default(),"microphone":{"state":"正在采集"},"system":{"state":"等待声音"},"version":2}
        })).unwrap();
        let mut click = |label: &str, snapshot: &Snapshot| {
            let mut action = None;
            let mut draw = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if let Some(cmd) = panel.live(ui, snapshot, false) {
                                action = Some(cmd);
                            }
                        });
                    },
                )
            };
            draw(vec![]);
            let pos = draw(vec![])
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.job.text == label
                    {
                        Some(t.visual_bounding_rect().center())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("not found: {label}"));
            let event = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), event(true)]);
            draw(vec![event(false)]);
            action
        };
        click("降噪、限幅与音画同步", &snapshot);
        click("麦克风基础降噪", &snapshot);
        click("节目输出限幅", &snapshot);
        let Some(Action::SetLevels(2, levels)) = click("应用混音", &snapshot) else {
            panic!("settings not applied")
        };
        assert_eq!(levels.effects.noise_floor_db, Some(-45));
        assert_eq!(levels.effects.ceiling_db, Some(-3));
        assert_eq!(levels.microphone.percent, 77);
        snapshot.mix["version"] = json!(3);
        snapshot.mix["levels"] = json!(levels);
        click("重置音频处理", &snapshot);
        let Some(Action::SetLevels(3, levels)) = click("应用混音", &snapshot) else {
            panic!("reset not applied")
        };
        assert_eq!(levels, initial);
        snapshot.mix["outputs"] = json!({"stream":Meter::default(),"recording":Meter::default(),"monitor":Meter::default()});
        snapshot.mix["version"] = json!(4);
        snapshot.mix["levels"] = json!(initial);
        click("音频路由 · 推流、录像与监听", &snapshot);
        click("只听麦克风", &snapshot);
        let Some(Action::SetLevels(4, solo)) = click("应用混音", &snapshot) else {
            panic!("monitor selection not applied")
        };
        assert_eq!(solo.routes.stream, initial.routes.stream);
        assert_eq!(solo.routes.recording, initial.routes.recording);
        assert_eq!(
            solo.routes.monitor,
            Channels {
                programme: false,
                presenter: false,
                microphone: true,
                system: false
            }
        );
        snapshot.mix["version"] = json!(5);
        snapshot.mix["levels"] = json!(solo);
        click("监听选用录像音轨", &snapshot);
        let Some(Action::SetLevels(5, restored)) = click("应用混音", &snapshot) else {
            panic!("monitor selection not restored")
        };
        assert_eq!(restored, initial);
        snapshot.mix["version"] = json!(6);
        snapshot.mix["levels"] = json!(initial);
        snapshot.mix["speech_compression"] = json!(1);
        for label in ["人声动态压缩", "角色语音压缩", "麦克风压缩"] {
            assert!(click(label, &snapshot).is_none());
        }
        let Some(Action::SetLevels(6, compressed)) = click("应用混音", &snapshot) else {
            panic!("missing compression update");
        };
        let mut expected = initial;
        expected.effects.presenter_compressor = Some(Default::default());
        expected.effects.mic_compressor = Some(Default::default());
        assert_eq!(compressed, expected);
        snapshot.mix["version"] = json!(7);
        snapshot.mix["levels"] = json!(compressed);
        snapshot.mix["speech_eq"] = json!(1);
        for label in [
            "人声动态压缩",
            "人声三段均衡",
            "角色语音均衡",
            "角色语音 · 清晰",
            "麦克风均衡",
            "麦克风 · 温暖",
        ] {
            assert!(click(label, &snapshot).is_none());
        }
        let Some(Action::SetLevels(7, tuned)) = click("应用混音", &snapshot) else {
            panic!("missing equalizer update");
        };
        expected.effects.presenter_eq = Some(orange_program::mix::SpeechEq {
            low_db: -4,
            mid_db: 3,
            high_db: 1,
        });
        expected.effects.mic_eq = Some(orange_program::mix::SpeechEq {
            low_db: 3,
            mid_db: 0,
            high_db: -3,
        });
        assert_eq!(tuned, expected);
    }

    #[test]
    fn endpoints_are_explicit_and_single_session_only() {
        let mut panel = Panel::default();
        panel.mic.selected = Some(("fake-mic".into(), "A".into()));
        panel.system.selected = Some(("fake-output".into(), "B".into()));
        let mix = panel.take();
        assert_eq!(mix.microphone.as_deref(), Some("fake-mic"));
        assert_eq!(mix.system.as_deref(), Some("fake-output"));
        let next = panel.take();
        assert!(next.microphone.is_none() && next.system.is_none());
    }
    #[test]
    fn live_master_mute_uses_authoritative_levels_and_version() {
        let mut panel = Panel::default();
        let ctx = egui::Context::default();
        let s: Snapshot = serde_json::from_value(json!({
            "session_id":"session","source":"publishing","mode":"scene","destinations":[],
            "mix":{"levels":Levels::default(),"meter":Meter::default(),"version":6}
        }))
        .unwrap();
        let mut action = None;
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(cmd) = panel.live(ui, &s, false) {
                            action = Some(cmd);
                        }
                    });
                },
            )
        };
        draw(vec![]);
        let pos = draw(vec![])
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == "全场静音"
                {
                    Some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            })
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(pos), button(true)]);
        draw(vec![button(false)]);
        assert!(matches!(
            action,
            Some(Action::SetLevels(6, Levels { mute_all: true, .. }))
        ));
    }
}
