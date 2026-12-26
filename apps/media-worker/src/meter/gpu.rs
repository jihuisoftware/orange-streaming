//! The counter belongs to this media-worker PID. Shared model servers and the desktop
//! compositor have independent lifetimes and must not be charged to this process.
use std::time::{Duration, Instant};
use windows::{Win32::System::Performance::*, core::PCWSTR};
pub(crate) mod segments;

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}
struct Counter {
    query: Query,
    counter: PDH_HCOUNTER,
    prefix: String,
}
impl Counter {
    fn open(path: PCWSTR) -> Option<Self> {
        let mut raw = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut raw) } != 0 {
            return None;
        }
        let query = Query(raw);
        let mut counter = PDH_HCOUNTER::default();
        if unsafe { PdhAddEnglishCounterW(query.0, path, 0, &mut counter) } != 0 {
            return None;
        }
        unsafe { PdhCollectQueryData(query.0) };
        Some(Self {
            query,
            counter,
            prefix: format!("pid_{}_", std::process::id()),
        })
    }
    fn values(&self, format: PDH_FMT, mut visit: impl FnMut(&PDH_FMT_COUNTERVALUE)) -> Option<()> {
        if unsafe { PdhCollectQueryData(self.query.0) } != 0 {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        if unsafe {
            PdhGetFormattedCounterArrayW(self.counter, format, &mut bytes, &mut count, None)
        } != PDH_MORE_DATA
            || bytes == 0
            || bytes > 4 * 1024 * 1024
        {
            return None;
        }
        // PDH fills a single aligned buffer with an item array and trailing UTF-16 strings.
        let len = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); len];
        if unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                format,
                &mut bytes,
                &mut count,
                Some(items.as_mut_ptr()),
            )
        } != 0
        {
            return None;
        }
        for item in items.get(..count as usize)? {
            if item.szName.is_null()
                || !matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                )
            {
                continue;
            }
            let name = unsafe { item.szName.to_string() }.ok()?;
            if name.starts_with(&self.prefix) {
                visit(&item.FmtValue);
            }
        }
        Some(())
    }
    fn percent(&self) -> Option<f64> {
        let mut sum = None;
        self.values(PDH_FMT_DOUBLE, |item| {
            // SAFETY: the requested PDH format selects this union field.
            let value = unsafe { item.Anonymous.doubleValue };
            if value.is_finite() && (0.0..=100.0).contains(&value) {
                *sum.get_or_insert(0.) += value;
            }
        })?;
        sum
    }
    fn dedicated_bytes(&self) -> Option<u64> {
        let mut sum = None;
        self.values(PDH_FMT_LARGE, |item| {
            // SAFETY: PDH_FMT_LARGE returns a signed 64-bit integer.
            if let Ok(value) = u64::try_from(unsafe { item.Anonymous.largeValue }) {
                let total = sum.get_or_insert(0u64);
                *total = total.saturating_add(value);
            }
        })?;
        sum
    }
}

/// PDH may block while enumerating adapters. Never query from a media task.
pub(crate) struct Memory(std::sync::mpsc::Receiver<(Instant, Option<u64>)>);
impl Memory {
    pub(crate) fn start() -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("media-gpu-memory".into())
            .spawn(move || {
                let Some(counter) = Counter::open(windows::core::w!(
                    "\\GPU Process Memory(*)\\Dedicated Usage"
                )) else {
                    return;
                };
                loop {
                    let reading = counter.dedicated_bytes();
                    if tx.send((Instant::now(), reading)).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(4));
                }
            });
        Self(rx)
    }
    pub(crate) fn latest(&self) -> Option<u64> {
        let mut last = self.0.try_recv().ok()?;
        while let Ok(next) = self.0.try_recv() {
            last = next;
        }
        if last.0.elapsed() <= Duration::from_secs(8) {
            last.1
        } else {
            None
        }
    }
}
pub(super) fn sample() {
    let Some(probe) = Counter::open(windows::core::w!("\\GPU Engine(*)\\Utilization Percentage"))
    else {
        return;
    };
    let mut previous = Instant::now();
    let mut remainder = 0.;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let read = probe.percent();
        let elapsed = previous.elapsed();
        previous = Instant::now();
        if let Some(percent) = read
            && elapsed <= Duration::from_secs(5)
        {
            let ms = elapsed.as_millis() as i64;
            let engine = ms as f64 * percent / 100. + remainder;
            remainder = engine.fract();
            super::gpu_window(engine as i64, ms);
        }
    }
}
