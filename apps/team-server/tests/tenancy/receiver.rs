//! Decode every frame but keep only small counters and checksums in memory.
//! FFmpeg's framecrc output gives timestamp and duration on each track.
//! The video checksum is of one gray pixel from the team's colour patch.
//! The audio filter maps sub-threshold samples to zero before checksumming.
use super::*;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

#[derive(Default, Debug, Clone, Copy, serde::Serialize)]
pub(super) struct Stats {
    pub video: u64,
    pub audio_samples: u64,
    pub voiced: u64,
    pub quiet_samples: u64,
    pub primary: u64,
    pub backup: u64,
    pub on_backup: bool,
    pub changes: u64,
    pub end_io: u64,
    video_start: Option<i64>,
    audio_start: Option<i64>,
    audio_rounding_samples: u64,
}
impl Stats {
    fn read(&mut self, line: &str, colors: [u8; 2]) {
        if line.starts_with('#') {
            if line.starts_with("#tb ") {
                assert!(
                    matches!(line, "#tb 0: 1/1000" | "#tb 1: 1/48000"),
                    "unexpected timebase {line}"
                );
            }
            return;
        }
        let mut cols = line.split(',').map(str::trim);
        let mut number = || cols.next().unwrap().parse::<i64>().unwrap();
        let stream = number();
        let dts = number();
        let pts = number();
        let duration = number();
        let size = number();
        let crc =
            u32::from_str_radix(cols.next().unwrap().strip_prefix("0x").unwrap(), 16).unwrap();
        assert_eq!(dts, pts);
        match stream {
            0 => {
                assert_eq!(size, 1);
                let first = *self.video_start.get_or_insert(pts);
                assert_eq!(
                    pts - first,
                    self.video as i64 * 40,
                    "discontinuous 25 fps receiver"
                );
                let pixel = crc as u8;
                assert_eq!(crc, u32::from(pixel) * 65537);
                let backup = pixel.abs_diff(colors[1]) <= 10;
                assert!(
                    backup || pixel.abs_diff(colors[0]) <= 10,
                    "unrecognized team marker {pixel} for {colors:?}"
                );
                if self.video > 0 && self.on_backup != backup {
                    self.changes += 1;
                }
                self.on_backup = backup;
                self.video += 1;
                if backup {
                    self.backup += 1
                } else {
                    self.primary += 1
                }
            }
            1 => {
                assert!(duration > 0 && size == duration * 2);
                let first = *self.audio_start.get_or_insert(pts);
                let error = (pts - first).abs_diff(self.audio_samples as i64);
                self.audio_rounding_samples = self.audio_rounding_samples.max(error);
                assert!(error <= 48, "AAC time jumped by {error} samples");
                self.audio_samples += duration as u64;
                if crc == 0 {
                    self.quiet_samples += duration as u64
                } else {
                    self.voiced += 1;
                    self.quiet_samples = 0;
                }
            }
            _ => panic!("unexpected decoded stream"),
        }
    }
}

pub(super) struct Receiver {
    child: Service,
    stats: Arc<Mutex<Stats>>,
    reader: JoinHandle<()>,
    errors: JoinHandle<()>,
    stopping: Arc<AtomicBool>,
}
impl Receiver {
    pub fn open(tools: &Path, url: &str, colors: [u8; 2], portrait: bool) -> Self {
        let (width, height) = if portrait { (720, 1280) } else { (1280, 720) };
        let filter = format!(
            "crop='if(eq(iw,{width})*eq(ih,{height}),32,0)':32:10:10,scale=1:1:flags=area,format=gray"
        );
        let mut child = Service(
            Command::new(tools.join("ffmpeg"))
                .args([
                    "-nostdin",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-err_detect",
                    "explode",
                    "-threads",
                    "1",
                    "-listen",
                    "1",
                    "-analyzeduration",
                    "750000",
                    "-probesize",
                    "1000000",
                    "-i",
                    &format!("{url}/schedule-test"),
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0",
                    "-c:v",
                    "rawvideo",
                    "-vf",
                    &filter,
                    "-fps_mode",
                    "passthrough",
                    "-enc_time_base:v",
                    "1:1000",
                    "-c:a",
                    "pcm_s16le",
                    "-ar",
                    "48000",
                    "-ac",
                    "1",
                    "-af",
                    r"aeval=if(gt(abs(val(0))\,0.02)\,0.5\,0)",
                    "-flush_packets",
                    "1",
                    "-f",
                    "framecrc",
                    "-",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let stderr = child.0.stderr.take().unwrap();
        let stats = Arc::new(Mutex::new(Stats::default()));
        let out = stats.clone();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                out.lock().unwrap().read(&line.unwrap(), colors);
            }
        });
        let stopping = Arc::new(AtomicBool::new(false));
        let flag = stopping.clone();
        let out = stats.clone();
        let errors = std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let msg = line.unwrap();
                if msg.is_empty() {
                    continue;
                }
                assert!(
                    flag.load(Ordering::Acquire)
                        && msg.contains("Error during demuxing: I/O error"),
                    "unexpected FFmpeg receiver error: {msg}"
                );
                out.lock().unwrap().end_io += 1;
            }
        });
        Self {
            child,
            stats,
            reader,
            errors,
            stopping,
        }
    }
    pub fn read(&self) -> Stats {
        assert!(
            !self.reader.is_finished() && !self.errors.is_finished(),
            "receiver exited before shutdown"
        );
        *self.stats.lock().unwrap()
    }
    pub fn stopping(&self) {
        self.stopping.store(true, Ordering::Release)
    }
    pub async fn finish(mut self) -> Stats {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.0.try_wait().unwrap() {
                assert!(status.success(), "receiver failed {status}");
                break;
            }
            assert!(Instant::now() < deadline, "receiver did not exit");
            sleep(Duration::from_millis(50)).await;
        }
        self.reader.join().unwrap();
        self.errors.join().unwrap();
        let s = *self.stats.lock().unwrap();
        assert!(s.video > 0 && s.audio_samples > 0 && s.voiced > 0);
        assert!(s.audio_start.unwrap().abs_diff(s.video_start.unwrap() * 48) <= 4800);
        assert!(
            (s.video * 1920).abs_diff(s.audio_samples) <= 4800,
            "A/V length mismatch {s:?}"
        );
        s
    }
}

#[test]
fn distinguishes_markers_and_silence_on_separate_timebases() {
    let mut s = Stats::default();
    for line in [
        "0,0,0,40,1,0x00180018",
        "1,0,0,1024,2048,0x00000000",
        "0,40,40,40,1,0x00a600a6",
        "1,1008,1008,1024,2048,0x00010001",
    ] {
        s.read(line, [24, 166]);
    }
    assert_eq!(
        (s.changes, s.voiced, s.audio_samples, s.quiet_samples),
        (1, 1, 2048, 0)
    );
    assert!(s.on_backup);
}
#[test]
#[should_panic(expected = "unrecognized team marker")]
fn detects_another_room() {
    Stats::default().read("0,0,0,40,1,0x00640064", [24, 166]);
}
#[test]
#[should_panic(expected = "discontinuous")]
fn detects_missing_receiver_frame() {
    let mut s = Stats::default();
    s.read("0,0,0,40,1,0x00180018", [24, 166]);
    s.read("0,80,80,40,1,0x00180018", [24, 166]);
}
