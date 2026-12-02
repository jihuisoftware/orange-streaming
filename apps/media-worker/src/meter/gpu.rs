//! The counter belongs to this media-worker PID. Shared model servers and the desktop
//! compositor have independent lifetimes and must not be charged to this process.
use std::time::{Duration, Instant};
use windows::{Win32::System::Performance::*, core::PCWSTR};

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}
struct Engines {
    query: Query,
    counter: PDH_HCOUNTER,
    prefix: String,
}
impl Engines {
    fn open() -> Option<Self> {
        let mut raw = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut raw) } != 0 {
            return None;
        }
        let query = Query(raw);
        let mut counter = PDH_HCOUNTER::default();
        let path = windows::core::w!("\\GPU Engine(*)\\Utilization Percentage");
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
    fn percent(&self) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query.0) } != 0 {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        if unsafe {
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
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
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(items.as_mut_ptr()),
            )
        } != 0
        {
            return None;
        }
        let mut sum = None;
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
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                if value.is_finite() && (0.0..=100.0).contains(&value) {
                    *sum.get_or_insert(0.) += value;
                }
            }
        }
        sum
    }
}
pub(super) fn sample() {
    let Some(probe) = Engines::open() else {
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
