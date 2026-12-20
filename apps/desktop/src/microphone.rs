//! Push-to-talk capture. Raw device samples are kept in one bounded memory buffer per gesture.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use eframe::egui;
use orange_voice::recognition::{MAX_SECONDS, Prepared, resample, transcribe_prepared};
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

struct Device {
    label: String,
    device: cpal::Device,
}
enum Update {
    Listening(String),
    Recognizing,
    Text(String),
    Error(String),
}
pub enum Input {
    Pressed,
    Question(String, bool),
}

struct Flags {
    held: AtomicBool,
    cancelled: AtomicBool,
    level: AtomicU32,
}

struct Capture {
    keyboard: bool,
    flags: Arc<Flags>,
    release: mpsc::Sender<()>,
    updates: mpsc::Receiver<Update>,
    started: Instant,
}
impl Capture {
    fn finish(&self) {
        if self.flags.held.swap(false, Ordering::AcqRel) {
            let _ = self.release.send(());
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.flags.cancelled.store(true, Ordering::Release);
        self.finish();
    }
}

/// Record interleaved device channels into mono float samples and report their peak level.
fn append<T: SizedSample + Copy>(
    dest: &mut Vec<f32>,
    data: &[T],
    channels: usize,
    cap: usize,
) -> f32
where
    f32: FromSample<T>,
{
    let mut peak = 0.0_f32;
    for frame in data
        .chunks_exact(channels)
        .take(cap.saturating_sub(dest.len()))
    {
        let mono = frame
            .iter()
            .map(|&sample| <f32 as FromSample<T>>::from_sample_(sample))
            .sum::<f32>()
            / channels as f32;
        let mono = if mono.is_finite() {
            mono.clamp(-1., 1.)
        } else {
            0.
        };
        dest.push(mono);
        peak = peak.max(mono.abs());
    }
    peak
}

fn input_stream<T: SizedSample + Copy>(
    device: &cpal::Device,
    config: &StreamConfig,
    flags: Arc<Flags>,
    samples: Arc<Mutex<Vec<f32>>>,
    fault: mpsc::Sender<String>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let cap = config.sample_rate.0 as usize * MAX_SECONDS as usize;
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _| {
            if !flags.held.load(Ordering::Acquire) {
                return;
            }
            let mut buffer = samples.lock().expect("microphone samples");
            if flags.held.load(Ordering::Acquire) {
                let peak = append(&mut buffer, data, channels, cap);
                flags
                    .level
                    .store((peak * 1000.).round() as u32, Ordering::Relaxed);
            }
        },
        move |error| {
            let _ = fault.send(error.to_string());
        },
        None,
    )?)
}

fn record(
    device: Option<cpal::Device>,
    flags: &Arc<Flags>,
    released: mpsc::Receiver<()>,
    send: &impl Fn(Update),
) -> Result<Option<String>> {
    let device = device
        .or_else(|| cpal::default_host().default_input_device())
        .ok_or("没有可用的默认麦克风，请连接设备或打字")?;
    let supported = device
        .default_input_config()
        .map_err(|e| format!("无法读取麦克风设置：{e}"))?;
    let format = supported.sample_format();
    let config = supported.config();
    let rate = config.sample_rate.0;
    if !(8000..=192000).contains(&rate) || !(1..=32).contains(&config.channels) {
        return Err("设备采样率或通道数暂不支持，请切换麦克风".into());
    }
    if !flags.held.load(Ordering::Acquire) {
        return Err("按住时间太短，请重新提问".into());
    }
    let samples = Arc::new(Mutex::new(Vec::with_capacity(
        rate as usize * MAX_SECONDS as usize,
    )));
    let (fault, errors) = mpsc::channel();
    macro_rules! open {
        ($ty:ty) => {
            input_stream::<$ty>(
                &device,
                &config,
                Arc::clone(flags),
                Arc::clone(&samples),
                fault,
            )
        };
    }
    let stream = match format {
        SampleFormat::F32 => open!(f32),
        SampleFormat::F64 => open!(f64),
        SampleFormat::I16 => open!(i16),
        SampleFormat::I24 => open!(cpal::I24),
        SampleFormat::I32 => open!(i32),
        SampleFormat::I8 => open!(i8),
        SampleFormat::I64 => open!(i64),
        SampleFormat::U8 => open!(u8),
        SampleFormat::U16 => open!(u16),
        SampleFormat::U32 => open!(u32),
        SampleFormat::U64 => open!(u64),
        _ => return Err(format!("设备格式 {format:?} 暂不支持").into()),
    }
    .map_err(|e| format!("无法打开麦克风。请检查 Windows 麦克风隐私设置和设备连接：{e}"))?;
    if !flags.held.load(Ordering::Acquire) {
        return Err("按住时间太短，请重新提问".into());
    }
    stream.play().map_err(|e| format!("无法开始录音：{e}"))?;
    send(Update::Listening(
        device.name().unwrap_or_else(|_| "麦克风".into()),
    ));
    let deadline = Instant::now() + Duration::from_secs(u64::from(MAX_SECONDS));
    let prepared = Prepared::prepare().ok();
    while flags.held.load(Ordering::Acquire) && Instant::now() < deadline {
        if let Ok(error) = errors.try_recv() {
            return Err(format!("麦克风已断开或采集失败：{error}").into());
        }
        if released.recv_timeout(Duration::from_millis(40)).is_ok() {
            break;
        }
    }
    flags.held.store(false, Ordering::Release);
    drop(stream);
    let cancelled = || flags.cancelled.load(Ordering::Acquire);
    if cancelled() {
        return Ok(None);
    }
    if let Ok(error) = errors.try_recv() {
        return Err(format!("采集失败：{error}").into());
    }
    let raw = std::mem::take(&mut *samples.lock().expect("microphone samples"));
    send(Update::Recognizing);
    let pcm = resample(&raw, rate)?;
    drop(raw);
    transcribe_prepared(prepared, &pcm, cancelled)
}

#[derive(Default)]
pub struct Microphone {
    devices: Vec<Device>,
    selected: Option<usize>,
    capture: Option<Capture>,
    keyboard: bool,
    listed: bool,
    review: bool,
    status: String,
    last_text: String,
}
impl Microphone {
    fn refresh(&mut self) -> Result<()> {
        let previous = self
            .selected
            .and_then(|i| self.devices.get(i))
            .map(|d| d.label.clone());
        let mut devices: Vec<Device> = Vec::new();
        for device in cpal::default_host().input_devices()? {
            let name = device.name()?;
            let serial = devices
                .iter()
                .filter(|d| d.label == name || d.label.starts_with(&format!("{name} (")))
                .count();
            let label = if serial == 0 {
                name
            } else {
                format!("{name} ({})", serial + 1)
            };
            devices.push(Device { label, device });
        }
        self.selected = previous
            .as_deref()
            .and_then(|s| devices.iter().position(|d| d.label == s));
        self.devices = devices;
        if previous.is_some() && self.selected.is_none() {
            self.status = "之前选择的麦克风已断开，请重新选择输入设备。".into();
        }
        Ok(())
    }
    pub fn begin(&mut self, ctx: &egui::Context) {
        self.capture = None;
        self.last_text.clear();
        self.status = "正在打开麦克风…".into();
        let device = self
            .selected
            .and_then(|i| self.devices.get(i))
            .map(|d| d.device.clone());
        let flags = Arc::new(Flags {
            held: true.into(),
            cancelled: false.into(),
            level: 0.into(),
        });
        let (release, released) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        let shared = Arc::clone(&flags);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            };
            let result = record(device, &shared, released, &send);
            shared.held.store(false, Ordering::Release);
            if !shared.cancelled.load(Ordering::Acquire) {
                match result {
                    Ok(Some(text)) => send(Update::Text(text)),
                    Err(e) => send(Update::Error(e.to_string())),
                    _ => (),
                }
            }
        });
        self.capture = Some(Capture {
            keyboard: self.keyboard,
            flags,
            release,
            updates,
            started: Instant::now(),
        });
    }
    pub fn cancel(&mut self) {
        if self.capture.take().is_some() {
            self.status = "本次语音输入已取消".into();
        }
    }
    /// Handle release even if the recording button has scrolled outside the visible area.
    pub fn guard(&mut self, ctx: &egui::Context) {
        if self.capture.is_none() {
            return;
        }
        if !ctx.input(|i| i.focused && !i.key_pressed(egui::Key::Escape)) {
            self.cancel();
            return;
        }
        if let Some(job) = &self.capture {
            let held = ctx.input(|i| {
                if job.keyboard {
                    i.key_down(egui::Key::F8) && !i.key_released(egui::Key::F8)
                } else {
                    i.pointer.primary_down()
                        && !i.pointer.button_released(egui::PointerButton::Primary)
                }
            });
            if !held {
                job.finish();
            }
        }
        ctx.request_repaint_after(Duration::from_millis(35));
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Input> {
        if !self.listed {
            self.listed = true;
            if let Err(e) = self.refresh() {
                self.status = format!("读取输入设备失败：{e}");
            }
        }
        let mut finished = None;
        if let Some(job) = &self.capture {
            loop {
                let e = match job.updates.try_recv() {
                    Ok(event) => event,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if finished.is_none() {
                            self.status = "语音输入任务已结束，请重新提问".into();
                            finished = Some(None);
                        }
                        break;
                    }
                };
                match e {
                    Update::Listening(label) => self.status = format!("正在收音 · {label}"),
                    Update::Recognizing => self.status = "正在本机转写…".into(),
                    Update::Text(text) => {
                        self.last_text = text.clone();
                        self.status = "已转写".into();
                        finished = Some(Some(text));
                    }
                    Update::Error(e) => {
                        self.status = e;
                        finished = Some(None);
                    }
                }
            }
        }
        if let Some(result) = finished {
            self.capture = None;
            if let Some(text) = result {
                return Some(Input::Question(text, !self.review));
            }
        }
        ui.add_enabled_ui(self.capture.is_none(), |ui| {
            ui.checkbox(&mut self.review, "先校对转写再发送");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("orange-microphone")
                    .width(126.)
                    .selected_text(
                        self.selected
                            .and_then(|i| self.devices.get(i))
                            .map_or("系统默认麦克风", |d| d.label.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.selected, None, "系统默认麦克风");
                        for (i, dev) in self.devices.iter().enumerate() {
                            ui.selectable_value(&mut self.selected, Some(i), &dev.label);
                        }
                    });
                if ui.button("刷新设备").clicked()
                    && let Err(e) = self.refresh()
                {
                    self.status = format!("读取设备失败：{e}");
                }
            });
        });
        let pointer_press = ui
            .add(egui::Button::new("按住说话 · F8").sense(egui::Sense::click_and_drag()))
            .is_pointer_button_down_on()
            && ui.input(|i| i.focused && i.pointer.button_pressed(egui::PointerButton::Primary));
        let key_press = ui.input(|i| {
            i.focused
                && i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::F8,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
        });
        if (pointer_press || key_press)
            && self
                .capture
                .as_ref()
                .is_none_or(|job| !job.flags.held.load(Ordering::Acquire))
        {
            self.keyboard = key_press;
            return Some(Input::Pressed);
        }
        if let Some(job) = &self.capture
            && job.flags.held.load(Ordering::Acquire)
        {
            let level = job.flags.level.load(Ordering::Relaxed) as f32 / 1000.;
            ui.add(egui::ProgressBar::new(level.sqrt()).text(format!(
                "输入电平 · {:.1} 秒",
                job.started.elapsed().as_secs_f32()
            )));
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if !self.last_text.is_empty() {
            ui.label(format!("转写：{}", self.last_text));
        }
        if self.capture.is_some() && ui.button("取消语音输入").clicked() {
            self.cancel();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_downmix_respects_capacity_and_reports_level() {
        let mut mono = Vec::new();
        let level = append(&mut mono, &[1_f32, -1., 0.75, 0.25, 1., 1.], 2, 2);
        assert_eq!(mono, [0., 0.5]);
        assert_eq!(level, 0.5);
        append(&mut mono, &[1_f32, 1.], 2, 2);
        assert_eq!(mono.len(), 2);
    }

    fn simulated_capture(
        keyboard: bool,
    ) -> (
        Microphone,
        Arc<Flags>,
        mpsc::Receiver<()>,
        mpsc::Sender<Update>,
    ) {
        let flags = Arc::new(Flags {
            held: true.into(),
            cancelled: false.into(),
            level: 0.into(),
        });
        let (release, released) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        let mic = Microphone {
            listed: true,
            capture: Some(Capture {
                flags: Arc::clone(&flags),
                keyboard,
                release,
                updates,
                started: Instant::now(),
            }),
            ..Default::default()
        };
        (mic, flags, released, tx)
    }

    #[test]
    fn releasing_f8_closes_input_and_transcript_is_delivered_once() {
        let (mut mic, flags, released, tx) = simulated_capture(true);
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| mic.guard(ctx));
        assert!(!flags.held.load(Ordering::Acquire));
        assert!(released.try_recv().is_ok());
        tx.send(Update::Text("你好".into())).unwrap();
        drop(tx);
        let mut delivered = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(Input::Question(text, true)) = mic.ui(ui) {
                        delivered.push(text)
                    }
                });
            });
        }
        assert_eq!(delivered, ["你好"]);
    }

    #[test]
    fn losing_focus_discards_late_input() {
        let (mut mic, flags, _, tx) = simulated_capture(false);
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                focused: false,
                ..Default::default()
            },
            |ctx| mic.guard(ctx),
        );
        assert!(flags.cancelled.load(Ordering::Acquire));
        assert!(tx.send(Update::Text("过期".into())).is_err());
    }

    #[test]
    fn shortcut_starts_once_and_repeat_is_ignored() {
        let mut mic = Microphone {
            listed: true,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut starts = 0;
        for repeat in [false, true] {
            let key = egui::Event::Key {
                key: egui::Key::F8,
                physical_key: Some(egui::Key::F8),
                pressed: true,
                repeat,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = ctx.run(
                egui::RawInput {
                    focused: true,
                    events: vec![key],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if matches!(mic.ui(ui), Some(Input::Pressed)) {
                            starts += 1;
                        }
                    });
                },
            );
        }
        assert_eq!(starts, 1);
        assert!(mic.keyboard);
    }

    #[test]
    #[ignore = "enumerates Windows input endpoints only; never starts a capture stream"]
    fn enumerate_windows_inputs_without_recording() {
        let mut mic = Microphone::default();
        mic.refresh().unwrap();
        let host = cpal::default_host();
        let default = host
            .default_input_device()
            .expect("no default input endpoint");
        let config = default.default_input_config().unwrap();
        eprintln!(
            "{} named WASAPI inputs; default format {:?}, {} Hz, {} channels",
            mic.devices.len(),
            config.sample_format(),
            config.sample_rate().0,
            config.channels()
        );
        assert!(!mic.devices.is_empty());
    }
}
