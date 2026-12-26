//! DXGI node zero on each hardware adapter. No graphics device or context
//! is created by the sampler. All adapter calls stay on its own thread.
use orange_program::resources::Graphics;
use std::time::{Duration, Instant};
use tokio::sync::watch;
use windows::{Win32::Graphics::Dxgi::*, core::Interface};

struct Adapters {
    factory: IDXGIFactory1,
    devices: Vec<IDXGIAdapter3>,
}

impl Adapters {
    fn open() -> Option<Self> {
        // SAFETY: DXGI creates owned COM references on this thread. The
        // factory, adapters and all output storage live throughout each call.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let mut devices = vec![];
        for i in 0.. {
            let adapter = match unsafe { factory.EnumAdapters1(i) } {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => return None,
            };
            let info = unsafe { adapter.GetDesc1() }.ok()?;
            if info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                devices.push(adapter.cast().ok()?);
            }
        }
        (!devices.is_empty()).then_some(Self { factory, devices })
    }
    fn read(&self) -> Option<Graphics> {
        // An adapter can disappear while the worker is running. Discard
        // incomplete totals and re-enumerate on the next pass.
        if !unsafe { self.factory.IsCurrent() }.as_bool() {
            return None;
        }
        let mut local = Totals::default();
        let mut other = Some(Totals::default());
        for adapter in &self.devices {
            let query = |group| {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                // SAFETY: query is synchronous, uses node 0, and writes one
                // DXGI_QUERY_VIDEO_MEMORY_INFO into initialized local storage.
                unsafe { adapter.QueryVideoMemoryInfo(0, group, &mut info) }.ok()?;
                Some((info.CurrentUsage, info.Budget))
            };
            local.add(query(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)?)?;
            other = other.and_then(|mut total| {
                total.add(query(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)?)?;
                Some(total)
            });
        }
        if !unsafe { self.factory.IsCurrent() }.as_bool() {
            return None;
        }
        local.report(other, self.devices.len() as u32)
    }
}

#[derive(Default, Clone, Copy)]
struct Totals {
    bytes: u64,
    budget: u64,
    over: bool,
}
impl Totals {
    fn add(&mut self, (bytes, budget): (u64, u64)) -> Option<()> {
        self.bytes = self.bytes.checked_add(bytes)?;
        self.budget = self.budget.checked_add(budget)?;
        self.over |= bytes > budget;
        Some(())
    }
    fn report(self, other: Option<Self>, adapters: u32) -> Option<Graphics> {
        let other = other.filter(|v| v.bytes != 0 || v.budget != 0);
        let sample = Graphics {
            adapters,
            local_bytes: self.bytes,
            local_budget_bytes: self.budget,
            nonlocal_bytes: other.map(|r| r.bytes),
            nonlocal_budget_bytes: other.map(|r| r.budget),
            over_budget: self.over || other.is_some_and(|r| r.over),
        };
        sample.valid().then_some(sample)
    }
}

type Observation = (Instant, Option<Graphics>);
pub(crate) struct Sampler(watch::Receiver<Option<Observation>>);
impl Sampler {
    pub(crate) fn start() -> Self {
        let (tx, rx) = watch::channel(None);
        let _ = std::thread::Builder::new()
            .name("graphics-budgets".into())
            .spawn(move || {
                let mut adapters = None;
                while !tx.is_closed() {
                    let start = Instant::now();
                    if adapters.is_none() {
                        adapters = Adapters::open()
                    }
                    let value = adapters.as_ref().and_then(Adapters::read);
                    if value.is_none() {
                        adapters = None;
                    }
                    if tx.send(Some((start, value))).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(4));
                }
            });
        Self(rx)
    }
    pub(crate) fn latest(&mut self) -> Option<Graphics> {
        if !self.0.has_changed().ok()? {
            return None;
        }
        let (at, value) = (*self.0.borrow_and_update())?;
        value.filter(|_| at.elapsed() <= Duration::from_secs(8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budgets_are_checked_per_adapter_not_after_pooling() {
        let mut total = Totals::default();
        assert!(total.report(None, 1).is_none());
        total.add((300, 200)).unwrap();
        total.add((0, 800)).unwrap();
        let reading = total.report(Some(Totals::default()), 2).unwrap();
        assert!(reading.over_budget);
        assert_eq!(
            (reading.local_bytes, reading.local_budget_bytes),
            (300, 1000)
        );
        assert_eq!(reading.nonlocal_bytes, None);
        let mut shared = Totals::default();
        shared.add((0, 123)).unwrap();
        assert_eq!(
            total.report(Some(shared), 2).unwrap().nonlocal_bytes,
            Some(0)
        );
        assert!(total.add((u64::MAX, 1)).is_none());
    }
    #[test]
    fn only_count_each_fresh_reading_once() {
        let (tx, rx) = watch::channel(None);
        let mut s = Sampler(rx);
        let mut t = Totals::default();
        t.add((12, 72)).unwrap();
        let reading = t.report(None, 1);
        tx.send(Some((Instant::now() - Duration::from_secs(10), reading)))
            .unwrap();
        assert!(s.latest().is_none());
        tx.send(Some((Instant::now(), reading))).unwrap();
        assert_eq!(s.latest(), reading);
        assert!(s.latest().is_none());
        tx.send(Some((Instant::now(), None))).unwrap();
        assert!(s.latest().is_none());
    }
    #[test]
    #[ignore = "requires a local hardware D3D11 adapter, no display or capture"]
    fn dxgi_observes_this_process_allocating_and_releasing_render_targets() {
        use windows::Win32::{
            Foundation::HMODULE,
            Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*},
        };
        let (mut device, mut context) = (None, None);
        // SAFETY: default hardware device, no shared surface or window,
        // all objects are owned by the test thread and released on return.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .unwrap();
        let (dev, ctx) = (device.unwrap(), context.unwrap());
        let adapters = Adapters::open().expect("hardware adapter with DXGI 1.4");
        let before = adapters.read().expect("process budget unavailable");
        let mut targets = vec![];
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 2048,
            Height: 2048,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        for _ in 0..2 {
            let (mut texture, mut view) = (None, None);
            unsafe {
                dev.CreateTexture2D(&desc, None, Some(&mut texture))
                    .unwrap();
                dev.CreateRenderTargetView(texture.as_ref().unwrap(), None, Some(&mut view))
                    .unwrap();
                ctx.ClearRenderTargetView(view.as_ref().unwrap(), &[0.25, 0.7, 0.1, 1.]);
            }
            targets.push(view);
        }
        unsafe { ctx.Flush() };
        std::thread::sleep(Duration::from_millis(400));
        let during = adapters.read().unwrap();
        drop(targets);
        unsafe {
            ctx.ClearState();
            ctx.Flush();
        }
        drop(ctx);
        drop(dev);
        std::thread::sleep(Duration::from_millis(500));
        let after = adapters.read();
        println!(
            "DXGI exercise {}",
            serde_json::json!({"before":before,"during":during,"after":after,"texture_bytes":33554432})
        );
        assert!(
            during.local_bytes > before.local_bytes
                || during.nonlocal_bytes > before.nonlocal_bytes
        );
    }
}
