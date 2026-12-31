//! Local acquisition threads publish replaceable frames. Consumers never
//! block on an OS capture call and sample every source once per programme tick.
use image::RgbaImage;
use orange_program::scene::capture::{Bindings, Frames, Kind, Target};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
/// Request user-initiated scheduling on a dedicated media thread.
/// Do not call from a shared thread pool. Higher inherited classes are preserved.
pub fn schedule_media_thread() {
    unsafe extern "C" {
        fn qos_class_self() -> libc::c_uint;
        fn pthread_set_qos_class_self_np(class: libc::c_uint, relative: libc::c_int)
        -> libc::c_int;
    }
    // SAFETY: only the calling thread is affected. These threads perform
    // dedicated media work for their lifetime. Preserve a higher inherited QoS.
    unsafe {
        let requested = dispatch2::DispatchQoS::UserInitiated.0;
        if qos_class_self() < requested {
            let _ = pthread_set_qos_class_self_np(requested, 0);
        }
    }
}
pub mod audio;
#[cfg(any(target_os = "macos", test))]
mod live_frames;
#[cfg(target_os = "macos")]
mod mac;
pub mod player;
pub mod quality;
#[cfg(any(windows, unix))]
pub mod shared;
#[cfg(windows)]
mod win;

#[derive(Clone, PartialEq, Eq)]
pub struct Scope {
    #[cfg(any(windows, unix))]
    key: [u8; 32],
    #[cfg(any(windows, unix))]
    worker: std::path::PathBuf,
}
#[derive(Clone)]
pub struct Choice {
    pub target: Target,
    pub label: String,
}
/// Check only the previously selected handle, class, process and thread.
#[cfg(windows)]
pub fn selected_window_available(target: &Target) -> bool {
    matches!(target, Target::Window { .. }) && win::visible(target).unwrap_or(false)
}
pub fn choices(kind: Kind) -> Result<Vec<Choice>, &'static str> {
    #[cfg(windows)]
    {
        win::choices(kind)
    }
    #[cfg(target_os = "macos")]
    {
        mac::choices(kind)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = kind;
        Err("此平台尚未接入采集设备")
    }
}

/// Resolve only the dedicated diagnostic window in this process. Never
/// enumerate candidate titles or fall back to a display on lookup failure.
pub fn own_test_window(title: &str) -> Result<Target, &'static str> {
    #[cfg(windows)]
    {
        win::own_test_window(title)
    }
    #[cfg(target_os = "macos")]
    {
        mac::own_test_window(title)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = title;
        Err("当前系统不支持窗口自检")
    }
}
#[derive(Default)]
struct Latest {
    instance: Option<u64>,
    // A broker keeps its public identity when its underlying surface changes.
    interruptions: u64,
    frame: Option<Arc<RgbaImage>>,
    heartbeat: Option<Instant>,
    problem: Option<&'static str>,
    ended: bool,
}
impl Latest {
    #[cfg(any(windows, target_os = "macos", test))]
    fn next_surface() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }
    fn disconnected(&mut self, target: &Target, error: &'static str) -> bool {
        // Window handles may be recycled. A closed window or display needs
        // explicit rebinding. A previously streaming camera keeps its exact
        // device group and stream identifier, never a fallback camera.
        let retry =
            !self.ended && matches!(target, Target::Camera { .. }) && self.heartbeat.is_some();
        self.frame = None;
        self.instance = None;
        self.ended = !retry;
        self.problem = Some(if retry {
            "摄像头中断，正在重连原设备"
        } else {
            error
        });
        retry
    }
    fn sample(&self, now: Instant) -> Result<Arc<RgbaImage>, &'static str> {
        if let Some(problem) = self.problem {
            return Err(problem);
        }
        if self
            .heartbeat
            .is_some_and(|last| now.saturating_duration_since(last) > Duration::from_millis(500))
        {
            return Err("采集超时，等待恢复");
        }
        self.frame.clone().ok_or("等待第一帧")
    }
}
type Source = Arc<Mutex<Latest>>;
type Pool = HashMap<(Option<[u8; 32]>, Target), Weak<Mutex<Latest>>>;

fn retry_after<T>(owner: &Weak<T>, attempt: u32) -> bool {
    let seconds = 1 << attempt.min(3);
    for _ in 0..seconds * 10 {
        if owner.strong_count() == 0 {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    owner.strong_count() > 0
}

// Capture calls stay off the render thread. At process exit, dropping just
// the source Arc is insufficient: WinRT can still be releasing a frame pool.
#[derive(Default)]
struct Workers(Mutex<Vec<std::thread::JoinHandle<()>>>);
static WORKERS: Workers = Workers(Mutex::new(Vec::new()));
impl Workers {
    fn track(&self, handle: std::thread::JoinHandle<()>) {
        let mut workers = self.0.lock().unwrap();
        workers.retain(|worker| !worker.is_finished());
        workers.push(handle);
    }
    fn drain(&self, timeout: Duration) -> Result<(), &'static str> {
        let start = Instant::now();
        let mut failed = false;
        loop {
            let (done, empty) = {
                let mut workers = self.0.lock().unwrap();
                let done: Vec<_> = workers.extract_if(.., |w| w.is_finished()).collect();
                (done, workers.is_empty())
            };
            for task in done {
                failed |= task.join().is_err();
            }
            if empty {
                return if failed {
                    Err("采集线程异常退出")
                } else {
                    Ok(())
                };
            }
            if start.elapsed() >= timeout {
                return Err("等待采集线程释放超时");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
/// Call after all subscribers and runtimes are dropped, never on a scene cut.
pub fn wait_for_video_shutdown(timeout: Duration) -> Result<(), &'static str> {
    WORKERS.drain(timeout)
}
static AUDIO_WORKERS: Workers = Workers(Mutex::new(Vec::new()));
pub fn wait_for_capture_shutdown(timeout: Duration) -> Result<(), &'static str> {
    let start = Instant::now();
    let video = wait_for_video_shutdown(timeout);
    let audio = AUDIO_WORKERS.drain(timeout.saturating_sub(start.elapsed()));
    video.and(audio)
}

fn acquire(target: &Target, scope: Option<&Scope>) -> Source {
    #[cfg(any(windows, unix))]
    let key = (scope.map(|s| s.key), target.clone());
    #[cfg(not(any(windows, unix)))]
    let key = (None, target.clone());
    let _ = scope;
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    let mut pool = POOL.get_or_init(Default::default).lock().unwrap();
    pool.retain(|_, s| s.strong_count() > 0);
    if let Some(source) = pool.get(&key).and_then(Weak::upgrade)
        && !source.lock().unwrap().ended
    {
        return source;
    }
    let shared = Source::default();
    let weak = Arc::downgrade(&shared);
    pool.insert(key, weak.clone());
    let scope = scope.cloned();
    let target = target.clone();
    let result = std::thread::Builder::new()
        .name("video-input".into())
        .spawn(move || {
            let mut attempt = 0;
            while weak.strong_count() > 0 {
                let result = match &scope {
                    #[cfg(any(windows, unix))]
                    Some(s) => shared::receive(s, &target, &weak),
                    #[cfg(windows)]
                    None => win::capture(&target, &weak),
                    #[cfg(target_os = "macos")]
                    None => mac::capture(&target, &weak),
                    #[cfg(not(any(windows, target_os = "macos")))]
                    _ => Err("此平台尚未接入采集设备"),
                };
                let Some(state) = weak.upgrade() else { break };
                let retry = {
                    let mut latest = state.lock().unwrap();
                    if latest.frame.is_some() {
                        attempt = 0;
                    }
                    latest.disconnected(&target, result.err().unwrap_or("采集已停止，请重选来源"))
                };
                drop(state);
                if !retry || !retry_after(&weak, attempt) {
                    break;
                }
                attempt = (attempt + 1).min(3);
            }
        });
    if let Ok(handle) = result {
        WORKERS.track(handle);
    } else {
        *shared.lock().unwrap() = Latest {
            problem: Some("无法启动采集线程"),
            ended: true,
            ..Latest::default()
        };
    }
    shared
}

#[derive(Default)]
pub struct Inputs {
    scope: Option<Scope>,
    slots: BTreeMap<u32, (Target, Source)>,
    last_good: Mutex<BTreeMap<u32, (Option<u64>, u64)>>,
}
#[derive(Default)]
pub struct Snapshot {
    /// Random per-producer markers, never a device ID or access credential.
    pub instances: BTreeMap<u32, u64>,
    pub frames: Frames,
    pub issues: BTreeMap<u32, &'static str>,
}
impl Inputs {
    pub fn sync(&mut self, bindings: Bindings) {
        self.sync_in(bindings, None);
    }
    pub fn sync_in(&mut self, bindings: Bindings, scope: Option<&Scope>) {
        if self.scope.as_ref() != scope {
            self.slots.clear();
            self.last_good.get_mut().unwrap().clear();
            self.scope = scope.cloned();
        }
        if self.slots.len() == bindings.len()
            && bindings
                .iter()
                .all(|(id, t)| self.slots.get(id).is_some_and(|(old, _)| old == t))
        {
            return;
        }
        self.last_good.get_mut().unwrap().retain(|id, _| {
            bindings
                .get(id)
                .is_some_and(|target| self.slots.get(id).is_some_and(|(old, _)| old == target))
        });
        // Keep the previous handles alive until the replacement has subscribed.
        self.slots = bindings
            .into_iter()
            .map(|(id, target)| {
                let source = acquire(&target, scope);
                (id, (target, source))
            })
            .collect();
    }
    /// The desk must never approve a previous binding's last frame.
    pub fn bound_to(&self, id: u32, target: &Target) -> bool {
        self.slots
            .get(&id)
            .is_some_and(|(bound, _)| bound == target)
    }
    /// Scene sampling consumes any interruption missed between programme ticks.
    pub fn sample_for(&self, scene: &orange_program::scene::Scene) -> Snapshot {
        let mut snapshot = self.read(true);
        scene.enforce_capture_sizes(&mut snapshot.frames, &mut snapshot.issues);
        snapshot
    }
    pub fn check_sizes(&self, scene: &orange_program::scene::Scene) -> Result<(), &'static str> {
        if scene
            .layers
            .iter()
            .any(|l| l.capture_size.is_some() && l.needs_capture())
            && let Some(error) = self.sample_for(scene).issues.values().next()
        {
            return Err(*error);
        }
        Ok(())
    }

    /// Read the current surface for inspection without acknowledging losses
    /// on behalf of the scene's delay and hold queues.
    pub fn sample(&self) -> Snapshot {
        self.read(false)
    }

    fn read(&self, scene_tick: bool) -> Snapshot {
        let mut result = Snapshot::default();
        let mut seen = HashMap::new();
        let mut last_good = scene_tick.then(|| self.last_good.lock().unwrap());
        let now = Instant::now();
        for (&id, (_, source)) in &self.slots {
            let (frame, instance, interruptions) =
                seen.entry(Arc::as_ptr(source)).or_insert_with(|| {
                    let s = source.lock().unwrap();
                    (s.sample(now), s.instance, s.interruptions)
                });
            if let Some(marker) = *instance {
                result.instances.insert(id, marker);
            }
            match frame {
                Ok(img) => {
                    // Only readers that actually missed an interruption need
                    // a gap. Flush old delay/hold history before the next frame.
                    let stamp = (*instance, *interruptions);
                    if last_good
                        .as_mut()
                        .and_then(|history| history.insert(id, stamp))
                        .is_some_and(|old| old != stamp)
                    {
                        result.issues.insert(id, "采集已恢复，正在清除中断前的画面");
                    } else {
                        result.frames.insert(id, img.clone());
                    }
                }
                Err(e) => {
                    if let Some(history) = &mut last_good {
                        history.remove(&id);
                    }
                    result.issues.insert(id, *e);
                }
            }
        }
        result
    }
    pub fn wait_ready(&self, timeout: Duration) -> Result<(), &'static str> {
        self.wait_ready_while(timeout, || true)
    }
    pub fn wait_ready_while(
        &self,
        timeout: Duration,
        valid: impl Fn() -> bool,
    ) -> Result<(), &'static str> {
        let end = Instant::now() + timeout;
        loop {
            if !valid() {
                return Err("采集准备已取消");
            }
            let snapshot = self.sample();
            if snapshot.issues.is_empty() {
                return Ok(());
            }
            if let Some(problem) = snapshot.issues.values().find(|p| **p != "等待第一帧") {
                return Err(*problem);
            }
            if Instant::now() >= end {
                return Err("采集未就绪，请检查来源后重试");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shutdown_waits_for_final_release_without_stopping_live_sources() {
        let workers = Workers::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let (freed, done) = std::sync::mpsc::channel();
        workers.track(std::thread::spawn(move || {
            rx.recv().unwrap();
            freed.send(()).unwrap();
        }));
        assert!(workers.drain(Duration::ZERO).is_err());
        assert!(done.try_recv().is_err());
        tx.send(()).unwrap();
        workers.drain(Duration::from_secs(2)).unwrap();
        done.try_recv().unwrap();
        workers.drain(Duration::ZERO).unwrap();
    }
    #[test]
    fn terminal_camera_failure_does_not_reopen_a_revoked_device() {
        let camera = Target::Camera {
            group: "test".into(),
            stream: "video".into(),
            max_width: 1280,
            fps: 25,
        };
        let mut state = Latest {
            ended: true,
            frame: Some(Arc::new(RgbaImage::new(5, 5))),
            heartbeat: Some(Instant::now()),
            ..Default::default()
        };
        assert!(!state.disconnected(&camera, "permission withdrawn"));
        assert!(state.ended);
        assert_eq!(state.problem, Some("permission withdrawn"));
        assert!(state.frame.is_none());
    }

    #[test]
    fn reconnect_only_an_already_active_camera_and_never_reuse_a_window() {
        let camera = Target::Camera {
            group: "device".into(),
            stream: "color".into(),
            max_width: 640,
            fps: 25,
        };
        let mut initial = Latest::default();
        assert!(!initial.disconnected(&camera, "permission denied"));
        assert!(initial.ended);
        assert_eq!(initial.problem, Some("permission denied"));
        let mut live = Latest {
            heartbeat: Some(Instant::now()),
            frame: Some(Arc::new(RgbaImage::new(2, 2))),
            ..Default::default()
        };
        assert!(live.disconnected(&camera, "lost"));
        assert!(live.frame.is_none() && !live.ended && live.sample(Instant::now()).is_err());
        assert!(live.disconnected(&camera, "missing on second attempt"));
        live.problem = None;
        live.heartbeat = Some(Instant::now());
        live.frame = Some(Arc::new(RgbaImage::new(4, 2)));
        assert_eq!(live.sample(Instant::now()).unwrap().width(), 4);
        let closed = Target::Window {
            handle: 1,
            thread: 2,
            process: 3,
            class: "a".into(),
        };
        assert!(!live.disconnected(&closed, "closed"));
        assert!(live.ended);
        assert!(!live.disconnected(
            &Target::Display {
                handle: 4,
                device: "a".into()
            },
            "disconnected"
        ));
        assert!(!retry_after(&Weak::<()>::new(), 5));
    }
    #[test]
    fn duplicate_layers_share_one_frame_and_stalled_sources_are_isolated() {
        let src = Source::default();
        let t = Target::Display {
            handle: 1,
            device: "mock".into(),
        };
        let other = Source::default();
        let inputs = Inputs {
            scope: None,
            last_good: Default::default(),
            slots: BTreeMap::from([
                (1, (t.clone(), src.clone())),
                (2, (t.clone(), src.clone())),
                (3, (t, other.clone())),
            ]),
        };
        let img = Arc::new(RgbaImage::new(4, 2));
        *src.lock().unwrap() = Latest {
            instance: None,
            interruptions: 0,
            heartbeat: Some(Instant::now()),
            frame: Some(img.clone()),
            problem: None,
            ended: false,
        };
        *other.lock().unwrap() = Latest {
            instance: None,
            interruptions: 0,
            heartbeat: Some(Instant::now() - Duration::from_secs(2)),
            frame: Some(img.clone()),
            problem: None,
            ended: false,
        };
        let snap = inputs.sample();
        assert!(Arc::ptr_eq(&snap.frames[&1], &snap.frames[&2]));
        assert_eq!(snap.frames.len(), 2);
        assert!(snap.issues.contains_key(&3));
        for i in 0..25 {
            other.lock().unwrap().frame = Some(Arc::new(RgbaImage::new(i + 1, 1)));
        }
        other.lock().unwrap().heartbeat = Some(Instant::now());
        assert_eq!(inputs.sample().frames[&3].width(), 25);
    }

    #[test]
    fn capture_size_rejects_a_live_resize_on_a_healthy_producer_and_clears_on_return() {
        use orange_program::scene::{
            Input, Scene,
            capture::{SIZE_CHANGED, health::Problem},
        };
        let target = Target::Display {
            handle: 7,
            device: "private".into(),
        };
        let src = Source::default();
        let inputs = Inputs {
            scope: None,
            last_good: Default::default(),
            slots: BTreeMap::from([(1, (target.clone(), src.clone()))]),
        };
        assert!(inputs.bound_to(1, &target));
        assert!(!inputs.bound_to(
            1,
            &Target::Display {
                handle: 8,
                device: "private".into()
            }
        ));
        let mut scene = Scene::new(3, "test".into());
        scene
            .add(Input::Capture {
                source: Kind::Display,
                standby_on_loss: true,
                stretch: true,
                target: Some(target),
            })
            .unwrap();
        scene.layers[0].capture_size = Some([64, 32]);
        let mut tracker = quality::Tracker::default();
        for w in [64, 66, 66, 64] {
            *src.lock().unwrap() = Latest {
                instance: Some(42),
                heartbeat: Some(Instant::now()),
                frame: Some(Arc::new(RgbaImage::new(w, 32))),
                ..Default::default()
            };
            assert_eq!(
                inputs.check_sizes(&scene),
                if w == 64 { Ok(()) } else { Err(SIZE_CHANGED) }
            );
            let snap = inputs.sample_for(&scene);
            assert_eq!(snap.frames.contains_key(&1), w == 64);
            assert_eq!(inputs.sample().frames[&1].width(), w);
            tracker.sample(&scene, &snap);
            let r = tracker.readings().next().unwrap();
            assert_eq!(r.available, w == 64);
            assert_eq!(r.problem, (w != 64).then_some(Problem::SizeMismatch));
        }
        let reading = tracker.readings().next().unwrap();
        assert_eq!((reading.interruptions, reading.recoveries), (1, 1));
        assert_eq!(reading.producer_changes, 0);
    }
}
