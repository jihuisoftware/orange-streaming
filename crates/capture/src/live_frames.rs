//! Single-slot handoff from native video callbacks to the preview thread.
//! A stopped delegate must never publish a queued frame into a new session.
use super::{Latest, Target};
use image::RgbaImage;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
const MAX_WIDTH: usize = 8192;

pub(super) fn dimensions(w: usize, h: usize, limit: usize) -> Result<(usize, usize)> {
    if w == 0
        || h == 0
        || w > MAX_WIDTH
        || h > MAX_WIDTH
        || w * h > 36_000_000
        || !(1..=3840).contains(&limit)
    {
        return Err("来源尺寸超出支持范围，请调整分辨率或窗口大小");
    }
    let scale = (limit as f64 / w.max(h) as f64).min(1.);
    let fit = |n: usize| ((n as f64 * scale).round() as usize).clamp(1, limit);
    Ok((fit(w), fit(h)))
}

pub(super) fn bgra(
    src: &[u8],
    w: usize,
    h: usize,
    pitch: usize,
    limit: usize,
) -> Result<RgbaImage> {
    let (width, height) = dimensions(w, h, limit)?;
    if pitch < w * 4 || pitch > 65536 || (h - 1) * pitch + w * 4 > src.len() {
        return Err("采集缓冲区行跨度不完整");
    }
    let mut image = RgbaImage::new(width as u32, height as u32);
    for (y, line) in image.as_mut().chunks_exact_mut(width * 4).enumerate() {
        let start = y * h / height * pitch;
        let row = src[start..start + w * 4].as_chunks::<4>().0;
        for (x, p) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [b, g, r, _] = row[x * w / width];
            *p = [r, g, b, 255];
        }
    }
    Ok(image)
}
pub(super) enum Event {
    Image(RgbaImage),
    Idle,
    Hidden(&'static str),
    Resize(usize, usize),
    Stopped(&'static str),
}
#[derive(Default)]
struct State {
    stopped: Option<&'static str>,
    last: Option<Instant>,
    idle: bool,
    published: bool,
    invalidated: Option<Instant>,
    expected: Option<(usize, usize)>,
    instance: Option<u64>,
}
pub(super) struct Delivery {
    owner: Weak<Mutex<Latest>>,
    state: Mutex<State>,
    interval: Duration,
    pub limit: usize,
}
impl Delivery {
    pub fn new(owner: &Weak<Mutex<Latest>>, target: &Target) -> Self {
        let (limit, fps) = match target {
            Target::Camera { max_width, fps, .. } => (*max_width as usize, (*fps).clamp(1, 30)),
            _ => (1920, 30),
        };
        Self {
            owner: owner.clone(),
            state: Default::default(),
            interval: Duration::from_micros(1_000_000 / u64::from(fps)),
            limit,
        }
    }
    pub fn live(&self) -> bool {
        self.owner.strong_count() > 0
    }
    pub fn due(&self, now: Instant) -> bool {
        let state = self.state.lock().unwrap();
        state.stopped.is_none()
            && self.live()
            && state.last.is_none_or(|last| {
                now.saturating_duration_since(last) + Duration::from_millis(2) >= self.interval
            })
    }
    pub fn publish(&self, event: Event, now: Instant) {
        let mut s = self.state.lock().unwrap();
        if s.stopped.is_some() {
            return;
        }
        let Some(slot) = self.owner.upgrade() else {
            return;
        };
        let mut latest = slot.lock().unwrap();
        match event {
            Event::Image(image) => {
                if s.invalidated.is_some_and(|time| now < time)
                    || s.expected
                        .is_some_and(|(w, h)| image.dimensions() != (w as u32, h as u32))
                {
                    return;
                }
                s.published = true;
                let instance = *s.instance.get_or_insert_with(Latest::next_surface);
                s.idle = false;
                s.last = Some(now);
                *latest = Latest {
                    instance: Some(instance),
                    frame: Some(Arc::new(image)),
                    heartbeat: Some(now),
                    ..Default::default()
                };
            }
            Event::Idle => {
                if latest.instance == s.instance
                    && latest.frame.is_some()
                    && latest.problem.is_none()
                {
                    s.idle = true;
                    latest.heartbeat = Some(now);
                }
            }
            Event::Hidden(_) | Event::Stopped(_) | Event::Resize(..) => {
                let reason = match event {
                    Event::Stopped(reason) => {
                        s.stopped = Some(reason);
                        reason
                    }
                    Event::Resize(w, h) => {
                        s.expected = Some((w, h));
                        "来源尺寸变更中"
                    }
                    Event::Hidden(reason) => reason,
                    _ => unreachable!(),
                };
                s.invalidated = Some(now);
                s.idle = false;
                s.instance = None;
                s.last = None;
                latest.instance = None;
                latest.frame = None;
                latest.problem = Some(reason);
            }
        }
    }
    /// Only refresh a surface the platform explicitly reported unchanged,
    /// and only after a fresh check of the selected source's identity.
    pub fn confirm_idle(&self, now: Instant) {
        let s = self.state.lock().unwrap();
        if !s.idle || s.stopped.is_some() {
            return;
        }
        if let Some(slot) = self.owner.upgrade() {
            let mut latest = slot.lock().unwrap();
            if latest.instance == s.instance && latest.frame.is_some() && latest.problem.is_none() {
                latest.heartbeat = Some(now);
            }
        }
    }
    pub fn check(&self) -> Result<Option<Instant>> {
        let s = self.state.lock().unwrap();
        if let Some(e) = s.stopped {
            Err(e)
        } else {
            Ok(s.last)
        }
    }
    /// Fence this observer before stopping its stream. An already failed
    /// delegate or an unopened surface cannot opt into a new capture.
    pub fn suspend_window(&self) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        if let Some(error) = s.stopped {
            return Err(error);
        }
        if !s.published {
            return Err("所选窗口已隐藏或最小化");
        }
        s.stopped = Some("窗口已隐藏或最小化");
        if let Some(slot) = self.owner.upgrade() {
            *slot.lock().unwrap() = Latest {
                problem: s.stopped,
                ..Default::default()
            };
        }
        Ok(())
    }
    pub fn close(&self) {
        self.state.lock().unwrap().stopped = Some("采集已结束");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Target {
        Target::Display {
            handle: 1,
            device: "test-display".into(),
        }
    }
    #[test]
    fn padded_bgra_scales_without_touching_extra_bytes() {
        let bytes = [
            3, 2, 1, 255, 6, 5, 4, 128, 99, 99, 99, 99, 9, 8, 7, 0, 0, 0, 0, 255,
        ];
        let img = bgra(&bytes, 2, 2, 12, 1920).unwrap();
        assert_eq!(
            img.as_raw(),
            &[1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 0, 0, 0, 255]
        );
        assert_eq!(dimensions(6016, 3384, 1920), Ok((1920, 1080)));
        assert_eq!(dimensions(1080, 1920, 640), Ok((360, 640)));
        assert_eq!(
            dimensions(0, 3, 30).err(),
            Some("来源尺寸超出支持范围，请调整分辨率或窗口大小")
        );
        assert!(dimensions(usize::MAX, 1, 1).is_err());
        for stride in [7, 13, usize::MAX] {
            assert!(bgra(&bytes, 2, 2, stride, 1920).is_err())
        }
    }
    #[test]
    fn window_retirement_fences_reordered_resize_and_late_idle_callbacks() {
        let source = Arc::new(Mutex::new(Latest::default()));
        let window = Target::Window {
            handle: 23,
            process: 4,
            thread: 8,
            class: "test".into(),
        };
        let make = || Delivery::new(&Arc::downgrade(&source), &window);
        let now = Instant::now();
        let first = make();
        assert!(first.suspend_window().is_err());
        first.publish(Event::Image(RgbaImage::new(4, 2)), now);
        let marker = source.lock().unwrap().instance;
        let resized = now + Duration::from_millis(110);
        first.publish(Event::Resize(8, 4), resized);
        first.publish(Event::Image(RgbaImage::new(8, 4)), now);
        first.publish(Event::Image(RgbaImage::new(4, 2)), resized);
        first.publish(Event::Idle, resized);
        assert!(source.lock().unwrap().sample(resized).is_err());
        first.publish(Event::Image(RgbaImage::new(8, 4)), resized);
        assert_ne!(source.lock().unwrap().instance, marker);
        first.publish(Event::Hidden("暂停"), resized);
        first.suspend_window().unwrap();
        assert_eq!(source.lock().unwrap().problem, Some("窗口已隐藏或最小化"));
        let second = make();
        second.publish(Event::Idle, resized);
        first.publish(Event::Image(RgbaImage::new(8, 4)), resized);
        assert!(source.lock().unwrap().sample(resized).is_err());
        second.publish(Event::Image(RgbaImage::new(6, 4)), resized);
        first.publish(Event::Stopped("旧会话"), resized);
        assert_eq!(source.lock().unwrap().sample(resized).unwrap().width(), 6);
        second.publish(Event::Stopped("撤权"), resized);
        assert_eq!(second.suspend_window(), Err("撤权"));
    }
    #[test]
    fn idle_cannot_resurrect_a_hidden_frame_and_late_callbacks_stay_fenced() {
        let owner = Arc::new(Mutex::new(Latest::default()));
        let sink = Delivery::new(&Arc::downgrade(&owner), &screen());
        let now = Instant::now();
        sink.publish(Event::Image(RgbaImage::new(2, 2)), now);
        let first = owner.lock().unwrap().instance;
        let later = now + Duration::from_secs(1);
        assert!(owner.lock().unwrap().sample(later).is_err());
        sink.confirm_idle(later);
        assert!(owner.lock().unwrap().sample(later).is_err());
        sink.publish(Event::Idle, later);
        let later = later + Duration::from_secs(2);
        sink.confirm_idle(later);
        assert!(owner.lock().unwrap().sample(later).is_ok());
        sink.publish(Event::Hidden("隐藏"), later);
        sink.confirm_idle(later);
        sink.publish(Event::Idle, later);
        assert!(owner.lock().unwrap().sample(later).is_err());
        sink.publish(Event::Image(RgbaImage::new(3, 3)), later);
        assert_ne!(first, owner.lock().unwrap().instance);
        sink.publish(Event::Stopped("关闭"), later);
        assert_eq!(sink.check(), Err("关闭"));
        let next = Delivery::new(&Arc::downgrade(&owner), &screen());
        next.publish(Event::Image(RgbaImage::new(4, 4)), later);
        sink.publish(Event::Image(RgbaImage::new(5, 5)), later);
        assert_eq!(owner.lock().unwrap().sample(later).unwrap().width(), 4);
        next.close();
        assert!(!next.due(later + Duration::from_secs(1)));
    }
    #[test]
    fn camera_limits_are_local_and_dropping_the_last_consumer_stops_delivery() {
        let owner = Arc::new(Mutex::new(Latest::default()));
        let cam = Target::Camera {
            group: "one".into(),
            stream: "video".into(),
            fps: 15,
            max_width: 640,
        };
        let sink = Delivery::new(&Arc::downgrade(&owner), &cam);
        assert_eq!(sink.limit, 640);
        let now = Instant::now();
        sink.publish(Event::Image(RgbaImage::new(1, 1)), now);
        assert!(!sink.due(now + Duration::from_millis(33)));
        assert!(sink.due(now + Duration::from_millis(67)));
        drop(owner);
        assert!(!sink.live());
        assert!(!sink.due(now + Duration::from_secs(1)));
    }
}
