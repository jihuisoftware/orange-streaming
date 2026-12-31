use super::{Choice, Delivery, Event, Kind, Observer, Result, SLEEP, Target};
use crate::live_frames::dimensions;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_core_graphics::{
    CGDisplayIsActive, CGDisplayIsAsleep, CGDisplayIsOnline, CGDisplayModelNumber,
    CGDisplaySerialNumber, CGDisplayUnitNumber, CGDisplayVendorNumber,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
};
use objc2_core_media::CMTime;
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamOutputType, SCWindow,
};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

const DENIED: &str =
    "请在「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」中允许本应用，必要时重启后再选。";
const UNAVAILABLE: &str = "原窗口或显示器已不可用，请重新选择";
const FAILED: &str = "无法开始屏幕采集，请检查录屏权限和来源状态";
const HIDDEN: &str = "所选窗口已隐藏或最小化";

// The framework asynchronously returns a read-only snapshot on its private
// queue. Move a single retained reference through a one-shot channel and
// inspect it on the producer. No stream or delegate crosses via this wrapper.
struct Catalog(Retained<SCShareableContent>);
// SAFETY: SCShareableContent's public snapshot has no mutable properties or
// main-thread affinity. We transfer ownership, never share mutable state.
unsafe impl Send for Catalog {}
fn catalog(timeout: Duration) -> Result<Catalog> {
    if !CGPreflightScreenCaptureAccess() {
        return Err(DENIED);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let done = RcBlock::new(move |ptr: *mut SCShareableContent, error: *mut NSError| {
        let value = if error.is_null() {
            // Keep the snapshot alive after the callback's pool drains.
            unsafe { Retained::retain(ptr) }.map(Catalog)
        } else {
            None
        };
        let _ = tx.try_send(value);
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true,false,&done);
    }
    rx.recv_timeout(timeout)
        .map_err(|_| "读取屏幕来源超时，请重新选择")?
        .ok_or(FAILED)
}
fn window_key(win: &SCWindow) -> Option<Target> {
    unsafe {
        let owner = win.owningApplication()?;
        let pid = u32::try_from(owner.processID()).ok()?;
        if win.windowLayer() != 0 {
            return None;
        }
        let key = Target::MacWindow {
            id: win.windowID(),
            pid,
            bundle: owner.bundleIdentifier().to_string(),
        };
        key.valid().then_some(key)
    }
}
pub(super) fn own_test_window(title: &str) -> Result<Target> {
    if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
        return Err(DENIED);
    }
    let content = catalog(Duration::from_secs(8))?.0;
    unsafe {
        let list = content.windows();
        for n in 0..list.count() {
            let window = list.objectAtIndex(n);
            if let Some(key @ Target::MacWindow { pid, .. }) = window_key(&window)
                && pid == std::process::id()
                && window.isOnScreen()
                && window.title().is_some_and(|s| s.to_string() == title)
            {
                return Ok(key);
            }
        }
    }
    Err("未找到自检窗口，请检查屏幕录制权限后重试")
}
pub(crate) fn display_key(id: u32) -> Option<Target> {
    if id == 0 || !CGDisplayIsActive(id) || !CGDisplayIsOnline(id) || CGDisplayIsAsleep(id) {
        return None;
    }
    let device = format!(
        "cg:{}:{}:{}:{}",
        CGDisplayVendorNumber(id),
        CGDisplayModelNumber(id),
        CGDisplaySerialNumber(id),
        CGDisplayUnitNumber(id)
    );
    Some(Target::Display {
        handle: u64::from(id),
        device,
    })
}
pub(super) fn choices(kind: Kind) -> Result<Vec<Choice>> {
    // Invoked only by an explicit picker click, never during binding restore.
    if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
        return Err(DENIED);
    }
    let content = catalog(Duration::from_secs(8))?.0;
    let mut options = Vec::new();
    unsafe {
        if kind == Kind::Window {
            let list = content.windows();
            for i in 0..list.count() {
                let win = list.objectAtIndex(i);
                if !win.isOnScreen() {
                    continue;
                }
                let Some(target) = window_key(&win) else {
                    continue;
                };
                if matches!(target,Target::MacWindow{pid,..} if pid==std::process::id()) {
                    continue;
                }
                let Some(app) = win.owningApplication() else {
                    continue;
                };
                let title = win.title().map(|t| t.to_string()).unwrap_or_default();
                let size = win.frame().size;
                if size.width < 2. || size.height < 2. {
                    continue;
                }
                let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
                let label = format!(
                    "{} · {} · {:.0} × {:.0}",
                    app.applicationName(),
                    title,
                    size.width,
                    size.height
                );
                options.push(Choice { target, label });
            }
        } else {
            let displays = content.displays();
            for i in 0..displays.count() {
                let display = displays.objectAtIndex(i);
                let Some(target) = display_key(display.displayID()) else {
                    continue;
                };
                let pos = display.frame().origin;
                let label = format!(
                    "显示器 {} · {} × {} · 位置 {:.0}, {:.0}",
                    i + 1,
                    display.width(),
                    display.height(),
                    pos.x,
                    pos.y
                );
                options.push(Choice { target, label });
            }
        }
    }
    Ok(options)
}

enum Source {
    Window(Retained<SCWindow>),
    Display(Retained<SCDisplay>),
}
impl Source {
    fn find(key: &Target, timeout: Duration) -> Result<Self> {
        let content = catalog(timeout)?.0;
        unsafe {
            match key {
                Target::MacWindow { .. } => {
                    let list = content.windows();
                    (0..list.count())
                        .map(|i| list.objectAtIndex(i))
                        .find(|w| window_key(w).as_ref() == Some(key))
                        .map(Self::Window)
                        .ok_or(UNAVAILABLE)
                }
                Target::Display { .. } => {
                    let list = content.displays();
                    (0..list.count())
                        .map(|i| list.objectAtIndex(i))
                        .find(|d| display_key(d.displayID()).as_ref() == Some(key))
                        .map(Self::Display)
                        .ok_or(UNAVAILABLE)
                }
                _ => Err(UNAVAILABLE),
            }
        }
    }
    fn filter(&self) -> Retained<SCContentFilter> {
        unsafe {
            match self {
                Self::Window(w) => {
                    SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), w)
                }
                Self::Display(d) => SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    d,
                    &NSArray::new(),
                ),
            }
        }
    }
    fn visible(&self) -> bool {
        match self {
            Self::Window(w) => unsafe { w.isOnScreen() },
            Self::Display(_) => true,
        }
    }
}

/// Use the same verified display identity as the picture picker. The audio
/// stream subscribes only to Audio and cannot publish screen frames.
pub(crate) fn audio_filter(key: &Target) -> Result<Retained<SCContentFilter>> {
    if !matches!(key, Target::Display { .. }) {
        return Err(UNAVAILABLE);
    }
    // The elected capture process and the desktop monitor are distinct
    // processes. Excluding only the current process would feed audition
    // playback back into the mix. Match the packaged desktop bundle too.
    let content = catalog(Duration::from_secs(5))?.0;
    unsafe {
        let displays = content.displays();
        let display = (0..displays.count())
            .map(|i| displays.objectAtIndex(i))
            .find(|d| display_key(d.displayID()).as_ref() == Some(key))
            .ok_or(UNAVAILABLE)?;
        let apps = content.applications();
        let excluded = (0..apps.count())
            .map(|i| apps.objectAtIndex(i))
            .filter(|app| {
                app.bundleIdentifier().to_string() == "com.jihuisoftware.orange-streaming.studio"
            })
            .collect::<Vec<_>>();
        if excluded.is_empty() {
            return Err("无法隔离工作台试听，请从 Orange Streaming.app 重新选择系统声音");
        }
        Ok(
            SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                &display,
                &NSArray::from_retained_slice(&excluded),
                &NSArray::new(),
            ),
        )
    }
}
fn size(filter: &SCContentFilter) -> Result<(usize, usize)> {
    let points = unsafe { filter.contentRect() }.size;
    let scale = f64::from(unsafe { filter.pointPixelScale() });
    let w = (points.width * scale).round() as usize;
    let h = (points.height * scale).round() as usize;
    dimensions(w, h, 1920)
}
fn config((w, h): (usize, usize)) -> Retained<SCStreamConfiguration> {
    unsafe {
        let c = SCStreamConfiguration::new();
        c.setWidth(w);
        c.setHeight(h);
        c.setMinimumFrameInterval(CMTime::new(1, 30));
        c.setQueueDepth(3);
        c.setPixelFormat(kCVPixelFormatType_32BGRA);
        c.setShowsCursor(false);
        c.setCapturesAudio(false);
        c.setIgnoreShadowsSingleWindow(true);
        c.setScalesToFit(true);
        c.setPreservesAspectRatio(true);
        c
    }
}
pub(crate) fn action(
    run: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>),
    timeout: Duration,
) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    let done = RcBlock::new(move |err: *mut NSError| {
        let _ = tx.try_send(err.is_null());
    });
    run(&done);
    match rx.recv_timeout(timeout) {
        Ok(true) => Ok(()),
        Ok(false) => Err(FAILED),
        Err(_) => Err("系统采集操作超时，请重选来源"),
    }
}
const RECHECK: Duration = Duration::from_millis(360);
enum End {
    Released,
    Hidden,
}

pub(super) fn capture(
    target: &Target,
    owner: &std::sync::Weak<std::sync::Mutex<super::Latest>>,
) -> Result<()> {
    let mut waiting = false;
    while owner.strong_count() > 0 {
        // A vanished window, permission failure, inventory timeout or
        // changed identity is terminal. Never search by title or application.
        let selected = autoreleasepool(|_| {
            Source::find(
                target,
                if waiting {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(5)
                },
            )
        })?;
        if selected.visible() {
            let sink = Arc::new(Delivery::new(owner, target));
            let result = autoreleasepool(|_| session(target, selected, &sink));
            sink.close();
            match result? {
                End::Released => return Ok(()),
                End::Hidden => waiting = true,
            }
        } else if !waiting {
            return Err(HIDDEN);
        }
        thread::sleep(RECHECK);
    }
    Ok(())
}
fn session(target: &Target, selected: Source, sink: &Arc<Delivery>) -> Result<End> {
    if !sink.live() {
        return Ok(End::Released);
    }
    let filter = selected.filter();
    let mut current = size(&filter)?;
    let observer = Observer::new(sink);
    let queue = DispatchQueue::new("com.jihuisoftware.orange.screen", None);
    let stream = unsafe {
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &config(current),
            Some(ProtocolObject::from_ref(&*observer)),
        );
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*observer),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
            .map_err(|_| FAILED)?;
        stream
    };
    let result = (|| {
        action(
            |done| unsafe { stream.startCaptureWithCompletionHandler(Some(done)) },
            Duration::from_secs(6),
        )?;
        let mut checked = Instant::now();
        let mut waiting = Some(checked);
        while sink.live() {
            let last = sink.check()?;
            if last.is_some() {
                waiting = None
            } else if waiting.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(10) {
                return Err("等待有效屏幕画面超时，请重新选择");
            }
            if checked.elapsed() >= RECHECK {
                checked = Instant::now();
                let visible = autoreleasepool(|_| Source::find(target, Duration::from_secs(2)))?;
                if !visible.visible() {
                    sink.suspend_window()?;
                    return Ok(End::Hidden);
                }
                autoreleasepool(|_| -> Result<()> {
                    let next = size(&visible.filter())?;
                    if current != next {
                        sink.publish(Event::Resize(next.0, next.1), Instant::now());
                        action(
                            |done| unsafe {
                                stream.updateConfiguration_completionHandler(
                                    &config(next),
                                    Some(done),
                                )
                            },
                            Duration::from_secs(2),
                        )?;
                        current = next;
                    } else {
                        sink.confirm_idle(Instant::now());
                    }
                    Ok(())
                })?;
            }
            thread::sleep(SLEEP);
        }
        Ok(End::Released)
    })();
    if let Err(e) = result {
        sink.publish(Event::Stopped(e), Instant::now());
    }
    sink.close();
    let stopped = action(
        |done| unsafe { stream.stopCaptureWithCompletionHandler(Some(done)) },
        Duration::from_secs(1),
    );
    unsafe {
        let _ = stream.removeStreamOutput_type_error(
            ProtocolObject::from_ref(&*observer),
            SCStreamOutputType::Screen,
        );
    }
    queue.exec_sync(|| {});
    if matches!(result, Ok(End::Hidden)) {
        stopped?;
    }
    result
}
