use eframe::egui;
use orange_capture::{Choice, Inputs, Snapshot};
use orange_program::scene::{
    Input, Scene,
    capture::{Kind, Target},
};
use orange_program::{
    scene::capture::health::Reading,
    video::watch::{Mode, WINDOWS},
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
fn size_controls(
    ui: &mut egui::Ui,
    actual: Option<[u32; 2]>,
    locked: &mut Option<[u32; 2]>,
    guard: &mut bool,
) {
    ui.add_enabled_ui(locked.is_none(), |ui| {
        ui.checkbox(guard, "来源中断时整场切备用并静音");
    });
    if let Some([w, h]) = *locked {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("已锁定采集尺寸 {w} × {h}"));
            if ui.button("解除尺寸锁定").clicked() {
                *locked = None;
            }
        });
        ui.weak("尺寸不符时拒绝切入。播出中尺寸变化将切备用并静音。解锁后仍保留中断保护。");
    } else if let Some([w, h]) = actual {
        ui.push_id((w, h), |ui| {
            if ui.button(format!("锁定采集尺寸 {w} × {h}")).clicked() {
                *guard = true;
                *locked = Some([w, h]);
            }
        });
        ui.weak("建议在裁剪、遮挡后锁定。只核对采集画面尺寸，不能检测同尺寸的内容变化。");
    }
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
    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        id: (u32, u32),
        layer: &mut orange_program::scene::Layer,
    ) {
        let input = &mut layer.input;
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
        let current = target
            .as_ref()
            .filter(|t| self.inputs.bound_to(id.1, t) && !self.frames.issues.contains_key(&id.1))
            .and_then(|_| self.frames.frames.get(&id.1))
            .map(|f| [f.width(), f.height()]);
        ui.push_id(("input-size", id), |ui| {
            size_controls(ui, current, &mut layer.capture_size, standby_on_loss)
        });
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
    pub(super) fn verified_picture(
        &self,
        scene: &Scene,
        id: u32,
        target: &Target,
    ) -> Option<([u32; 2], Option<u64>)> {
        if !self.inputs.bound_to(id, target) || self.frames.issues.contains_key(&id) {
            return None;
        }
        // Read only the existing subscription. The review cannot open a
        // second camera or accept a stale picture from the delay queue.
        let sample = self.inputs.sample_for(scene);
        let image = sample.frames.get(&id)?;
        let instance = sample.instances.get(&id).copied();
        if sample.issues.contains_key(&id)
            || self.frames.frames.get(&id)?.dimensions() != image.dimensions()
            || self.frames.instances.get(&id).copied() != instance
        {
            return None;
        }
        Some(([image.width(), image.height()], instance))
    }

    pub fn sample(&mut self, ui: &mut egui::Ui, scene: &Scene, sample: u64) {
        let bindings = scene.bindings();
        self.inputs.sync_in(bindings, self.scope.as_ref());
        self.frames = self.inputs.sample_for(scene);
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

pub(crate) fn size_warning(
    scene: &serde_json::Value,
    loss: orange_program::scene::capture::Loss,
) -> Option<String> {
    if scene["id"] != loss.scene
        || scene["capture_issues"][loss.layer.to_string()]
            != orange_program::scene::capture::SIZE_CHANGED
    {
        return None;
    }
    let lock = scene["capture_sources"]
        .as_array()?
        .iter()
        .find(|v| v["layer"] == loss.layer)?;
    let [w, h]: [u32; 2] = serde_json::from_value(lock["capture_size"].clone()).ok()?;
    Some(format!(
        "{} · 采集尺寸已变化。请恢复到 {w} × {h}，或在预览中解锁、核对遮挡并重新锁定后切场。",
        loss.description()
    ))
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

#[derive(Clone, Copy)]
struct InputNotice {
    mode: Mode,
    seconds: u8,
}

impl Default for InputNotice {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            seconds: 5,
        }
    }
}

impl InputNotice {
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("来源提醒");
            ui.selectable_value(&mut self.mode, Mode::Off, "关闭");
            ui.selectable_value(&mut self.mode, Mode::Black, "仅近黑");
            ui.selectable_value(&mut self.mode, Mode::Still, "近黑或未变");
        });
        if self.mode != Mode::Off {
            ui.horizontal_wrapped(|ui| {
                ui.label("持续");
                for seconds in WINDOWS {
                    ui.selectable_value(&mut self.seconds, seconds, format!("{seconds} 秒"));
                }
            });
            ui.weak("按本栏所有图层的当前读数提示，收起统计仍可见。本次打开软件期间有效。不会切场或静音。");
        }
    }

    fn message(self, r: &Reading) -> Option<String> {
        if !r.available || self.mode == Mode::Off {
            return None;
        }
        let c = r.content?;
        let threshold = u64::from(self.seconds) * 1000;
        let issue = if c.near_black && c.black_ms >= threshold {
            format!("取样近黑 {:.1} 秒", c.black_ms as f64 / 1000.)
        } else if self.mode == Mode::Still && c.unchanged_ms >= threshold {
            format!(
                "取样未变 {:.1} 秒，期间更新 {} 帧",
                c.unchanged_ms as f64 / 1000.,
                c.repeated_updates
            )
        } else {
            return None;
        };
        Some(format!("{} #{} · {issue}", label(r.kind), r.layer))
    }
}

fn health_panel(ui: &mut egui::Ui, title: &str, items: impl Iterator<Item = Reading>) {
    let values = items.collect::<Vec<_>>();
    let key = ui.make_persistent_id(("source-notice", title));
    let mut notice = ui
        .data(|d| d.get_temp::<InputNotice>(key))
        .unwrap_or_default();
    ui.collapsing(title,|ui|{
        if values.iter().any(|r| r.content.is_some()) {
            notice.controls(ui);
            ui.separator();
        }
        for r in &values{
            if r.available{
                ui.strong(r.label());
                if let Some(c) = r.content {
                    ui.label(format!("取样未变 {} ms · 期间更新 {} 帧 · {}",c.unchanged_ms,c.repeated_updates,
                        if c.near_black { format!("近黑 {} ms",c.black_ms) } else { "非近黑".into() }));
                }
            }else{
                ui.colored_label(ui.visuals().warn_fg_color,r.label());
            }
            ui.label(r.summary());
            if let (Some(first),Some(age))=(r.first_frame_ms,r.last_update_ms){
                ui.weak(format!("首次见到画面 {first} ms · 上次更新距今 {age} ms · 最大取样间隔 {} ms",r.longest_poll_ms));
            }
            ui.separator();
        }
        ui.weak("取样在延迟、裁切、遮挡和合成之前。更新表示收到新帧，取样只比较部分像素。静止画面也可正常，更新率不代表设备帧率。");
        if ui.small_button("复制采集统计").on_hover_text("只复制场景和图层编号、来源类型及数值，不包含设备名、窗口标题或画面").clicked()
            && let Ok(text)=serde_json::to_string_pretty(&serde_json::json!({
                "version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "scope":title,"readings":values
            })){
            ui.ctx().copy_text(text);
        }
    });
    ui.data_mut(|d| d.insert_temp(key, notice));
    for r in &values {
        if let Some(message) = notice.message(r) {
            ui.colored_label(ui.visuals().warn_fg_color, format!("{title} · {message}"));
        }
    }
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
    fn input_notices_follow_the_selected_threshold_and_clear_on_loss() {
        let mut scene = Scene::new(1, "test".into());
        let id = scene
            .add(Input::Capture {
                source: Kind::Camera,
                target: Some(Target::Camera {
                    group: "group".into(),
                    stream: "stream".into(),
                    fps: 25,
                    max_width: 640,
                }),
                standby_on_loss: false,
                stretch: false,
            })
            .unwrap();
        let mut sample = Snapshot::default();
        sample
            .frames
            .insert(id, std::sync::Arc::new(image::RgbaImage::new(2, 2)));
        let mut tracker = orange_capture::quality::Tracker::default();
        tracker.sample(&scene, &sample);
        let mut reading = tracker.readings().next().unwrap();
        let mut c = reading.content.unwrap();
        c.unchanged_ms = 5000;
        c.black_ms = 0;
        c.near_black = false;
        c.repeated_updates = 125;
        reading.content = Some(c);
        let mut notice = InputNotice::default();
        assert!(notice.message(&reading).is_none());
        notice.mode = Mode::Black;
        assert!(notice.message(&reading).is_none());
        notice.mode = Mode::Still;
        assert!(
            notice
                .message(&reading)
                .unwrap()
                .contains("期间更新 125 帧")
        );
        c.near_black = true;
        c.unchanged_ms = 200;
        c.black_ms = 4999;
        assert!(
            notice
                .message(&Reading {
                    content: Some(c),
                    ..reading
                })
                .is_none()
        );
        c.black_ms = 5000;
        reading.content = Some(c);
        assert!(notice.message(&reading).unwrap().contains("取样近黑"));
        notice.seconds = 10;
        assert!(notice.message(&reading).is_none());
        notice.seconds = 3;
        reading.available = false;
        assert!(notice.message(&reading).is_none());
        reading.available = true;
        reading.content = None;
        assert!(notice.message(&reading).is_none());
    }

    #[test]
    fn copy_uses_only_typed_video_statistics() {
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
        let mut live = tracker.readings().next().unwrap();
        live.elapsed_ms = 3500;
        let c = live.content.as_mut().unwrap();
        c.black_ms = 3500;
        c.unchanged_ms = 3500;
        c.longest_black_ms = 3500;
        c.longest_unchanged_ms = 3500;
        let live_status = json!({"capture_health":[live]});
        let connected = std::cell::Cell::new(false);
        sample.frames.clear();
        sample.issues.insert(layer, "摄像头中断，正在重连原设备");
        tracker.sample(&scene, &sample);
        let reading = tracker.readings().next().unwrap();
        let mut malformed = json!(reading);
        malformed["content"]["pixels"] = json!("private-title");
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
                    egui::CentralPanel::default().show(ctx, |ui| {
                        on_air_health(
                            ui,
                            if connected.get() {
                                &live_status
                            } else {
                                &status
                            },
                        );
                        health_panel(ui, "预览采集统计", std::iter::once(live));
                    });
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
        assert_eq!(result["readings"][0]["content"]["black_ms"], 0);
        let data: Vec<Reading> = serde_json::from_value(result["readings"].clone()).unwrap();
        assert_eq!(data, [reading]);

        connected.set(true);
        let banners = || {
            draw(vec![])
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains("取样近黑") => {
                        Some(t.galley.job.text.clone())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(banners().is_empty());
        click("仅近黑");
        assert!(banners().is_empty());
        click("3 秒");
        click("节目采集统计");
        assert_eq!(
            banners(),
            [format!("节目采集统计 · 摄像头 #{layer} · 取样近黑 3.5 秒")]
        );
        connected.set(false);
        assert!(banners().is_empty());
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
                egui::CentralPanel::default()
                    .show(ctx, |ui| picker.controls(ui, (1, 1), &mut scene.layers[0]));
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

    #[test]
    fn capture_size_buttons_arm_loss_protection_and_keep_it_after_unlock() {
        let ctx = egui::Context::default();
        let state = std::cell::Cell::new((None, false));
        let draw = |events| {
            let (mut locked, mut guard) = state.get();
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        size_controls(ui, Some([320, 180]), &mut locked, &mut guard)
                    });
                },
            );
            state.set((locked, guard));
            out
        };
        let click = |label: &str| {
            draw(vec![]);
            let frame = draw(vec![]);
            let p = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                draw(vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        click("锁定采集尺寸 320 × 180");
        assert_eq!(state.get(), (Some([320, 180]), true));
        click("来源中断时整场切备用并静音");
        assert_eq!(state.get(), (Some([320, 180]), true));
        click("解除尺寸锁定");
        assert_eq!(state.get(), (None, true));
        let loss = orange_program::scene::capture::Loss {
            scene: 1,
            layer: 3,
            source: Kind::Window,
        };
        let mut s = serde_json::json!({"id":1,"capture_sources":[{"layer":3,"capture_size":[320,180]}],"capture_issues":{"3":orange_program::scene::capture::SIZE_CHANGED}});
        assert!(size_warning(&s, loss).unwrap().contains("320 × 180"));
        s["id"] = 2.into();
        assert!(size_warning(&s, loss).is_none());
    }
}
