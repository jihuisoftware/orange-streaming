//! Windows Graphics Capture. A window session always holds a window item,
//! never a desktop capture cropped to the last known window position.
mod camera;
use super::{Choice, Kind, Latest, Target};
use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND, LPARAM, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
            Gdi::*,
        },
        System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, Interface, factory},
};

type Result<T> = std::result::Result<T, &'static str>;

fn window_target(hwnd: HWND) -> Option<Target> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || GetAncestor(hwnd, GA_ROOT) != hwnd
        {
            return None;
        }
        let mut class = [0; 256];
        let n = GetClassNameW(hwnd, &mut class);
        if n <= 0 {
            return None;
        }
        let class = String::from_utf16_lossy(&class[..n as usize]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
        }
        let mut process = 0;
        let thread = GetWindowThreadProcessId(hwnd, Some(&mut process));
        (thread != 0 && process != 0).then_some(Target::Window {
            handle: hwnd.0 as u64,
            process,
            thread,
            class,
        })
    }
}

unsafe extern "system" fn window(hwnd: HWND, param: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && let Some(target) = window_target(hwnd)
            && !matches!(&target,Target::Window{process,..} if *process==std::process::id())
        {
            let mut title = [0; 256];
            let n = GetWindowTextW(hwnd, &mut title);
            if n > 0 {
                let label = String::from_utf16_lossy(&title[..n as usize]);
                (&mut *(param.0 as *mut Vec<Choice>)).push(Choice { label, target });
            }
        }
    }
    BOOL(1)
}
pub(super) fn own_test_window(title: &str) -> Result<Target> {
    let title = windows::core::HSTRING::from(title);
    let hwnd = unsafe { FindWindowW(None, &title) }.map_err(|_| "未找到自检窗口")?;
    match window_target(hwnd) {
        Some(t @ Target::Window { process, .. }) if process == std::process::id() => Ok(t),
        _ => Err("自检窗口身份不符，已取消"),
    }
}
fn display_target(handle: HMONITOR) -> Option<Choice> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let n = info.szDevice.iter().position(|x| *x == 0)?;
    let device = String::from_utf16_lossy(&info.szDevice[..n]);
    let r = info.monitorInfo.rcMonitor;
    let label = format!(
        "{} · {} × {}{}",
        device.trim_start_matches(r"\\.\"),
        r.right - r.left,
        r.bottom - r.top,
        if info.monitorInfo.dwFlags & 1 != 0 {
            " · 主显示器"
        } else {
            ""
        }
    );
    Some(Choice {
        target: Target::Display {
            handle: handle.0 as u64,
            device,
        },
        label,
    })
}
unsafe extern "system" fn display(monitor: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
    if let Some(choice) = display_target(monitor) {
        unsafe {
            (&mut *(param.0 as *mut Vec<Choice>)).push(choice);
        }
    }
    BOOL(1)
}
pub fn choices(kind: Kind) -> Result<Vec<Choice>> {
    let mut out = Vec::<Choice>::new();
    let arg = LPARAM((&mut out as *mut Vec<Choice>) as isize);
    // Enumeration invokes the callbacks synchronously on this thread.
    unsafe {
        match kind {
            Kind::Camera => return camera::choices(),
            Kind::Window => EnumWindows(Some(window), arg).map_err(|_| "无法枚举窗口")?,
            Kind::Display => EnumDisplayMonitors(None, None, Some(display), arg)
                .ok()
                .map_err(|_| "无法枚举显示器")?,
        }
    }
    Ok(out)
}

pub(super) fn visible(target: &Target) -> Result<bool> {
    match target {
        Target::Camera { .. } => Err("来源不是窗口或显示器"),
        Target::Window { handle, .. } => {
            let hwnd = HWND(*handle as *mut _);
            if window_target(hwnd).as_ref() != Some(target) {
                return Err("原窗口已关闭，请重新选择");
            }
            Ok(unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() })
        }
        Target::Display { handle, .. } => {
            if display_target(HMONITOR(*handle as *mut _))
                .as_ref()
                .map(|c| &c.target)
                != Some(target)
            {
                return Err("显示器已断开，请重新选择");
            }
            Ok(true)
        }
    }
}

// Window coordinates can be DPI-virtualized and include borders. Only
// compare consecutive extents. They are never texture dimensions or a
// desktop crop. The capture item's frame remains authoritative for pixels.
fn window_extent(target: &Target) -> Result<Option<(i64, i64)>> {
    let Target::Window { handle, .. } = target else {
        return Ok(None);
    };
    let mut rect = RECT::default();
    unsafe { GetWindowRect(HWND(*handle as *mut _), &mut rect) }.map_err(|_| "无法获取来源尺寸")?;
    Ok(Some((
        i64::from(rect.right) - i64::from(rect.left),
        i64::from(rect.bottom) - i64::from(rect.top),
    )))
}
fn resizing(weak: &Weak<Mutex<Latest>>) {
    if let Some(shared) = weak.upgrade() {
        *shared.lock().unwrap() = Latest {
            problem: Some("来源尺寸变更中"),
            ..Default::default()
        };
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
struct ClosedSubscription<'a>(&'a GraphicsCaptureItem, i64);
impl Drop for ClosedSubscription<'_> {
    fn drop(&mut self) {
        let _ = self.0.RemoveClosed(self.1);
    }
}
struct Session(GraphicsCaptureSession, Direct3D11CaptureFramePool);
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
impl Session {
    fn open(item: &GraphicsCaptureItem, device: &IDirect3DDevice, size: SizeInt32) -> Result<Self> {
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(device, FORMAT, 2, size)
            .map_err(|_| "无法创建采集帧池")?;
        let session = Self(
            pool.CreateCaptureSession(item)
                .map_err(|_| "无法创建采集会话")?,
            pool,
        );
        // On Windows 26100 a pending OS callback can run after the last
        // RoUninitialize, even after Close and joining the producer. WER
        // reports GraphicsCapture.dll_unloaded. Keep only the already loaded
        // code mapped, never the item, frame pool, device or capture consent.
        // Other OS versions may host this API in a different module.
        static PINNED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if PINNED.get().is_none() {
            let mut module = HMODULE::default();
            if unsafe {
                GetModuleHandleExW(
                    GET_MODULE_HANDLE_EX_FLAG_PIN,
                    windows::core::w!("GraphicsCapture.dll"),
                    &mut module,
                )
            }
            .is_ok()
            {
                let _ = PINNED.set(());
            }
        }
        let _ = session.0.SetIsCursorCaptureEnabled(false);
        session
            .0
            .StartCapture()
            .map_err(|_| "无法开始采集，请检查系统权限")?;
        Ok(session)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.Close();
        let _ = self.1.Close();
    }
}
struct Device {
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    device: IDirect3DDevice,
    staging: Option<ID3D11Texture2D>,
}
impl Device {
    fn create() -> Result<Self> {
        let (mut d3d, mut context) = (None, None);
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            if unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    Some(&mut context),
                )
            }
            .is_ok()
            {
                break;
            }
        }
        let d3d = d3d.ok_or("无法启动 Direct3D 设备")?;
        let context = context.ok_or("无法启动 Direct3D 上下文")?;
        let dxgi: IDXGIDevice = d3d.cast().map_err(|_| "缺少 DXGI 支持")?;
        let device = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|d| d.cast())
            .map_err(|_| "无法创建采集设备")?;
        Ok(Self {
            d3d,
            context,
            device,
            staging: None,
        })
    }
    fn read(&mut self, src: &ID3D11Texture2D, size: SizeInt32) -> Result<image::RgbaImage> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src.GetDesc(&mut desc) };
        if desc.Width != size.Width as u32
            || desc.Height != size.Height as u32
            || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            || desc.SampleDesc.Count != 1
        {
            return Err("采集画面尺寸或格式不匹配");
        }
        if self.staging.is_none() {
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            unsafe {
                self.d3d
                    .CreateTexture2D(&desc, None, Some(&mut self.staging))
            }
            .map_err(|_| "无法分配采集缓冲区")?;
        }
        let staging = self.staging.as_ref().ok_or("缺少采集缓冲区")?;
        let mut data = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopyResource(staging, src);
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut data))
                .map_err(|_| "读取显卡画面失败")?;
        }
        let pitch = data.RowPitch as usize;
        let (w, h) = (desc.Width as usize, desc.Height as usize);
        if data.pData.is_null() || pitch < w * 4 || pitch > 1024 * 1024 {
            unsafe { self.context.Unmap(staging, 0) };
            return Err("采集行跨度无效");
        }
        // Only read the visible bytes. RowPitch can include driver padding.
        let mut pixels = vec![0; w * h * 4];
        for (y, row) in pixels.chunks_exact_mut(w * 4).enumerate() {
            let bytes = unsafe {
                std::slice::from_raw_parts(data.pData.cast::<u8>().add(y * pitch), w * 4)
            };
            for (out, src) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(bytes.as_chunks::<4>().0)
            {
                *out = [src[2], src[1], src[0], 255];
            }
        }
        unsafe { self.context.Unmap(staging, 0) };
        image::RgbaImage::from_raw(desc.Width, desc.Height, pixels).ok_or("采集数据不完整")
    }
}

fn check_size(s: SizeInt32) -> Result<()> {
    if !(1..=8192).contains(&s.Width)
        || !(1..=8192).contains(&s.Height)
        || s.Width * s.Height > 16 * 1024 * 1024
    {
        return Err("采集尺寸超出限制，请调整后重选来源");
    }
    Ok(())
}

pub(super) fn capture(target: &Target, weak: &Weak<Mutex<Latest>>) -> Result<()> {
    if let Target::Camera {
        group,
        stream,
        max_width,
        fps,
    } = target
    {
        return camera::capture(group, stream, *max_width, *fps, weak);
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| "无法初始化 Windows 采集线程")?;
    let _apt = Apartment;
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err("当前会话不支持 Windows 图形捕获");
    }
    if !visible(target)? {
        return Err("请先还原窗口再选择");
    }
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
        .map_err(|_| "系统缺少窗口采集接口")?;
    let item: GraphicsCaptureItem = unsafe {
        match target {
            Target::Window { handle, .. } => interop.CreateForWindow(HWND(*handle as *mut _)),
            Target::Display { handle, .. } => interop.CreateForMonitor(HMONITOR(*handle as *mut _)),
            Target::Camera { .. } => return Err("摄像头需要独立采集"),
        }
    }
    .map_err(|_| "无法打开所选采集来源")?;
    let closed = Arc::new(AtomicBool::new(false));
    let flag = closed.clone();
    let token = item
        .Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            Ok(())
        }))
        .map_err(|_| "无法监控采集状态")?;
    let _subscription = ClosedSubscription(&item, token);
    let mut device = Device::create()?;
    let mut size = item.Size().map_err(|_| "无法获取来源尺寸")?;
    check_size(size)?;
    let mut extent = window_extent(target)?;
    let mut awaiting_resize = false;
    let mut session = Session::open(&item, &device.device, size)?;
    let mut first_frame = Some(Instant::now());
    let mut restarts = 0;
    let mut last = None;
    while weak.strong_count() != 0 {
        let start = Instant::now();
        if closed.load(Ordering::Acquire) {
            return Err("采集来源已关闭，请重新选择");
        }
        if !visible(target)? {
            if let Some(shared) = weak.upgrade() {
                *shared.lock().unwrap() = Latest {
                    problem: Some("窗口已隐藏或最小化"),
                    ..Latest::default()
                };
            }
            // A pool reset alone retains the old capture session and its
            // pre-hide surface. Retire both. A restored window may have a
            // different extent and may only paint once. Keep the same item
            // and revalidate its native identity before opening a new session.
            drop(session);
            device.staging = None;
            loop {
                std::thread::sleep(Duration::from_millis(80));
                if weak.strong_count() == 0 {
                    return Ok(());
                }
                if closed.load(Ordering::Acquire) {
                    return Err("采集来源已关闭，请重新选择");
                }
                if !visible(target)? {
                    continue;
                }
                size = item.Size().map_err(|_| "无法获取来源尺寸")?;
                if size.Width == 0 || size.Height == 0 {
                    continue;
                }
                check_size(size)?;
                break;
            }
            extent = window_extent(target)?;
            awaiting_resize = false;
            session = Session::open(&item, &device.device, size)?;
            last = None;
            first_frame = Some(Instant::now());
            restarts = 0;
            continue;
        }
        let measured = window_extent(target)?;
        if measured != extent {
            // WGC can lag the resize by several hundred milliseconds.
            // Invalidate immediately and discard old-size frames until the
            // pool changes or the bounded first-picture retry replaces it.
            resizing(weak);
            extent = measured;
            awaiting_resize = true;
            first_frame = Some(Instant::now());
            restarts = 0;
        }
        let mut newest = None;
        for _ in 0..2 {
            let frame = match session.1.TryGetNextFrame() {
                Ok(f) => f,
                // WinRT returns a null interface when the pool is empty.
                Err(e) if e.code() == windows::core::Error::empty().code() => break,
                Err(_) => return Err("采集帧池已失效，请重选来源"),
            };
            let stamp = frame
                .SystemRelativeTime()
                .map_err(|_| "无法读取帧时间戳")?
                .Duration;
            if last.is_none_or(|prev| stamp > prev) {
                newest = Some(frame);
                last = Some(stamp);
            }
        }
        let mut update = None;
        if let Some(frame) = newest {
            let content = frame.ContentSize().map_err(|_| "无法读取画面尺寸")?;
            if content != size {
                resizing(weak);
                awaiting_resize = false;
                drop(frame);
                check_size(content)?;
                size = content;
                device.staging = None;
                if session.1.Recreate(&device.device, FORMAT, 2, size).is_err() {
                    drop(session);
                    session = Session::open(&item, &device.device, size)?;
                }
                first_frame = Some(Instant::now());
                last = None;
            } else if !awaiting_resize {
                let access: IDirect3DDxgiInterfaceAccess = frame
                    .Surface()
                    .and_then(|s| s.cast())
                    .map_err(|_| "无法访问采集画面")?;
                let texture: ID3D11Texture2D =
                    unsafe { access.GetInterface() }.map_err(|_| "无法读取采集纹理")?;
                match device.read(&texture, size) {
                    Ok(picture) => {
                        update = Some(Arc::new(picture));
                        first_frame = None;
                        restarts = 0;
                    }
                    Err("采集画面尺寸或格式不匹配") => {
                        // Resize notifications can overtake the actual GPU surface.
                        // Never copy a texture using the wrong extent.
                        resizing(weak);
                        first_frame.get_or_insert(Instant::now());
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if closed.load(Ordering::Acquire) {
            return Err("采集来源已关闭，请重新选择");
        }
        // Drain any waiting first frame before testing the timeout. A static
        // window may paint just once after resize or restore. Keep the same
        // capture item, and re-query its actual extent before restarting.
        if first_frame.is_some_and(|since| since.elapsed() >= Duration::from_millis(500)) {
            if restarts >= 2 {
                return Err("采集未收到新画面，请重新选择来源");
            }
            if !visible(target)? {
                continue;
            }
            drop(session);
            if closed.load(Ordering::Acquire) {
                return Err("采集来源已关闭，请重新选择");
            }
            size = item.Size().map_err(|_| "无法获取来源尺寸")?;
            check_size(size)?;
            device.staging = None;
            session = Session::open(&item, &device.device, size)?;
            first_frame = Some(Instant::now());
            restarts += 1;
            awaiting_resize = false;
            last = None;
        }
        if let Some(shared) = weak.upgrade() {
            let mut state = shared.lock().unwrap();
            if let Some(img) = update {
                state.instance.get_or_insert_with(Latest::next_surface);
                state.frame = Some(img);
                state.problem = None;
            }
            // A stationary window may not produce a new frame every tick.
            state.heartbeat = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(32).saturating_sub(start.elapsed()));
    }
    Ok(())
}
