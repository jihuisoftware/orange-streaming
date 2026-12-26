//! Low-frequency local measurements for the media worker only.
//! Reporting failure never stops playout. No process or device identifiers
//! are sent to the journal, desktop or node supervisor.
use orange_program::resources::{Accumulator, Reading};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
fn read() -> Option<Reading> {
    use windows::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let mut memory = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut times = [FILETIME::default(); 4];
    let [start, end, kernel, user] = &mut times;
    // SAFETY: the pseudo-handle denotes this process. All outputs are live,
    // correctly sized caller storage; neither API retains those pointers.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessMemoryInfo(process, &mut memory, memory.cb).ok()?;
        GetProcessTimes(process, start, end, kernel, user).ok()?;
    }
    let ticks = |x: FILETIME| u64::from(x.dwHighDateTime) << 32 | u64::from(x.dwLowDateTime);
    Some(Reading {
        cpu_us: (ticks(*kernel) + ticks(*user)) / 10,
        rss_bytes: memory.WorkingSetSize as u64,
    })
}

#[cfg(target_os = "macos")]
fn read() -> Option<Reading> {
    use std::mem::MaybeUninit;
    let mut task = MaybeUninit::<libc::proc_taskinfo>::uninit();
    let mut usage = MaybeUninit::<libc::rusage>::uninit();
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: only query this PID. Require a full task record and successful
    // resource query before accessing any output fields.
    let (task, usage) = unsafe {
        if libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        ) != size
            || libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0
        {
            return None;
        }
        (task.assume_init(), usage.assume_init())
    };
    let micros = |t: libc::timeval| -> Option<u64> {
        u64::try_from(t.tv_sec)
            .ok()?
            .checked_mul(1_000_000)?
            .checked_add(u64::try_from(t.tv_usec).ok()?)
    };
    Some(Reading {
        cpu_us: micros(usage.ru_utime)?.checked_add(micros(usage.ru_stime)?)?,
        rss_bytes: task.pti_resident_size,
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn read() -> Option<Reading> {
    None
}

pub struct Sampler {
    start: Instant,
    history: Option<orange_sessions::Reporter>,
    aggregate: Accumulator,
    #[cfg(windows)]
    gpu: super::meter::gpu::Memory,
    #[cfg(windows)]
    graphics: super::meter::gpu::segments::Sampler,
}

impl Sampler {
    pub fn new(history: Option<orange_sessions::Reporter>) -> Self {
        Self {
            start: Instant::now(),
            history,
            aggregate: Default::default(),
            #[cfg(windows)]
            gpu: super::meter::gpu::Memory::start(),
            #[cfg(windows)]
            graphics: super::meter::gpu::segments::Sampler::start(),
        }
    }
    pub fn sample(&mut self) {
        let elapsed = self.history.as_ref().map_or_else(
            || self.start.elapsed().as_millis() as u64,
            |h| h.elapsed_ms(),
        );
        let observed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_millis() as u64;
        #[cfg(windows)]
        let gpu = self.gpu.latest();
        #[cfg(not(windows))]
        let gpu = None;
        #[cfg(windows)]
        let graphics = self.graphics.latest();
        #[cfg(not(windows))]
        let graphics = None;
        if let Some(minute) = self
            .aggregate
            .with_graphics(elapsed, observed, read(), gpu, graphics)
        {
            crate::monitor::resources(minute);
            if let Some(h) = &self.history {
                h.resources(minute);
            }
        }
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[test]
fn process_counters_work_without_a_capture_device() {
    let first = read().unwrap();
    let second = read().unwrap();
    assert!(first.rss_bytes > 0 && second.rss_bytes > 0 && second.cpu_us >= first.cpu_us);
}
