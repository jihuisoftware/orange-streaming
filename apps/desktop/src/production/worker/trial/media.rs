//! Exercise the installed scene decoder using only the project's calibration
//! signals. No draft, device, output session or remote source is opened.
mod panel;
pub(super) use panel::Panel;
#[cfg(test)]
mod tests;
use super::{AtomicBool, Duration, Instant, Ordering, Path, PathBuf, json, save_report, thread};
use orange_capture::player::Players;
use orange_program::{
    monitor_feed::SAMPLES,
    scene::{
        ImageStore, Input, Scene,
        capture::Frames,
        media::{Clip, Transport},
    },
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Issue {
    Storage,
    Import,
    Prepare,
    Timeout,
    Decode,
    Picture,
    Audio,
    Restart,
    Release,
    Cancelled,
}
type Result<T> = std::result::Result<T, Issue>;

#[derive(Default, Serialize)]
struct Row {
    format: &'static str,
    samples: usize,
    peak: u16,
    pictures: usize,
    restarted: bool,
    elapsed_ms: u64,
    issue: Option<Issue>,
}
#[derive(Default)]
struct Report {
    rows: Vec<Row>,
    issue: Option<Issue>,
}
impl Report {
    fn passed(&self) -> bool {
        self.issue.is_none() && self.rows.len() == 4 && self.rows.iter().all(|r| r.issue.is_none())
    }
    fn save(&self, path: &Path) -> super::Result<()> {
        save_report(
            path,
            &json!({
                "version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "source":"synthetic_media","rate":48000,"passed":self.passed(),"issue":self.issue,"checks":self.rows
            }),
        )
    }
}

// 48 kHz signed mono PCM. A level change permits an exact transport check.
fn wave() -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend(192036u32.to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(48000u32.to_le_bytes());
    out.extend(96000u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(192000u32.to_le_bytes());
    for i in 0..96000 {
        out.extend(if i < 48000 { 1200i16 } else { -1200i16 }.to_le_bytes());
    }
    out
}

fn level(samples: &[i16], hz: f64) -> f64 {
    let mut a = 0.;
    let mut b = 0.;
    for (i, &v) in samples.iter().enumerate() {
        let phase = std::f64::consts::TAU * hz * i as f64 / 48000.;
        a += f64::from(v) * phase.cos();
        b += f64::from(v) * phase.sin();
    }
    2. * a.hypot(b) / samples.len() as f64
}

fn read(
    players: &mut Players,
    frames: &mut Frames,
    tick: u64,
    stop: &AtomicBool,
    deadline: Instant,
) -> Result<[i16; SAMPLES]> {
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(Issue::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Issue::Timeout);
        }
        let mut pcm = [0; SAMPLES];
        players.sample(tick * SAMPLES as u64, frames, &mut pcm);
        let states = players.statuses();
        let status = states.first().ok_or(Issue::Decode)?;
        if status.error.is_some() {
            return Err(Issue::Decode);
        }
        if !status.buffering {
            return Ok(pcm);
        }
        thread::sleep(Duration::from_millis(3));
    }
}

fn exercise(players: &mut Players, row: &mut Row, stop: &AtomicBool) -> Result<()> {
    players
        .prepare(Duration::from_secs(12))
        .map_err(|_| Issue::Prepare)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut frames = Frames::new();
    let mut samples = Vec::with_capacity(35 * SAMPLES);
    for tick in 0..35 {
        let block = read(players, &mut frames, tick, stop, deadline)?;
        row.samples += block.len();
        row.peak = row
            .peak
            .max(block.iter().map(|n| n.unsigned_abs()).max().unwrap_or(0));
        row.pictures += usize::from(frames.contains_key(&1));
        samples.extend_from_slice(&block);
    }
    if row.format == "mp4" {
        let picture = frames.get(&1).ok_or(Issue::Picture)?;
        if picture.dimensions() != (320, 180) || row.pictures < 30 {
            return Err(Issue::Picture);
        }
        let [r, g, b, _] = picture.get_pixel(60, 50).0;
        if r <= 160 || g <= 160 || b >= 60 {
            return Err(Issue::Picture);
        }
        if row.peak <= 900 {
            return Err(Issue::Audio);
        }
    } else {
        if row.pictures != 0 {
            return Err(Issue::Picture);
        }
        if row.format == "wav" {
            if samples[12000] != 1200 || samples[60000] != -1200 {
                return Err(Issue::Audio);
            }
        } else {
            // The two independent channel tones must both survive the mix.
            let second = &samples[5 * SAMPLES..30 * SAMPLES];
            if level(second, 440.) <= 1700.
                || level(second, 660.) <= 1600.
                || level(second, 1250.) >= 120.
            {
                return Err(Issue::Audio);
            }
        }
    }
    players.control(1, Transport::Restart);
    let first = read(players, &mut frames, 35, stop, deadline)?;
    row.restarted = players.statuses().first().is_some_and(|s| s.position == 0)
        && (row.format != "wav" || first[0] == 1200);
    if !row.restarted {
        return Err(Issue::Restart);
    }
    Ok(())
}

fn test_file(dir: &Path, bytes: &[u8], row: &mut Row, stop: &AtomicBool) -> Result<()> {
    let path = dir.join(format!("calibration.{}", row.format));
    std::fs::write(&path, bytes).map_err(|_| Issue::Storage)?;
    let store = ImageStore::new(dir);
    let file = store.import_clip(&path).map_err(|_| Issue::Import)?;
    #[cfg(windows)]
    let stored = store.media_path(&file).map_err(|_| Issue::Import)?;
    let mut scene = Scene::new(1, "Decoder check".into());
    scene
        .add(Input::Media {
            clip: Clip::new(file),
        })
        .map_err(|_| Issue::Import)?;
    let mut players = Players::default();
    let result = players
        .sync(&store, &scene)
        .map_err(|_| Issue::Prepare)
        .and_then(|_| exercise(&mut players, row, stop));
    drop(players);
    // Decoder shutdown is asynchronous. Do not delete a Windows library
    // while its input is still pinned by the worker.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&stored)
            {
                Ok(_) => break,
                Err(e) if e.raw_os_error() == Some(32) && Instant::now() < until => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(_) => return Err(Issue::Release),
            }
        }
    }
    result
}

fn run(stop: &AtomicBool, mut progress: impl FnMut(&'static str)) -> Report {
    let wav = wave();
    let files: [(&str, &[u8]); 4] = [
        (
            "mp4",
            include_bytes!("../../../../../../crates/capture/tests/media/pulses.mp4"),
        ),
        (
            "mp3",
            include_bytes!("../../../../../../crates/capture/tests/media/stereo.mp3"),
        ),
        (
            "m4a",
            include_bytes!("../../../../../../crates/capture/tests/media/stereo.m4a"),
        ),
        ("wav", &wav),
    ];
    let mut report = Report::default();
    let Ok(temp) = orange_program::local_media::scratch() else {
        report.issue = Some(Issue::Storage);
        return report;
    };
    for (format, data) in files {
        if stop.load(Ordering::Acquire) {
            report.issue = Some(Issue::Cancelled);
            break;
        }
        progress(format);
        let mut row = Row {
            format,
            ..Default::default()
        };
        let start = Instant::now();
        row.issue = test_file(temp.path(), data, &mut row, stop).err();
        row.elapsed_ms = start.elapsed().as_millis() as u64;
        report.rows.push(row);
    }
    if temp.close().is_err() {
        report.issue = Some(Issue::Release);
    }
    report
}

pub(crate) fn check(mut args: impl Iterator<Item = std::ffi::OsString>) -> eframe::Result {
    let path = args
        .next()
        .map(PathBuf::from)
        .filter(|p| {
            args.next().is_none()
                && !p.exists()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .ok_or_else(|| eframe::Error::AppCreation("请指定未使用的 .json 报告文件名".into()))?;
    let report = run(&AtomicBool::new(false), |_| {});
    report
        .save(&path)
        .map_err(|e| eframe::Error::AppCreation(e.into()))?;
    if !report.passed() {
        return Err(eframe::Error::AppCreation(
            "素材解码检查未通过，请查看报告".into(),
        ));
    }
    Ok(())
}
