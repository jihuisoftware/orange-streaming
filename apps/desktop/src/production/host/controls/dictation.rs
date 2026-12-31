//! Private push-to-talk. A local draft is the default. Only an explicitly
//! enabled, matching gesture with a real release may initiate an answer.
#[cfg(target_os = "macos")]
mod apple;
use super::{gate, present};
use crate::production::worker::{Admission, Protection, QuestionHold};
use eframe::egui;
use orange_capture::audio::{self, Devices, Kind};
use orange_program::mix::input_mute::Question;
use orange_program::presenter::Dictation;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;

fn devices() -> Result<Devices> {
    #[cfg(target_os = "macos")]
    apple::authorize()?;
    audio::devices(Kind::Microphone)
}
#[cfg(any(not(windows), test))]
pub(super) fn transcribe(samples: &[i16], cancelled: impl Fn() -> bool) -> Result<Option<String>> {
    #[cfg(windows)]
    {
        recognize(samples, cancelled, None)
    }
    #[cfg(not(windows))]
    {
        recognize(samples, cancelled)
    }
}

fn recognize(
    samples: &[i16],
    cancelled: impl Fn() -> bool,
    #[cfg(windows)] ready: Option<orange_voice::recognition::Prepared>,
) -> Result<Option<String>> {
    if cancelled() {
        return Ok(None);
    }
    if !(9600..=1440000).contains(&samples.len()) {
        return Err("请按住说话 0.2–30 秒");
    }
    #[cfg(windows)]
    {
        let raw: Vec<f32> = samples.iter().map(|&n| f32::from(n) / 32768.).collect();
        let pcm =
            orange_voice::recognition::resample(&raw, 48000).map_err(|_| "无法转换提问音频")?;
        orange_voice::recognition::transcribe_prepared(ready, &pcm, cancelled)
            .map_err(|_| "转写失败，请检查 Windows 简体中文离线识别引擎或重新提问")
    }
    #[cfg(target_os = "macos")]
    {
        apple::transcribe(samples, cancelled)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("本机未提供语音识别")
    }
}

#[derive(Default)]
struct Flags {
    held: AtomicBool,
    cancelled: AtomicBool,
    peak: AtomicU16,
    ready: AtomicBool,
}
#[derive(Clone, PartialEq, Eq)]
struct Binding {
    session: String,
    scene: u64,
    handoff: u64,
    renderer: u32,
    memory: u64,
    standby: u64,
    generation: u64,
}
fn binding(s: &Value) -> Option<Binding> {
    if s["standby"]["fallback"] == true {
        return None;
    }
    let (scene, renderer) = if s["mode"] == "native" {
        if s["programme"]["rendering"] != true {
            return None;
        }
        (0, s["programme"]["renderer_pid"].as_u64()?)
    } else if present(s) {
        (
            s["scene"]["version"].as_u64()?,
            s["scene"]["renderer_pid"].as_u64()?,
        )
    } else {
        return None;
    };
    if renderer == 0 {
        return None;
    }
    Some(Binding {
        session: s["session_id"].as_str()?.to_owned(),
        scene,
        handoff: gate(s)?,
        renderer: renderer.try_into().ok()?,
        memory: s["dialogue_memory"]["revision"].as_u64()?,
        standby: s["standby"]["revision"].as_u64()?,
        generation: s["cue"]["generation"].as_u64().unwrap_or(0),
    })
}
#[derive(PartialEq, Eq)]
struct KeepInputs {
    binding: Binding,
    version: Option<u64>,
    locks: Option<u64>,
    device: usize,
}
impl KeepInputs {
    fn new(s: &Value, device: Option<usize>) -> Option<Self> {
        Some(Self {
            binding: binding(s)?,
            version: s["mix"]["version"].as_u64(),
            locks: crate::production::input_mute::status(&s["mix"]).map(|r| r.revision()),
            device: device?,
        })
    }
}

fn protection(s: &Value) -> Option<Question> {
    serde_json::from_value(s["mix"]["question_input"].clone()).ok()
}
fn protected(s: &Value, ticket: u64) -> bool {
    protection(s)
        .zip(crate::production::input_mute::status(&s["mix"]))
        .is_some_and(|(q, status)| q.confirmed(ticket, status))
}
struct Pending {
    before: Binding,
    keyboard: bool,
    response: mpsc::Receiver<Result<Admission>>,
    accepted: Option<Admission>,
    interrupt: bool,
    private: bool,
    since: Instant,
}
fn held(ctx: &egui::Context, keyboard: bool) -> bool {
    ctx.input(|i| {
        if keyboard {
            i.key_down(egui::Key::F8) && !i.key_released(egui::Key::F8)
        } else {
            i.pointer.primary_down() && !i.pointer.button_released(egui::PointerButton::Primary)
        }
    })
}
fn should_interrupt(s: &Value) -> bool {
    matches!(
        s["cue"]["state"].as_str(),
        Some("thinking" | "synthesizing" | "speaking" | "approved")
    ) || matches!(
        s["rundown"]["state"].as_str(),
        Some("playing" | "preparing" | "interrupted")
    )
}
impl Pending {
    fn ready(&mut self, now: &Binding, s: &Value) -> Result<bool> {
        if self.before.session != now.session
            || self.before.scene != now.scene
            || self.before.handoff != now.handoff
            || self.before.renderer != now.renderer
            || self.before.standby != now.standby
        {
            return Err("场景或主持状态已变化，请再次按住提问");
        }
        if self.since.elapsed() >= Duration::from_secs(3) {
            return Err("等待主持或输入静音确认超时，未打开提问麦克风");
        }
        if self.accepted.is_none() {
            match self.response.try_recv() {
                Ok(ack) => self.accepted = Some(ack?),
                Err(mpsc::TryRecvError::Disconnected) => return Err("未收到语音提问确认"),
                Err(mpsc::TryRecvError::Empty) => return Ok(false),
            }
        }
        let ack = self.accepted.as_ref().ok_or("未收到提问回执")?;
        if self.interrupt && now.generation == self.before.generation {
            return Ok(false);
        }
        if ack.generation != now.generation
            || (self.interrupt && s["cue"]["state"] != "cancelled")
            || (!self.interrupt
                && (now.generation != self.before.generation
                    || now.memory != self.before.memory
                    || should_interrupt(s)))
        {
            return Err("角色已开始新一轮问答，未打开提问麦克风");
        }
        if self.private {
            let hold = ack.hold.as_ref().ok_or("未收到输入保护回执")?;
            if !protected(s, hold.ticket) {
                return Ok(false);
            }
        }
        Ok(!self.interrupt || s["cue"]["silenced"] == true)
    }
}
struct Job {
    hold: Option<Arc<QuestionHold>>,
    binding: Binding,
    flags: Arc<Flags>,
    keyboard: bool,
    started: Instant,
    result: mpsc::Receiver<Result<Option<String>>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.flags.cancelled.store(true, Ordering::Release);
        self.flags.held.store(false, Ordering::Release);
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Route {
    pub model: String,
    pub audience: bool,
    pub review: bool,
}
#[derive(Default)]
pub(crate) struct Voice {
    consent: Option<Route>,
    keep_inputs: Option<KeepInputs>,
    #[cfg(all(test, windows))]
    fixture: Option<Vec<i16>>,
    automatic_press: bool,
    released: Option<Instant>,
    devices: Devices,
    selected: Option<usize>,
    scan: Option<mpsc::Receiver<Result<Devices>>>,
    interrupt: Option<Pending>,
    job: Option<Job>,
    draft: Option<(Binding, String)>,
    note: Option<&'static str>,
}
impl Voice {
    #[cfg(all(test, windows))]
    pub fn fixture(&mut self, text: &str) -> Duration {
        self.devices = vec![(String::new(), "Synthetic only".into())];
        self.selected = Some(0);
        let pcm = orange_voice::programme_pcm(text, &|| false)
            .unwrap()
            .unwrap();
        let duration = Duration::from_secs_f64(pcm.len() as f64 / 48000.);
        self.fixture = Some(pcm);
        duration
    }
    #[cfg(all(test, windows))]
    pub fn fixture_ready(&self) -> bool {
        self.job.as_ref().is_some_and(|job| {
            job.flags.ready.load(Ordering::Acquire) && job.flags.held.load(Ordering::Acquire)
        })
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub fn monitoring_pause(&self) -> bool {
        self.interrupt.is_some()
            || self
                .job
                .as_ref()
                .is_some_and(|j| j.flags.held.load(Ordering::Acquire))
    }
    pub fn context_busy(&self) -> bool {
        self.job.is_some()
            || self.interrupt.is_some()
            || self.released.is_some()
            || self.draft.is_some()
    }
    fn manual(&mut self) {
        self.consent = None;
        self.automatic_press = false;
        self.released = None;
    }
    pub fn close(&mut self) {
        self.manual();
        self.cancel();
    }
    pub fn mode(&mut self, ui: &mut egui::Ui, route: Option<Route>) {
        if self.consent != route {
            self.manual();
        }
        let mut automatic = self.consent.is_some();
        let can_enable = route.is_some()
            && self.selected.is_some()
            && self.interrupt.is_none()
            && self.draft.is_none()
            && self.job.is_none();
        if ui
            .add_enabled(
                automatic || can_enable,
                egui::Checkbox::new(&mut automatic, "松开后自动向本机模型提问"),
            )
            .on_hover_text(
                "先选择模型和提问麦克风，清空文字问题。失焦、收起问答或更改模式后需重新开启。",
            )
            .changed()
        {
            self.manual();
            if automatic && can_enable {
                self.consent = route;
            }
        }
        if let Some(consent) = &self.consent {
            let notice = if consent.review {
                "跳过转写校对，回答仍需批准。"
            } else {
                "跳过转写校对，模型回答将直接播出。"
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("松开即提问 · {notice} Esc 取消。"),
            );
        }
    }
    fn press(&mut self) {
        self.automatic_press = self.consent.is_some();
        self.released = None;
    }
    // Consume the intention before sending. A hidden editor, busy model or
    // changed text can never turn an old draft into a later automatic request.
    pub fn submission(&mut self, s: &Value, route: Option<Route>) -> Option<Value> {
        if self.consent != route {
            self.manual();
        }
        let (bind, text) = self.draft.as_ref()?;
        if !std::mem::take(&mut self.automatic_press) {
            return None;
        }
        let route = self.consent.as_ref()?;
        let Some(release) = self.released.take() else {
            self.note = Some("未检测到有效松键，保留转写供校对");
            return None;
        };
        let elapsed = release.elapsed().as_millis() as u64;
        if elapsed > Dictation::MAX_TRANSCRIPTION_MS
            || binding(s).as_ref() != Some(bind)
            || s["dialogue_memory"]["busy"] != false
            || !text.chars().any(char::is_alphanumeric)
        {
            self.note = Some("未自动提问，请先核对转写和主持状态");
            return None;
        }
        let stamp = Dictation {
            scene_version: bind.scene,
            renderer_pid: bind.renderer,
            generation: bind.generation,
            memory_revision: bind.memory,
            standby_revision: bind.standby,
            review: route.review,
            transcribed_ms: elapsed,
            sent_ms: Dictation::now_ms()?,
        };
        let cmd = json!({"command":"ask","question":text,"model":route.model,"audience":route.audience,
            "dictation":stamp});
        self.draft = None;
        self.note = None;
        Some(cmd)
    }
    pub fn cancel(&mut self) {
        self.keep_inputs = None;
        self.automatic_press = false;
        self.released = None;
        let interrupted = self.interrupt.take().is_some();
        if self.job.take().is_some() || self.draft.is_some() || interrupted {
            self.draft = None;
            self.note = Some("语音提问已取消");
        }
    }
    fn start(
        &mut self,
        ctx: egui::Context,
        bind: Binding,
        keyboard: bool,
        hold: Option<QuestionHold>,
    ) {
        let Some((device, _)) = self.selected.and_then(|i| self.devices.get(i)) else {
            return;
        };
        let device = device.clone();
        let flags = Arc::new(Flags::default());
        flags.held.store(true, Ordering::Release);
        let current = flags.clone();
        let (tx, result) = mpsc::channel();
        self.note = None;
        self.draft = None;
        #[cfg(all(test, windows))]
        let fixture = self.fixture.take();
        let hold = hold.map(Arc::new);
        let capture_hold = hold.clone();
        std::thread::spawn(move || {
            // A cancelled editor cannot release the interlock while the
            // capture thread is still shutting down.
            let _held_until_stopped = capture_hold;
            let capture = || {
                audio::question(
                    device,
                    || current.held.load(Ordering::Acquire),
                    |peak| {
                        current.peak.store(peak, Ordering::Relaxed);
                        current.ready.store(true, Ordering::Release);
                    },
                )
            };
            let collect = || {
                #[cfg(all(test, windows))]
                let samples = if let Some(pcm) = fixture {
                    current.ready.store(true, Ordering::Release);
                    while current.held.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Ok(pcm)
                } else {
                    capture()
                };
                #[cfg(not(all(test, windows)))]
                let samples = capture();
                current.held.store(false, Ordering::Release);
                ctx.request_repaint();
                samples
            };
            #[cfg(windows)]
            let text = std::thread::scope(|scope| {
                // Capture starts independently. All SAPI calls, including COM
                // teardown, stay in this worker's own apartment.
                let input = scope.spawn(collect);
                let ready = orange_voice::recognition::Prepared::prepare().ok();
                let pcm = input.join().map_err(|_| "采集线程中断")??;
                recognize(&pcm, || current.cancelled.load(Ordering::Acquire), ready)
            });
            #[cfg(not(windows))]
            let text = collect()
                .and_then(|pcm| transcribe(&pcm, || current.cancelled.load(Ordering::Acquire)));
            let _ = tx.send(text);
            ctx.request_repaint();
        });
        self.job = Some(Job {
            hold,
            binding: bind,
            flags,
            keyboard,
            started: Instant::now(),
            result,
        });
    }
    /// Called even if the question editor is offscreen or the output panel closed.
    pub fn guard(&mut self, ctx: &egui::Context, s: Option<&Value>) {
        if self.consent.is_none()
            && self.keep_inputs.is_none()
            && self.job.is_none()
            && self.draft.is_none()
            && self.interrupt.is_none()
        {
            return;
        }
        let Some(bind) = s.and_then(binding) else {
            self.close();
            return;
        };
        if self.keep_inputs.is_some()
            && self.keep_inputs != s.and_then(|s| KeepInputs::new(s, self.selected))
        {
            self.keep_inputs = None;
        }
        if self
            .job
            .as_ref()
            .and_then(|j| j.hold.as_ref())
            .is_some_and(|h| !s.is_some_and(|s| protected(s, h.ticket)))
        {
            self.close();
            self.note = Some("输入保护状态已变化，已取消语音提问。");
            return;
        }
        if ctx.input(|i| !i.focused || i.key_pressed(egui::Key::Escape))
            || self.job.as_ref().is_some_and(|job| job.binding != bind)
            || self.draft.as_ref().is_some_and(|(key, _)| *key != bind)
        {
            self.close();
            return;
        }
        if let Some(pending) = &self.interrupt {
            if !held(ctx, pending.keyboard) {
                self.interrupt = None;
                self.note = Some("已松开，未开始收音。需要时请手动继续节目单。");
            } else if pending.since.elapsed() >= Duration::from_secs(3)
                || pending.before.session != bind.session
                || pending.before.scene != bind.scene
                || pending.before.handoff != bind.handoff
                || pending.before.renderer != bind.renderer
                || pending.before.standby != bind.standby
            {
                self.cancel();
            }
            return;
        }
        let Some(job) = &self.job else {
            return;
        };
        if !held(ctx, job.keyboard) && job.flags.held.swap(false, Ordering::AcqRel) {
            let explicit = ctx.input(|i| {
                if job.keyboard {
                    i.key_released(egui::Key::F8)
                } else {
                    i.pointer.button_released(egui::PointerButton::Primary)
                }
            });
            if self.automatic_press
                && explicit
                && job.flags.ready.load(Ordering::Acquire)
                && job.started.elapsed() < Duration::from_secs(30)
            {
                self.released = Some(Instant::now());
            }
        }
        match job.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(30));
                return;
            }
            Ok(Ok(Some(text))) => {
                let text = text.trim();
                if text.is_empty()
                    || text.chars().count() > 800
                    || text.chars().any(char::is_control)
                {
                    self.note = Some("转写为空、过长或含有无效字符，请重试");
                } else {
                    self.draft = Some((bind, text.into()));
                }
            }
            Ok(Err(error)) => self.note = Some(error),
            _ => self.note = Some("转写已停止"),
        }
        self.job = None;
    }
    // Some(true) is a fresh F8 press, Some(false) a primary-button press.
    fn gesture(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        let previous = self.selected;
        if ui
            .add_enabled(
                self.scan.is_none() && self.job.is_none(),
                egui::Button::new("读取提问麦克风"),
            )
            .clicked()
        {
            self.selected = None;
            self.devices.clear();
            let (tx, rx) = mpsc::channel();
            self.scan = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(devices());
                ctx.request_repaint();
            });
        }
        if self.scan.is_some() {
            ui.spinner();
        }
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            egui::ComboBox::from_id_salt("dictation-device")
                .selected_text(
                    self.selected
                        .and_then(|i| self.devices.get(i))
                        .map_or("选择麦克风", |(_, n)| n),
                )
                .show_ui(ui, |ui| {
                    for (i, (_, name)) in self.devices.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.selected,
                            Some(i),
                            format!("{}. {name}", i + 1),
                        );
                    }
                });
        });
        if previous != self.selected {
            self.keep_inputs = None;
            self.manual();
        }
        let enabled = self.job.is_none() && self.selected.is_some() && self.draft.is_none();
        let button = ui.add_enabled(
            enabled,
            egui::Button::new("按住提问 · F8").sense(egui::Sense::click_and_drag()),
        );
        if !enabled
            || !ui.is_enabled()
            || ui.input(|i| !i.focused || i.key_pressed(egui::Key::Escape))
        {
            return None;
        }
        let pointer = button.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        let key=!ui.ctx().wants_keyboard_input() && ui.input(|i| i.events.iter().any(|e|matches!(e,
            egui::Event::Key{key:egui::Key::F8,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
        (pointer || key).then_some(key)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        target: &mut String,
        run: Option<crate::production::worker::QuestionChannel<'_>>,
    ) {
        let Some(bind) = binding(s) else {
            self.cancel();
            return;
        };
        if let Some(mut pending) = self.interrupt.take() {
            if !held(ui.ctx(), pending.keyboard) {
                self.note = Some("已松开，未开始收音。需要时请手动继续节目单。");
            } else {
                match pending.ready(&bind, s) {
                    Ok(true) => {
                        let hold = pending.accepted.take().and_then(|a| a.hold);
                        self.start(ui.ctx().clone(), bind, pending.keyboard, hold);
                        return;
                    }
                    Ok(false) => {
                        ui.strong(if pending.private {
                            "正在确认节目输入静音和主持状态，请继续按住，看到收音电平后再说话…"
                        } else {
                            "正在打断角色，请继续按住，看到收音电平后说话…"
                        });
                        self.interrupt = Some(pending);
                        ui.ctx().request_repaint_after(Duration::from_millis(20));
                        return;
                    }
                    Err(e) => self.note = Some(e),
                }
            }
        }
        if let Some(rx) = &self.scan {
            match rx.try_recv() {
                Ok(Ok(list)) => {
                    self.note = list.is_empty().then_some("未找到录音设备");
                    self.devices = list;
                    self.scan = None;
                }
                Ok(Err(e)) => {
                    self.note = Some(e);
                    self.scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.note = Some("读取设备中断");
                    self.scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.consent.is_none() {
            ui.weak("提问只在本机转写，需校对并点击生成。不会打开节目麦克风。");
        }
        if should_interrupt(s) {
            ui.weak("按下会先打断角色并暂停节目单，取消提问后请手动继续。");
        }
        if self.job.is_none() {
            let permission = KeepInputs::new(s, self.selected);
            if permission != self.keep_inputs {
                self.keep_inputs = None;
            }
            let mut keep = self.keep_inputs.is_some();
            if ui
                .add_enabled(
                    permission.is_some() && self.draft.is_none(),
                    egui::Checkbox::new(&mut keep, "仅下次提问保留节目输入"),
                )
                .changed()
            {
                self.keep_inputs = permission.filter(|_| keep);
            }
            if keep {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "节目输入沿用现有混音。你的声音可能进入推流、录像和监听。已锁定的输入不会解锁。",
                );
            } else if protection(s).is_some() {
                ui.weak("默认先锁定节目麦克风和系统声。看到收音电平后再说话，提问结束后请在中控逐路解锁。");
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "当前媒体进程不支持提问静音保护。可改用文字，或确认节目输入后选择保留。",
                );
            }
        }
        let trigger = ui.horizontal_wrapped(|ui| self.gesture(ui)).inner;
        if let Some(keyboard) = trigger {
            let keep = self
                .keep_inputs
                .take()
                .is_some_and(|v| Some(v) == KeepInputs::new(s, self.selected));
            self.press();
            let interrupt = should_interrupt(s);
            if !keep && protection(s).is_none() {
                self.note = Some("未确认输入静音，未打开提问麦克风。");
            } else if interrupt || !keep {
                if let Some(run) = run {
                    let permit = (!keep).then_some(Protection {
                        gate: bind.standby,
                        interrupt,
                    });
                    let renderer = (s["voice_input"]["version"] == 1).then_some(bind.renderer);
                    match run.begin_question(
                        bind.handoff,
                        bind.scene,
                        bind.generation,
                        renderer,
                        permit,
                    ) {
                        Ok(response) => {
                            self.interrupt = Some(Pending {
                                before: bind,
                                keyboard,
                                response,
                                accepted: None,
                                interrupt,
                                private: !keep,
                                since: Instant::now(),
                            });
                            self.note = None;
                            ui.ctx().request_repaint();
                        }
                        Err(e) => self.note = Some(e),
                    }
                }
            } else {
                self.start(ui.ctx().clone(), bind, keyboard, None);
            }
        }
        if let Some(job) = &self.job {
            if job.flags.held.load(Ordering::Acquire) {
                if job.flags.ready.load(Ordering::Acquire) {
                    let peak = f32::from(job.flags.peak.load(Ordering::Relaxed)) / 32768.;
                    ui.add(egui::ProgressBar::new(peak.sqrt()).text(format!(
                        "提问收音中 · {:.1} 秒",
                        job.started.elapsed().as_secs_f32()
                    )));
                } else {
                    ui.label("正在打开提问麦克风…");
                }
            } else {
                ui.label("正在本机转写…");
            }
            if ui.button("取消语音提问").clicked() {
                self.cancel();
            }
        }
        if let Some((_, text)) = &self.draft {
            ui.label(format!("转写草稿 · {text}"));
            if ui
                .button(if target.is_empty() {
                    "填入问题"
                } else {
                    "替换现有问题"
                })
                .clicked()
            {
                target.clone_from(text);
                self.draft = None;
            } else if ui.button("丢弃转写").clicked() {
                self.draft = None;
            }
        }
        if let Some(note) = self.note {
            ui.weak(note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn snapshot() -> Value {
        json!({"source":"publishing","session_id":"synthetic","scene":{"renderer_pid":41,"host_present":true,"pending":false,"version":2},
        "standby":{"active":false,"pending":false,"revision":0},"dialogue_memory":{"revision":1,"busy":false},"handoff":{"revision":4,"pending":false,"human":false},"cue":{"generation":9}})
    }
    fn simulated(s: &Value) -> (Voice, Arc<Flags>, mpsc::Sender<Result<Option<String>>>) {
        let flags = Arc::new(Flags::default());
        flags.held.store(true, Ordering::Release);
        let (tx, result) = mpsc::channel();
        let job = Job {
            hold: None,
            flags: flags.clone(),
            keyboard: true,
            binding: binding(s).unwrap(),
            started: Instant::now(),
            result,
        };
        (
            Voice {
                job: Some(job),
                ..Default::default()
            },
            flags,
            tx,
        )
    }
    fn frame(
        voice: &mut Voice,
        ctx: &egui::Context,
        s: Option<&Value>,
        focus: bool,
        events: Vec<egui::Event>,
    ) {
        let _ = ctx.run(
            egui::RawInput {
                events,
                focused: focus,
                ..Default::default()
            },
            |ctx| voice.guard(ctx, s),
        );
    }
    fn inputs(s: &mut Value, ticket: u64, sample: Option<u64>, locked: bool) {
        s["mix"] = json!({"switchable":true,"version":3,
            "question_input":{"ticket":ticket,"sample_48k":sample},
            "input_mute":{"through_48k":3840,"pending":false,
                "last":{"revision":1,"sample_48k":1920,"input":"both","outcome":"muted",
                    "locks":{"microphone":locked,"system":locked}}}});
    }

    #[test]
    fn question_input_needs_both_a_fresh_ticket_and_a_mixed_block() {
        for interrupt in [false, true] {
            let mut s = snapshot();
            let (tx, response) = mpsc::channel();
            let (hold, closed) = mpsc::channel();
            let mut p = Pending {
                before: binding(&s).unwrap(),
                keyboard: true,
                interrupt,
                private: true,
                response,
                accepted: None,
                since: Instant::now(),
            };
            let ready = |p: &mut Pending, s: &Value| p.ready(&binding(s).unwrap(), s);
            tx.send(Ok(Admission {
                generation: if interrupt { 10 } else { 9 },
                hold: Some(QuestionHold {
                    ticket: 3,
                    _until_done: hold,
                }),
            }))
            .unwrap();
            if interrupt {
                s["cue"] = json!({"generation":10,"state":"cancelled","silenced":true});
            }
            assert_eq!(ready(&mut p, &s), Ok(false));
            inputs(&mut s, 2, Some(1920), true);
            assert_eq!(ready(&mut p, &s), Ok(false));
            inputs(&mut s, 3, None, true);
            assert_eq!(ready(&mut p, &s), Ok(false));
            inputs(&mut s, 3, Some(1920), false);
            assert_eq!(ready(&mut p, &s), Ok(false));
            inputs(&mut s, 3, Some(1920), true);
            assert_eq!(ready(&mut p, &s), Ok(true));
            if interrupt {
                s["cue"]["silenced"] = false.into();
                assert_eq!(ready(&mut p, &s), Ok(false));
            }
            s["cue"]["generation"] = 11.into();
            assert!(ready(&mut p, &s).is_err());
            drop(p);
            assert!(matches!(
                closed.try_recv(),
                Err(mpsc::TryRecvError::Disconnected)
            ));
        }
    }

    #[test]
    fn question_input_lost_protection_discards_the_late_transcript() {
        let mut s = snapshot();
        inputs(&mut s, 6, Some(1920), true);
        let (mut voice, flags, tx) = simulated(&s);
        let (until_done, closed) = mpsc::channel();
        voice.job.as_mut().unwrap().hold = Some(Arc::new(QuestionHold {
            ticket: 6,
            _until_done: until_done,
        }));
        voice.automatic_press = true;
        inputs(&mut s, 0, None, true);
        frame(
            &mut voice,
            &egui::Context::default(),
            Some(&s),
            true,
            vec![],
        );
        assert!(flags.cancelled.load(Ordering::Acquire));
        assert!(voice.job.is_none() && voice.draft.is_none() && !voice.automatic_press);
        assert!(tx.send(Ok(Some("late".into()))).is_err());
        assert!(matches!(
            closed.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn question_input_permission_expires_on_focus_scene_device_or_mix_change() {
        for case in 0..6 {
            let mut s = snapshot();
            inputs(&mut s, 0, None, true);
            let mut voice = Voice {
                selected: Some(0),
                keep_inputs: KeepInputs::new(&s, Some(0)),
                ..Default::default()
            };
            match case {
                0 => s["scene"]["version"] = 8.into(),
                1 => voice.selected = Some(1),
                2 => s["mix"]["version"] = 11.into(),
                3 => s["mix"]["input_mute"]["last"]["revision"] = 2.into(),
                4 => s["session_id"] = "next".into(),
                _ => {}
            }
            frame(
                &mut voice,
                &egui::Context::default(),
                Some(&s),
                case != 5,
                vec![],
            );
            assert!(voice.keep_inputs.is_none());
        }
    }
    #[test]
    fn context_change_waits_until_the_operator_handles_a_transcript() {
        let mut voice = Voice::default();
        assert!(!voice.context_busy());
        voice.draft = Some((binding(&snapshot()).unwrap(), "private".into()));
        assert!(voice.context_busy());
        voice.cancel();
        assert!(!voice.context_busy());
    }
    #[test]
    fn automatic_submission_requires_permission_and_a_real_release_for_this_gesture() {
        for case in 0..12 {
            let s = snapshot();
            let route = Route {
                model: "local".into(),
                audience: true,
                review: true,
            };
            let (mut voice, flags, tx) = simulated(&s);
            let ctx = egui::Context::default();
            let key = |pressed| egui::Event::Key {
                key: egui::Key::F8,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            if case != 1 {
                voice.consent = Some(route.clone());
            }
            voice.press();
            frame(&mut voice, &ctx, Some(&s), true, vec![key(true)]);
            flags.ready.store(case != 2, Ordering::Release);
            if case == 3 {
                flags.held.store(false, Ordering::Release);
            }
            if case == 4 {
                voice.job.as_mut().unwrap().started -= Duration::from_secs(31);
            }
            let text = match case {
                8 => "   ",
                9 => "。。。",
                _ => "今天的节目是什么",
            };
            tx.send(Ok(Some(text.into()))).unwrap();
            frame(&mut voice, &ctx, Some(&s), case != 10, vec![key(false)]);
            if case == 5 {
                voice.released = Some(Instant::now() - Duration::from_secs(16));
            }
            let mut other = route.clone();
            if case == 6 {
                other.model = "changed".into();
            }
            if case == 7 {
                other.audience = false;
                other.review = false;
            }
            let cmd = voice.submission(&s, (case != 11).then_some(other));
            if case == 0 {
                let cmd = cmd.expect("matching explicit release");
                assert_eq!(cmd["dictation"]["generation"], 9);
                assert_eq!(cmd["dictation"]["review"], true);
                assert_eq!(cmd["audience"], true);
                assert_eq!(cmd["question"], text);
                assert_eq!(cmd["dictation"]["renderer_pid"], 41);
                assert!(voice.draft.is_none());
            } else {
                assert!(cmd.is_none(), "case {case}");
            }
            assert!(voice.submission(&s, Some(route)).is_none());
        }
    }
    #[test]
    fn pointer_release_and_explicit_disarm_have_distinct_effects() {
        let ctx = egui::Context::default();
        let s = snapshot();
        let route = Route {
            model: "device".into(),
            audience: false,
            review: false,
        };
        for disarm in [false, true] {
            let (mut voice, flags, tx) = simulated(&s);
            voice.job.as_mut().unwrap().keyboard = false;
            voice.consent = Some(route.clone());
            voice.press();
            let pointer = |pressed| egui::Event::PointerButton {
                pos: egui::pos2(20., 20.),
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            frame(&mut voice, &ctx, Some(&s), true, vec![pointer(true)]);
            flags.ready.store(true, Ordering::Release);
            frame(&mut voice, &ctx, Some(&s), true, vec![pointer(false)]);
            if disarm {
                voice.manual();
                voice.consent = Some(route.clone());
            }
            tx.send(Ok(Some("介绍一下你自己".into()))).unwrap();
            frame(&mut voice, &ctx, Some(&s), true, vec![]);
            assert_eq!(voice.submission(&s, Some(route.clone())).is_none(), disarm);
            assert_eq!(voice.draft.is_some(), disarm);
            voice.close();
            assert!(voice.consent.is_none() && voice.draft.is_none());
        }
    }
    #[test]
    fn microphone_waits_for_matching_interrupt_and_silence_in_either_order() {
        for receipt_first in [true, false] {
            let mut s = snapshot();
            s["cue"]["state"] = "speaking".into();
            assert!(should_interrupt(&s));
            let (tx, response) = mpsc::channel();
            let mut pending = Pending {
                before: binding(&s).unwrap(),
                private: false,
                interrupt: true,
                keyboard: true,
                response,
                accepted: None,
                since: Instant::now(),
            };
            let ready = |p: &mut Pending, s: &Value| p.ready(&binding(s).unwrap(), s);
            if receipt_first {
                tx.send(Ok(Admission {
                    generation: 10,
                    hold: None,
                }))
                .unwrap();
                assert_eq!(ready(&mut pending, &s), Ok(false));
            }
            s["cue"] = json!({"generation":10,"state":"cancelled"});
            assert_eq!(ready(&mut pending, &s), Ok(false));
            s["cue"]["silenced"] = true.into();
            if !receipt_first {
                assert_eq!(ready(&mut pending, &s), Ok(false));
                tx.send(Ok(Admission {
                    generation: 10,
                    hold: None,
                }))
                .unwrap();
            }
            assert_eq!(ready(&mut pending, &s), Ok(true));
            s["cue"]["generation"] = 11.into();
            assert!(ready(&mut pending, &s).is_err());
            s["cue"]["generation"] = 10.into();
            s["scene"]["version"] = 3.into();
            assert!(ready(&mut pending, &s).is_err());
            s["scene"]["version"] = 2.into();
            pending.since -= Duration::from_secs(4);
            assert!(ready(&mut pending, &s).is_err());
        }
    }
    #[test]
    fn early_release_disarms_pending_microphone_even_when_editor_is_hidden() {
        let s = snapshot();
        let (tx, response) = mpsc::channel();
        let pending = Pending {
            before: binding(&s).unwrap(),
            private: false,
            interrupt: true,
            keyboard: true,
            response,
            accepted: None,
            since: Instant::now(),
        };
        let mut voice = Voice {
            interrupt: Some(pending),
            ..Default::default()
        };
        frame(
            &mut voice,
            &egui::Context::default(),
            Some(&s),
            true,
            vec![],
        );
        assert!(voice.interrupt.is_none() && voice.job.is_none());
        assert!(
            tx.send(Ok(Admission {
                generation: 10,
                hold: None
            }))
            .is_err()
        );
    }
    #[test]
    fn release_and_focus_loss_cancel_the_right_gesture() {
        let s = snapshot();
        let ctx = egui::Context::default();
        let (mut voice, flags, tx) = simulated(&s);
        let event = |pressed| egui::Event::Key {
            key: egui::Key::F8,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        frame(&mut voice, &ctx, Some(&s), true, vec![event(true)]);
        assert!(flags.held.load(Ordering::Acquire));
        assert!(voice.monitoring_pause());
        frame(&mut voice, &ctx, Some(&s), true, vec![event(false)]);
        assert!(!voice.monitoring_pause());
        assert!(!flags.held.load(Ordering::Acquire));
        assert!(!flags.cancelled.load(Ordering::Acquire));
        frame(&mut voice, &ctx, Some(&s), false, vec![]);
        assert!(flags.cancelled.load(Ordering::Acquire));
        assert!(tx.send(Ok(Some("late".into()))).is_err());
        assert!(voice.draft.is_none());
    }
    #[test]
    fn late_text_is_dropped_on_revisions_cover_or_handoff() {
        let s = snapshot();
        for case in 0..12 {
            let (mut voice, flags, tx) = simulated(&s);
            let mut next = s.clone();
            match case {
                0 => next["session_id"] = "other".into(),
                1 => next["scene"]["version"] = 3.into(),
                2 => next["handoff"]["revision"] = 5.into(),
                3 => next["handoff"]["human"] = true.into(),
                4 => next["standby"]["active"] = true.into(),
                5 => next["cue"]["generation"] = 10.into(),
                6 => next["scene"]["pending"] = true.into(),
                7 => next["scene"]["renderer_pid"] = Value::Null,
                9 => next["scene"]["renderer_pid"] = 42.into(),
                10 => next["dialogue_memory"]["revision"] = 2.into(),
                11 => next["standby"]["revision"] = 2.into(),
                _ => {}
            }
            tx.send(Ok(Some("不能填入问题".into()))).unwrap();
            frame(
                &mut voice,
                &egui::Context::default(),
                (case != 8).then_some(&next),
                true,
                vec![],
            );
            assert!(
                voice.job.is_none()
                    && voice.draft.is_none()
                    && flags.cancelled.load(Ordering::Acquire)
            );
        }
    }
    #[test]
    fn only_explicit_confirmation_copies_the_transcript_to_the_editor() {
        let s = snapshot();
        let (mut voice, _, tx) = simulated(&s);
        tx.send(Ok(Some("  今天天气很好  ".into()))).unwrap();
        let ctx = egui::Context::default();
        frame(&mut voice, &ctx, Some(&s), true, vec![]);
        let mut question = "原有问题".to_owned();
        assert_eq!(voice.draft.as_ref().unwrap().1, "今天天气很好");
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| voice.show(ui, &s, &mut question, None));
                },
            )
        };
        draw(vec![]);
        let pos = draw(vec![])
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.job.text == "替换现有问题" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        let event = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(pos), event(true)]);
        draw(vec![event(false)]);
        assert_eq!(question, "今天天气很好");
        assert!(voice.draft.is_none());
    }
    #[test]
    fn invalid_voice_never_opens_a_device_or_recognizer() {
        assert!(audio::question("".into(), || true, |_| panic!()).is_err());
        assert!(audio::question("missing".into(), || false, |_| panic!()).is_err());
        assert!(transcribe(&[0; 9599], || false).is_err());
        assert!(transcribe(&vec![0; 1440001], || false).is_err());
        assert!(transcribe(&[0; 9600], || true).unwrap().is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "installed Chinese Windows voice and offline recognizer, no hardware capture"]
    fn independent_recognition_from_synthesized_mandarin() {
        let pcm = orange_voice::programme_pcm("今天天气很好。", &|| false)
            .unwrap()
            .unwrap();
        let started = Instant::now();
        let text = transcribe(&pcm, || false).unwrap().unwrap();
        eprintln!(
            "{} synthetic samples recognized in {} ms: {}",
            pcm.len(),
            started.elapsed().as_millis(),
            text
        );
        assert!(text.contains("天气"));
    }
}
