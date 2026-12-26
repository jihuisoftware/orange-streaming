//! Streaming verification of one quality export. Never pool counters from
//! two nodes and never multiply a process reading by the destination count.
use serde::{Deserialize, Serialize};
use std::io::Read;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "发送质量 CSV 格式或数值无效";
const ORDER: &str = "发送质量 CSV 代次、分钟或目标顺序不完整";
const SCOPE: &str = "发送质量 CSV 含不同场次或不一致的执行信息";
const HEADER: &str = "room,schedule,generation,node,started_unix,minute,duration_ms,closed,destination,video_frames,media_bytes,target_fps,first_video_ms,last_video_ms,max_video_gap_ms,retries,skipped_frames,lagged_packets,queue_reads,queue_peak,queue_mean,max_age_ms,measured_ms,cpu_us,rss_bytes,peak_rss_bytes,dedicated_bytes,peak_dedicated_bytes,process_samples,process_missing,longest_gap_ms,configured,csv_rows";

const GRAPHICS: &str = "gpu_samples,gpu_nonlocal_samples,gpu_over_budget_samples,gpu_peak_local_bytes,gpu_peak_nonlocal_bytes";

#[derive(Debug, Default, Serialize)]
pub struct GraphicsSummary {
    pub minutes: u64,
    pub samples: u64,
    pub nonlocal_samples: u64,
    pub over_budget_samples: u64,
    pub peak_local_bytes: u64,
    pub peak_nonlocal_bytes: Option<u64>,
}

#[derive(Debug, Default, Serialize)]
pub struct Audit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphics: Option<GraphicsSummary>,
    pub longest_queue_rise: Option<super::queue::Rise>,
    pub observed_output_ms: u64,
    pub process_samples: u64,
    pub process_missing: u64,
    pub longest_process_gap_ms: Option<u64>,
    pub dedicated_minutes: u64,
    pub longest_boundary: Option<super::video::Gap>,
    pub final_video: Vec<super::video::Video>,
    pub schedule: i64,
    pub room: i64,
    pub rows: u64,
    pub generations: u64,
    pub configured: u64,
    pub generations_without_output: u64,
    pub output_minutes: u64,
    pub missing_minutes: u64,
    pub open_minutes: u64,
    pub resource_minutes: u64,
    pub cpu_us: u64,
    pub measured_ms: u64,
    pub peak_rss_bytes: Option<u64>,
    pub peak_dedicated_bytes: Option<u64>,
    pub max_video_gap_ms: Option<u64>,
    pub min_send_fps: Option<f64>,
    pub queue_peak: Option<u64>,
    pub max_age_ms: Option<u64>,
    pub video_frames: u64,
    pub media_bytes: u64,
    pub skipped_frames: u64,
    pub lagged_packets: u64,
    pub retries: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    room: i64,
    schedule: i64,
    generation: u64,
    node: Option<i64>,
    started_unix: i64,
    minute: Option<u64>,
    duration_ms: Option<u64>,
    closed: Option<char>,
    destination: Option<u64>,
    video_frames: Option<u64>,
    media_bytes: Option<u64>,
    retries: Option<u64>,
    target_fps: Option<u32>,
    first_video_ms: Option<u64>,
    last_video_ms: Option<u64>,
    max_video_gap_ms: Option<u64>,
    skipped_frames: Option<u64>,
    lagged_packets: Option<u64>,
    queue_reads: Option<u64>,
    queue_peak: Option<u64>,
    queue_mean: Option<f64>,
    max_age_ms: Option<u64>,
    measured_ms: Option<u64>,
    cpu_us: Option<u64>,
    rss_bytes: Option<u64>,
    peak_rss_bytes: Option<u64>,
    dedicated_bytes: Option<u64>,
    peak_dedicated_bytes: Option<u64>,
    process_samples: Option<u64>,
    process_missing: Option<u64>,
    longest_gap_ms: Option<u64>,
    configured: u64,
    csv_rows: u64,
    gpu_samples: Option<u64>,
    gpu_nonlocal_samples: Option<u64>,
    gpu_over_budget_samples: Option<u64>,
    gpu_peak_local_bytes: Option<u64>,
    gpu_peak_nonlocal_bytes: Option<u64>,
}
fn add(total: &mut u64, n: u64) -> Result<()> {
    *total = total.checked_add(n).ok_or(INVALID)?;
    Ok(())
}
impl Row {
    fn resources(&self) -> [Option<u64>; 14] {
        [
            self.measured_ms,
            self.cpu_us,
            self.rss_bytes,
            self.peak_rss_bytes,
            self.dedicated_bytes,
            self.peak_dedicated_bytes,
            self.process_samples,
            self.process_missing,
            self.longest_gap_ms,
            self.gpu_samples,
            self.gpu_nonlocal_samples,
            self.gpu_over_budget_samples,
            self.gpu_peak_local_bytes,
            self.gpu_peak_nonlocal_bytes,
        ]
    }
    fn add_graphics(&self, out: &mut Audit) -> Result<()> {
        let Some(samples) = self.gpu_samples else {
            return if self.gpu_nonlocal_samples.is_some()
                || self.gpu_over_budget_samples.is_some()
                || self.gpu_peak_local_bytes.is_some()
                || self.gpu_peak_nonlocal_bytes.is_some()
            {
                Err(INVALID)
            } else {
                Ok(())
            };
        };
        let nonlocal = self.gpu_nonlocal_samples.ok_or(INVALID)?;
        let over = self.gpu_over_budget_samples.ok_or(INVALID)?;
        let local = self.gpu_peak_local_bytes.ok_or(INVALID)?;
        let total = self
            .process_samples
            .ok_or(INVALID)?
            .checked_add(self.process_missing.ok_or(INVALID)?)
            .ok_or(INVALID)?;
        if samples == 0
            || samples > total
            || nonlocal > samples
            || over > samples
            || (over > 0 && local == 0 && self.gpu_peak_nonlocal_bytes.unwrap_or(0) == 0)
            || (nonlocal > 0) != self.gpu_peak_nonlocal_bytes.is_some()
        {
            return Err(INVALID);
        }
        let g = out.graphics.get_or_insert_with(GraphicsSummary::default);
        g.minutes += 1;
        add(&mut g.samples, samples)?;
        add(&mut g.nonlocal_samples, nonlocal)?;
        add(&mut g.over_budget_samples, over)?;
        g.peak_local_bytes = g.peak_local_bytes.max(local);
        g.peak_nonlocal_bytes = g.peak_nonlocal_bytes.max(self.gpu_peak_nonlocal_bytes);
        Ok(())
    }
    fn complete(&self) -> bool {
        self.destination.is_none_or(|n| n == self.configured)
    }
    fn account(&self, out: &mut Audit) -> Result<()> {
        if self.destination.is_none() {
            if [
                self.duration_ms,
                self.video_frames,
                self.media_bytes,
                self.retries,
                self.skipped_frames,
                self.lagged_packets,
                self.queue_reads,
                self.queue_peak,
                self.max_age_ms,
            ]
            .iter()
            .any(Option::is_some)
                || self.closed.is_some()
                || self.queue_mean.is_some()
                || self.target_fps.is_some()
                || self.first_video_ms.is_some()
                || self.last_video_ms.is_some()
                || self.max_video_gap_ms.is_some()
            {
                return Err(INVALID);
            }
            return Ok(());
        }
        if !matches!(self.closed, Some('t' | 'f'))
            || self.duration_ms.is_none_or(|v| v > super::PERIOD)
            || self.minute.is_none()
            || self.video_frames > self.media_bytes
        {
            return Err(INVALID);
        }
        let video = super::Lane {
            id: "slot".into(),
            bytes: self.media_bytes.ok_or(INVALID)?,
            frames: self.video_frames.ok_or(INVALID)?,
            target_fps: self.target_fps.ok_or(INVALID)?,
            first_video_ms: self.first_video_ms,
            last_video_ms: self.last_video_ms,
            max_video_gap_ms: self.max_video_gap_ms,
            ..Default::default()
        };
        if !video.valid(self.duration_ms.ok_or(INVALID)?) {
            return Err(INVALID);
        }
        out.max_video_gap_ms = out.max_video_gap_ms.max(self.max_video_gap_ms);
        if let Some(fps) = video.send_fps()
            && self.last_video_ms.unwrap() - self.first_video_ms.unwrap() >= 5000
        {
            out.min_send_fps = Some(out.min_send_fps.map_or(fps, |p| p.min(fps)));
        }
        match (
            self.queue_reads,
            self.queue_peak,
            self.queue_mean,
            self.max_age_ms,
        ) {
            (Some(0), None, None, None) => {}
            (Some(n), Some(p), Some(mean), Some(age))
                if n > 0 && (0.0..=p as f64).contains(&mean) =>
            {
                out.queue_peak = out.queue_peak.max(Some(p));
                out.max_age_ms = out.max_age_ms.max(Some(age));
            }
            _ => return Err(INVALID),
        }
        add(&mut out.video_frames, self.video_frames.ok_or(INVALID)?)?;
        add(&mut out.media_bytes, self.media_bytes.ok_or(INVALID)?)?;
        add(&mut out.skipped_frames, self.skipped_frames.ok_or(INVALID)?)?;
        add(&mut out.lagged_packets, self.lagged_packets.ok_or(INVALID)?)?;
        add(&mut out.retries, self.retries.ok_or(INVALID)?)
    }
}

pub fn verify(input: impl Read) -> Result<Audit> {
    let mut reader = csv::Reader::from_reader(input);
    let fields = reader.headers().map_err(|_| INVALID)?;
    if !fields.iter().eq(HEADER.split(','))
        && !fields
            .iter()
            .eq(HEADER.split(',').chain(GRAPHICS.split(',')))
    {
        return Err(INVALID);
    }
    let mut out = Audit::default();
    let mut timeline = super::video::Timeline::default();
    let mut queues = super::queue::Tracker::default();
    let mut last: Option<Row> = None;
    let mut has_output = false;
    for value in reader.deserialize::<Row>() {
        let row = value.map_err(|_| INVALID)?;
        if row.room < 1
            || row.schedule < 1
            || !(1..=16).contains(&row.configured)
            || row
                .minute
                .is_some_and(|v| v > i64::MAX as u64 / super::PERIOD)
        {
            return Err(INVALID);
        }
        if let Some(prior) = &last {
            if (row.schedule, row.room, row.configured, row.csv_rows)
                != (prior.schedule, prior.room, prior.configured, prior.csv_rows)
            {
                return Err(SCOPE);
            }
            if prior.generation == row.generation
                && (prior.node, prior.started_unix) != (row.node, row.started_unix)
            {
                return Err(SCOPE);
            }
        } else {
            out.schedule = row.schedule;
            out.room = row.room;
            out.configured = row.configured;
        }
        let new_generation = last.as_ref().is_none_or(|p| row.generation != p.generation);
        if new_generation {
            if row.generation != out.generations + 1 {
                return Err(ORDER);
            }
            if last.is_some() && !has_output {
                out.generations_without_output += 1;
            }
            out.generations += 1;
            has_output = false;
        }
        if new_generation || last.as_ref().is_some_and(|p| p.minute != row.minute) {
            if last.as_ref().is_some_and(|p| !p.complete())
                || row.destination.is_some_and(|n| n != 1)
            {
                return Err(ORDER);
            }
            let expected = if new_generation {
                0
            } else {
                last.as_ref().and_then(|p| p.minute).ok_or(ORDER)? + 1
            };
            if let Some(m) = row.minute {
                add(
                    &mut out.missing_minutes,
                    m.checked_sub(expected).ok_or(ORDER)?,
                )?;
                if row.destination.is_some() {
                    has_output = true;
                    out.output_minutes += 1;
                    add(&mut out.observed_output_ms, row.duration_ms.ok_or(INVALID)?)?;
                    out.open_minutes += u64::from(row.closed == Some('f'));
                } else {
                    add(&mut out.missing_minutes, 1)?;
                }
                if row.resources().iter().any(Option::is_some) {
                    out.resource_minutes += 1;
                    row.add_graphics(&mut out)?;
                    add(
                        &mut out.process_samples,
                        row.process_samples.ok_or(INVALID)?,
                    )?;
                    add(
                        &mut out.process_missing,
                        row.process_missing.ok_or(INVALID)?,
                    )?;
                    out.longest_process_gap_ms = out.longest_process_gap_ms.max(row.longest_gap_ms);
                    out.dedicated_minutes += u64::from(row.peak_dedicated_bytes.is_some());
                    add(&mut out.cpu_us, row.cpu_us.ok_or(INVALID)?)?;
                    add(&mut out.measured_ms, row.measured_ms.ok_or(INVALID)?)?;
                    if row.rss_bytes > row.peak_rss_bytes
                        || row.dedicated_bytes > row.peak_dedicated_bytes
                    {
                        return Err(INVALID);
                    }
                    out.peak_rss_bytes = out.peak_rss_bytes.max(row.peak_rss_bytes);
                    out.peak_dedicated_bytes =
                        out.peak_dedicated_bytes.max(row.peak_dedicated_bytes);
                }
            } else if !new_generation || row.resources().iter().any(Option::is_some) {
                return Err(ORDER);
            }
        } else {
            let p = last.as_ref().ok_or(ORDER)?;
            if p.complete() || row.destination != p.destination.map(|n| n + 1) {
                return Err(ORDER);
            }
            if row.resources() != p.resources()
                || (row.duration_ms, row.closed) != (p.duration_ms, p.closed)
            {
                return Err(SCOPE);
            }
        }
        row.account(&mut out)?;
        if let (Some(slot), Some(minute), Some(duration)) =
            (row.destination, row.minute, row.duration_ms)
        {
            if slot == 1 {
                timeline.begin(
                    row.generation,
                    minute,
                    row.configured as usize,
                    duration,
                    row.closed == Some('t'),
                );
            }
            let index = (slot - 1) as usize;
            let mean = if duration == super::PERIOD && row.closed == Some('t') {
                row.queue_mean
            } else {
                None
            };
            queues.record(row.generation, index, minute, mean);
            timeline.observe(
                index,
                row.first_video_ms,
                row.last_video_ms,
                row.max_video_gap_ms,
            );
            let lane = &timeline.lanes()[index];
            out.max_video_gap_ms = out.max_video_gap_ms.max(lane.max_gap_ms);
            if let Some(gap) = lane.longest_boundary
                && out
                    .longest_boundary
                    .is_none_or(|g| g.duration_ms < gap.duration_ms)
            {
                out.longest_boundary = Some(gap);
            }
        }
        out.rows += 1;
        last = Some(row);
    }
    if last
        .as_ref()
        .is_none_or(|r| !r.complete() || r.csv_rows != out.rows)
    {
        return Err(ORDER);
    }
    if last.is_some_and(|r| r.destination.is_some()) {
        out.final_video = timeline.lanes().to_vec();
    }
    if !has_output {
        out.generations_without_output += 1;
    }
    out.longest_queue_rise = queues.best;
    Ok(out)
}

#[test]
fn graphics_csv_recognizes_legacy_and_extended_headers_and_checks_repeated_values() {
    let lane = "7,21,1,4,123,0,10000,t,1,201,3600,25,0,10000,50,0,0,0,222,2,0.250,12,10000,200000,120,125,,,2,0,5000,2,2";
    let other = lane.replace("t,1,201", "t,2,201");
    let legacy = format!("{HEADER}\n{lane}\n{other}\n");
    assert!(verify(legacy.as_bytes()).unwrap().graphics.is_none());
    let file = |a: &str, b: &str| format!("{HEADER},{GRAPHICS}\n{lane},{a}\n{other},{b}\n");
    let valid = "2,1,1,512,0";
    let stats = verify(file(valid, valid).as_bytes())
        .unwrap()
        .graphics
        .unwrap();
    assert_eq!(
        (
            stats.samples,
            stats.minutes,
            stats.over_budget_samples,
            stats.nonlocal_samples
        ),
        (2, 1, 1, 1)
    );
    assert_eq!(
        (stats.peak_local_bytes, stats.peak_nonlocal_bytes),
        (512, Some(0))
    );
    assert!(verify(file("2,0,1,0,", "2,0,1,0,").as_bytes()).is_err());
    let empty = ",,,,";
    assert!(
        verify(file(empty, empty).as_bytes())
            .unwrap()
            .graphics
            .is_none()
    );
    assert!(verify(file(valid, "2,1,1,511,0").as_bytes()).is_err());
    for bad in [
        ",1,0,5,0",
        "3,0,0,5,",
        "2,3,0,5,1",
        "2,0,3,5,",
        "2,1,0,5,",
        "1,0,0,4,0",
    ] {
        assert!(verify(file(bad, bad).as_bytes()).is_err());
    }
}

#[test]
fn boundary_gap_excludes_unknown_time_and_new_executions() {
    // Same v16 CSV schema as the original one-minute exporter.
    let block = |generation: u64, minute: u64, ms: Option<u64>, closed: &str| {
        let video = ms
            .map(|n| format!("1,800,25,{n},{n},"))
            .unwrap_or_else(|| "0,0,25,,,".into());
        format!("1,8,{generation},21,123,{minute},60000,{closed},1,{video},0,0,0,0,,,,,,,,,,,,,1,3")
    };
    let first = block(1, 0, Some(58_900), "t");
    let blank = block(1, 1, None, "t");
    let last = block(1, 2, Some(5100), "f");
    let data = format!("{HEADER}\n{first}\n{blank}\n{last}\n");
    let r = verify(data.as_bytes()).unwrap();
    assert_eq!(r.max_video_gap_ms, Some(66_200));
    assert_eq!(r.final_video[0].quiet_ms, 54_900);
    assert_eq!(r.longest_boundary.unwrap().to_ms, 125_100);
    for changed in [
        data.replace(&last, &block(2, 0, Some(5100), "f")),
        data.replace(&last, &block(1, 3, Some(5100), "f")),
        data.replace(&blank, &block(1, 1, None, "f")),
        data.replace(&first, &block(1, 0, None, "t")),
    ] {
        let other = verify(changed.as_bytes()).unwrap();
        assert!(other.max_video_gap_ms.is_none() && other.longest_boundary.is_none());
    }
}

#[test]
fn duplicate_measurements_count_once_and_slow_video_does_not_require_a_queue_drop() {
    let first = "7,21,1,4,123,0,10000,t,1,201,3600,25,0,10000,50,0,0,0,222,2,0.250,12,10000,200000,120,125,,,2,0,5000,2,2";
    let second = first.replace("t,1,201", "t,2,201");
    let input = format!("{HEADER}\n{first}\n{second}\n");
    let stats = verify(input.as_bytes()).unwrap();
    assert_eq!(stats.min_send_fps, Some(20.));
    assert_eq!(stats.video_frames, 402);
    assert_eq!(stats.measured_ms, 10000);
    assert_eq!(
        (
            stats.observed_output_ms,
            stats.process_samples,
            stats.process_missing
        ),
        (10000, 2, 0)
    );
    assert_eq!(stats.longest_process_gap_ms, Some(5000));
    assert_eq!(stats.dedicated_minutes, 0);
    assert_eq!(stats.cpu_us, 200000);
    assert_eq!(stats.peak_dedicated_bytes, None);
    assert_eq!(stats.skipped_frames, 0);
    for invalid in [
        format!("{HEADER}\n{first}\n"),
        format!("{HEADER}\n{first}\n{first}\n"),
        input.replacen("200000", "210000", 1),
        input.replacen("0.250", "NaN", 1),
        input.replacen("7,21,1", "7,31,1", 1),
        input.replacen("10000,50,", "10000,25,", 1),
        input.replacen("target_fps", "other", 1),
    ] {
        assert!(verify(invalid.as_bytes()).is_err());
    }
}

#[test]
fn queue_rise_and_clock_coverage_match_complete_csv_minutes() {
    let mut csv = format!("{HEADER}\n");
    for (minute, mean) in ["0.25", "0.75", "1.25", "1.5", "1.75"].iter().enumerate() {
        let duration = if minute < 4 { 60000 } else { 2200 };
        let closed = if minute == 3 { "f" } else { "t" };
        csv.push_str(&format!("7,21,1,4,123,{minute},{duration},{closed},1,51,3600,25,0,2000,40,0,0,0,220,2,{mean},12,{duration},200000,120,125,40,80,2,1,5000,1,5\n"));
    }
    let out = verify(csv.as_bytes()).unwrap();
    assert_eq!(out.observed_output_ms, 242200);
    assert_eq!(out.process_missing, 5);
    assert_eq!(out.dedicated_minutes, 5);
    let rise = out.longest_queue_rise.unwrap();
    assert_eq!(
        (
            rise.generation,
            rise.destination,
            rise.first_minute,
            rise.last_minute
        ),
        (1, 1, 0, 2)
    );
    assert_eq!((rise.initial_mean, rise.final_mean), (0.25, 1.25));
}
