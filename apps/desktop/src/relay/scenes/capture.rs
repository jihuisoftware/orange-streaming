use eframe::egui;
use orange_capture::{Choice, Inputs, Snapshot};
use orange_program::scene::{
    Input, Scene,
    capture::{Kind, Target},
};
use std::sync::mpsc;

pub(super) fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Window => "窗口",
        Kind::Display => "显示器",
        Kind::Camera => "摄像头",
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub scope: Option<orange_capture::Scope>,
    inputs: Inputs,
    quality: orange_capture::quality::Tracker,
    timing: orange_program::scene::timing::History,
    pub frames: Snapshot,
    scanning: Option<mpsc::Receiver<Result<Vec<Choice>, &'static str>>>,
    list: Vec<Choice>,
    choosing: Option<((u32, u32), Kind)>,
    error: Option<&'static str>,
}
impl Panel {
    pub fn cancel(&mut self) {
        self.scanning = None;
        self.choosing = None;
        self.list.clear();
        self.error = None;
    }
    pub fn release(&mut self) {
        self.cancel();
        self.inputs = Inputs::default();
        self.frames = Snapshot::default();
        self.quality = Default::default();
        self.timing = Default::default();
    }
    pub fn focus(&mut self, scene: &Scene, selected: Option<u32>) {
        if let Some(((id, layer), kind)) = self.choosing
            && (id != scene.id
                || Some(layer) != selected
                || !scene.layers.iter().any(|l| {
                    l.id == layer
                        && !l.locked
                        && matches!(l.input,Input::Capture{source,..} if source==kind)
                }))
        {
            self.cancel();
        }
    }
    fn scan(&mut self, ctx: &egui::Context, id: (u32, u32), kind: Kind) {
        let (tx, rx) = mpsc::channel();
        self.choosing = Some((id, kind));
        self.list.clear();
        self.error = None;
        self.scanning = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(orange_capture::choices(kind));
            ctx.request_repaint();
        });
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, id: (u32, u32), input: &mut Input) {
        let Input::Capture {
            source,
            stretch,
            standby_on_loss,
            target,
        } = input
        else {
            return;
        };
        let name = label(*source);
        #[cfg(target_os = "macos")]
        ui.weak(if *source == Kind::Camera {
            "读取设备列表需要摄像头授权。仅在选中具体设备后取画面，不打开麦克风。"
        } else {
            "读取窗口与显示器需要系统录屏授权。选择前不会启动画面采集。"
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    cfg!(any(windows, target_os = "macos")) && self.scanning.is_none(),
                    egui::Button::new(format!("选择{name}")),
                )
                .clicked()
            {
                self.scan(ui.ctx(), id, *source);
            }
            if let Some(t) = target {
                let caption = self
                    .list
                    .iter()
                    .find(|c| c.target == *t)
                    .map(|c| c.label.as_str())
                    .unwrap_or("本机已绑定");
                ui.label(caption);
                if ui.button("解除绑定").clicked() {
                    *target = None;
                    self.cancel();
                }
            }
            ui.checkbox(stretch, "拉伸填满");
        });
        ui.checkbox(standby_on_loss, "来源中断时整场切备用并静音");
        if *standby_on_loss {
            ui.weak("横竖屏同时保护。隐藏或缩放窗口导致暂时缺帧也可能触发。确认来源恢复或切到可用场景后，需手动恢复节目。");
        }
        if let Some(Target::Camera { max_width, fps, .. }) = target {
            ui.horizontal_wrapped(|ui| {
                ui.label("图像宽度上限");
                for px in [640, 1280, 1920] {
                    ui.selectable_value(max_width, px, format!("{px} px"));
                }
                ui.label("取帧上限");
                for rate in [15, 25, 30] {
                    ui.selectable_value(fps, rate, format!("{rate} fps"));
                }
            });
            ui.weak("采集上限为 1920 px、30 fps，保持原比例，不采集麦克风。");
        }
        if self.choosing != Some((id, *source)) {
            return;
        }
        if ui.small_button("取消选择").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.cancel();
            return;
        }
        if let Some(rx) = &self.scanning {
            match rx.try_recv() {
                Ok(Ok(list)) => self.list = list,
                Ok(Err(e)) => self.error = Some(e),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.label("正在读取可选来源…");
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(120));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.error = Some("读取中断"),
            }
            self.scanning = None;
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        } else if self.list.is_empty() {
            ui.label(format!("没有可用的{name}，请重新选择。"));
        } else {
            if *source == Kind::Display {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "选中后将采集整个显示器，包括通知和其他窗口。",
                );
            } else if *source == Kind::Camera {
                ui.label("选择具体设备后开启摄像头预览。只取画面，不打开麦克风。");
            } else {
                ui.label("仅采集选定的窗口。选择后立即开始本地预览。");
            }
            egui::ScrollArea::vertical()
                .id_salt(("capture-picker", id))
                .max_height(160.)
                .show(ui, |ui| {
                    for (index, choice) in self
                        .list
                        .iter()
                        .filter(|c| c.target.kind() == *source)
                        .enumerate()
                    {
                        if ui
                            .selectable_label(false, format!("{}. {}", index + 1, choice.label))
                            .clicked()
                        {
                            *target = Some(choice.target.clone());
                            // Explicit re-selection can recover a failed session
                            // even when the OS still lists the same device ID.
                            if self.frames.issues.contains_key(&id.1) {
                                self.inputs = Inputs::default();
                            }
                            self.choosing = None;
                        }
                    }
                });
        }
        if self.choosing.is_none() {
            self.list.retain(|c| Some(&c.target) == target.as_ref());
        }
    }
    pub fn sample(&mut self, ui: &mut egui::Ui, scene: &Scene, sample: u64) {
        let bindings = scene.bindings();
        self.inputs.sync_in(bindings, self.scope.as_ref());
        self.frames = self.inputs.sample();
        self.quality.sample(scene, &self.frames);
        self.timing.apply(
            scene,
            sample,
            orange_program::video::Rate::Fps25,
            &mut self.frames.frames,
            &self.frames.instances,
        );
        for l in scene.layers.iter().filter(|l| l.needs_capture()) {
            if let Input::Capture { source, target, .. } = &l.input {
                if target.as_ref().is_none_or(|t| t.kind() != *source) {
                    self.frames.issues.insert(
                        l.id,
                        if cfg!(any(windows, target_os = "macos")) {
                            "请选择本机来源"
                        } else {
                            "待在播出电脑上绑定。此版本仅预览布局"
                        },
                    );
                }
                if let Some(issue) = self.frames.issues.get(&l.id) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("预览 · {} #{} · {issue}", label(*source), l.id),
                    );
                } else if let Some(img) = self.frames.frames.get(&l.id) {
                    ui.label(format!(
                        "正在采集{} #{} · {} × {}",
                        label(*source),
                        l.id,
                        img.width(),
                        img.height()
                    ));
                }
            }
        }
        if self.quality.readings().next().is_some() {
            health_panel(ui, "预览采集统计", self.quality.readings());
        }
        for (layer, status) in &self.timing.status {
            timing_status(ui, "预览", *layer, *status);
        }
        if !self.frames.frames.is_empty() || !self.frames.issues.is_empty() {
            ui.weak("采集绑定仅在本次工作台中有效，不随场景包保存。修改预览后，正在播出的来源持续到切场或结束。");
        }
    }
}

pub(crate) fn on_air_health(ui: &mut egui::Ui, scene: &serde_json::Value) {
    if let Some(items) = scene["capture_health"].as_array().filter(|v| !v.is_empty()) {
        health_panel(
            ui,
            "节目采集统计",
            items
                .iter()
                .filter_map(|v| serde_json::from_value(v.clone()).ok()),
        );
    }
}

fn health_panel(
    ui: &mut egui::Ui,
    title: &str,
    items: impl Iterator<Item = orange_program::scene::capture::health::Reading>,
) {
    ui.collapsing(title,|ui|{
        let values=items.collect::<Vec<_>>();
        for r in &values{
            if r.available{
                ui.strong(r.label());
            }else{
                ui.colored_label(ui.visuals().warn_fg_color,r.label());
            }
            ui.label(r.summary());
            if let (Some(first),Some(age))=(r.first_frame_ms,r.last_update_ms){
                ui.weak(format!("首次见到画面 {first} ms · 上次更新距今 {age} ms · 最大取样间隔 {} ms",r.longest_poll_ms));
            }
            ui.separator();
        }
        ui.weak("按图层统计延迟处理前取到的新帧。同一来源可对应多个图层。静止画面可保持可用，更新率不代表设备标称帧率。");
        if ui.small_button("复制采集统计").on_hover_text("只复制场景和图层编号、来源类型及数值，不包含设备名、窗口标题或画面").clicked()
            && let Ok(text)=serde_json::to_string_pretty(&serde_json::json!({
                "version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "scope":title,"readings":values
            })){
            ui.ctx().copy_text(text);
        }
    });
}

pub(crate) fn timing_status(
    ui: &mut egui::Ui,
    title: &str,
    layer: u32,
    status: orange_program::scene::timing::Status,
) {
    let message = format!(
        "{title} · 图层 #{layer} · 画面延迟 {:.1} ms / 目标 {:.1} ms · 缓存 {:.1} MiB",
        status.held_samples as f64 / 48.,
        status.target_samples as f64 / 48.,
        status.bytes as f64 / 1048576.
    );
    if status.limited {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{message} · 缓存或采样间隔受限，未达到目标"),
        );
    } else if status.warming {
        ui.weak(format!("{message} · 正在缓冲"));
    } else {
        ui.weak(message);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_uses_only_typed_video_statistics() {
        use orange_program::scene::capture::health::Reading;
        use serde_json::json;
        let mut scene = Scene::new(2, "private-scene".into());
        let layer = scene
            .add(Input::Capture {
                source: Kind::Camera,
                target: Some(Target::Camera {
                    group: "private-group".into(),
                    stream: "private-camera".into(),
                    fps: 25,
                    max_width: 1280,
                }),
                standby_on_loss: true,
                stretch: false,
            })
            .unwrap();
        let mut sample = Snapshot::default();
        let mut tracker = orange_capture::quality::Tracker::default();
        sample.instances.insert(layer, 99887766);
        sample
            .frames
            .insert(layer, std::sync::Arc::new(image::RgbaImage::new(80, 45)));
        tracker.sample(&scene, &sample);
        sample.frames.clear();
        sample.issues.insert(layer, "摄像头中断，正在重连原设备");
        tracker.sample(&scene, &sample);
        let reading = tracker.readings().next().unwrap();
        let mut malformed = json!(reading);
        malformed["name"] = json!("private-title");
        let status = json!({"name":"private-scene","capture_health":[reading,malformed],"capture_issues":{"1":"private-error"}});
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| on_air_health(ui, &status));
                },
            )
        };
        let click = |title: &str| {
            draw(vec![]);
            let out = draw(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == title => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {title}"));
            let event = |pressed| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            };
            draw(event(true));
            draw(event(false))
        };
        click("节目采集统计");
        let copied = click("复制采集统计")
            .platform_output
            .commands
            .into_iter()
            .find_map(|cmd| match cmd {
                egui::OutputCommand::CopyText(s) => Some(s),
                _ => None,
            })
            .unwrap();
        assert!(!copied.contains("private") && !copied.contains("99887766"));
        let result: serde_json::Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(result["scope"], "节目采集统计");
        assert_eq!(result["readings"][0]["problem"], "reconnecting");
        let data: Vec<Reading> = serde_json::from_value(result["readings"].clone()).unwrap();
        assert_eq!(data, [reading]);
    }

    fn pending() -> (
        Panel,
        Scene,
        mpsc::Sender<Result<Vec<Choice>, &'static str>>,
    ) {
        let mut scene = Scene::new(1, "测试".into());
        let layer = scene
            .add(Input::Capture {
                source: Kind::Window,
                standby_on_loss: false,
                stretch: false,
                target: None,
            })
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let panel = Panel {
            scanning: Some(rx),
            choosing: Some(((scene.id, layer), Kind::Window)),
            ..Default::default()
        };
        (panel, scene, tx)
    }
    #[test]
    fn escape_during_a_scan_rejects_late_results_without_opening_a_device() {
        let (mut picker, mut scene, tx) = pending();
        let ctx = egui::Context::default();
        let events = vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }];
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    picker.controls(ui, (1, 1), &mut scene.layers[0].input)
                });
            },
        );
        assert!(picker.scanning.is_none() && picker.choosing.is_none());
        assert!(tx.send(Ok(vec![])).is_err());
        assert!(scene.bindings().is_empty());
    }
    #[test]
    fn a_scan_cannot_follow_a_layer_change_or_lock() {
        for mode in 0..4 {
            let (mut picker, mut scene, tx) = pending();
            picker.focus(&scene, Some(1));
            assert!(picker.choosing.is_some());
            match mode {
                0 => scene.id = 2,
                1 => scene.layers[0].locked = true,
                2 => scene.layers.clear(),
                _ => {}
            }
            picker.focus(&scene, Some(if mode == 3 { 2 } else { 1 }));
            assert!(picker.choosing.is_none());
            assert!(tx.send(Err("stale")).is_err());
        }
    }
}
