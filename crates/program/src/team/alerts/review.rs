//! Audit one team alert snapshot and index its timeline. The file is
//! ordered by observation time, which need not match the allocation of IDs.
#[cfg(test)]
mod tests;
use super::{Kind, PAGE, Resolution};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
};

pub const HEADER: &str = "format,team,room,schedule,starts_ms,ends_ms,attempts,configured,as_of_ms,checked_ms,watched,until_ms,alerts,position,alert,generation,node,slot,kind,opened_ms,closed_ms,resolution,ack_ms,acknowledged_by,observed_ms,response_ms,minutes,retries,skipped,lost_packets";
const INVALID: &str = "告警 CSV 字段或时间无效";
const CHANGED: &str = "告警 CSV 混入其他场次或快照";
const INCOMPLETE: &str = "告警 CSV 行数、编号或顺序不完整";
const LIMIT: u64 = 1024;
pub const BINS: usize = 64;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Scope {
    pub team: i64,
    pub room: i64,
    pub schedule: i64,
    pub starts_ms: u64,
    pub ends_ms: u64,
    pub attempts: u64,
    pub configured: u64,
    pub as_of_ms: u64,
    pub checked_ms: Option<u64>,
    pub watched: bool,
    pub until_ms: u64,
    pub alerts: u64,
}
impl Scope {
    pub fn sampler_fresh(&self) -> bool {
        self.checked_ms
            .is_some_and(|t| self.as_of_ms.saturating_sub(t) <= 10000)
    }
    pub fn span(&self) -> u64 {
        self.until_ms - self.starts_ms
    }
    fn bin(&self, at: u64) -> usize {
        (((at - self.starts_ms) as u128 * BINS as u128 / self.span() as u128) as usize)
            .min(BINS - 1)
    }
    /// Match the coverage calculation, including an instantaneous event's opening dot.
    pub fn incident_bins(&self, row: &Incident) -> std::ops::RangeInclusive<usize> {
        let start = row.opened_ms.clamp(self.starts_ms, self.until_ms);
        let last = row
            .closed_ms
            .unwrap_or(self.as_of_ms)
            .saturating_sub(1)
            .clamp(start, self.until_ms);
        self.bin(start)..=self.bin(last)
    }
    pub fn boundary(&self, n: usize) -> u64 {
        self.starts_ms + (self.span() as u128 * n.min(BINS) as u128).div_ceil(BINS as u128) as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Lane {
    pub slot: u64,
    pub minutes: u64,
    pub retries: u64,
    pub skipped: u64,
    pub lost_packets: u64,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Incident {
    pub id: i64,
    pub generation: u64,
    pub node: Option<u64>,
    pub lane: Option<Lane>,
    pub kind: Kind,
    pub opened_ms: u64,
    pub closed_ms: Option<u64>,
    pub resolution: Option<Resolution>,
    pub ack_ms: Option<u64>,
    pub member: Option<u64>,
    pub observed_ms: u64,
    pub response_ms: Option<u64>,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Bucket {
    pub opened: u64,
    pub covered_ms: u64,
    pub first: Option<usize>,
}
#[derive(Debug, Serialize)]
pub struct Summary {
    pub scope: Scope,
    pub open: u64,
    pub unacknowledged: u64,
    pub recovered: u64,
    pub replaced: u64,
    pub ended: u64,
    pub union_ms: u64,
    pub sum_ms: u64,
    pub longest_ms: u64,
    pub max_response_ms: Option<u64>,
    pub affected_lanes: usize,
    pub unmatched: u64,
}
#[derive(Debug)]
pub struct Report {
    pub summary: Summary,
    pub bins: [Bucket; BINS],
    pub focus: Option<usize>,
    offsets: Vec<u64>,
}
fn read_line(reader: &mut impl BufRead, buf: &mut String) -> Result<usize> {
    buf.clear();
    let n = reader.take(LIMIT + 1).read_line(buf).map_err(|_| INVALID)?;
    if n == 0 {
        return Ok(0);
    }
    if n as u64 > LIMIT || !buf.ends_with('\n') {
        return Err(INCOMPLETE);
    }
    buf.pop();
    if buf.ends_with('\r') {
        buf.pop();
    }
    Ok(n)
}
fn number(field: &str) -> Result<u64> {
    if field.is_empty()
        || !field.bytes().all(|c| c.is_ascii_digit())
        || field.len() > 1 && field.starts_with('0')
    {
        return Err(INVALID);
    }
    field
        .parse::<u64>()
        .ok()
        .filter(|n| *n <= i64::MAX as u64)
        .ok_or(INVALID)
}
fn optional(field: &str) -> Result<Option<u64>> {
    (!field.is_empty()).then(|| number(field)).transpose()
}
fn positive(field: &str) -> Result<i64> {
    let n = number(field)? as i64;
    if n == 0 {
        return Err(INVALID);
    }
    Ok(n)
}
fn parse(line: &str, position: usize) -> Result<(Scope, Option<Incident>)> {
    // The exporter emits only ASCII numbers, closed enums and empty fields.
    // No quoting, free text, formulas or destination names are accepted.
    let f = line.split(',').collect::<Vec<_>>();
    if f.len() != 30 || f[0] != "1" {
        return Err(INVALID);
    }
    let scope = Scope {
        team: positive(f[1])?,
        room: positive(f[2])?,
        schedule: positive(f[3])?,
        starts_ms: number(f[4])?,
        ends_ms: number(f[5])?,
        attempts: number(f[6])?,
        configured: number(f[7])?,
        as_of_ms: number(f[8])?,
        checked_ms: optional(f[9])?,
        watched: match f[10] {
            "0" => false,
            "1" => true,
            _ => return Err(INVALID),
        },
        until_ms: number(f[11])?,
        alerts: number(f[12])?,
    };
    if scope.starts_ms >= scope.ends_ms
        || scope.until_ms <= scope.starts_ms
        || scope.attempts > i32::MAX as u64
        || !(1..=16).contains(&scope.configured)
        || scope.checked_ms.is_some_and(|t| t > scope.as_of_ms)
    {
        return Err(INVALID);
    }
    if scope.alerts == 0 {
        if position != 0 || f[13] != "0" || f[14..].iter().any(|v| !v.is_empty()) {
            return Err(INCOMPLETE);
        }
        return Ok((scope, None));
    }
    if number(f[13])? != position as u64 + 1 || position as u64 >= scope.alerts {
        return Err(INCOMPLETE);
    }
    let kind: Kind = serde_json::from_value(f[18].into()).map_err(|_| INVALID)?;
    let generation = number(f[15])?;
    let node = optional(f[16])?;
    let opened_ms = number(f[19])?;
    let closed_ms = optional(f[20])?;
    let resolution: Option<Resolution> = if f[21].is_empty() {
        None
    } else {
        Some(serde_json::from_value(f[21].into()).map_err(|_| INVALID)?)
    };
    let ack_ms = optional(f[22])?;
    let member = optional(f[23])?;
    let observed_ms = number(f[24])?;
    let response_ms = optional(f[25])?;
    let point = matches!(kind, Kind::Failed | Kind::Interrupted | Kind::Missed);
    let end = closed_ms.unwrap_or(scope.as_of_ms);
    if generation > scope.attempts
        || node == Some(0)
        || generation == 0 && node.is_some()
        || generation == 0
            && !matches!(
                kind,
                Kind::LateStart | Kind::Missed | Kind::Failed | Kind::Interrupted
            )
        || opened_ms < scope.starts_ms
        || opened_ms > end
        || end > scope.as_of_ms
        || end > scope.until_ms
        || closed_ms.is_some() != resolution.is_some()
        || observed_ms != end - opened_ms
        || point && (resolution != Some(Resolution::Ended) || observed_ms != 0)
        || resolution == Some(Resolution::Replaced) && generation >= scope.attempts
        || member == Some(0)
        || member.is_some() != ack_ms.is_some()
        || ack_ms.is_some_and(|t| t < opened_ms || t > scope.as_of_ms)
        || response_ms != ack_ms.map(|t| t - opened_ms)
    {
        return Err(INVALID);
    }
    let lane = if let Some(slot) = optional(f[17])? {
        if !(1..=scope.configured).contains(&slot)
            || !matches!(kind, Kind::Delivery | Kind::NoVideo)
        {
            return Err(INVALID);
        }
        Some(Lane {
            slot,
            minutes: positive(f[26])? as u64,
            retries: number(f[27])?,
            skipped: number(f[28])?,
            lost_packets: number(f[29])?,
        })
    } else {
        if f[26..].iter().any(|v| !v.is_empty()) {
            return Err(INVALID);
        }
        None
    };
    Ok((
        scope,
        Some(Incident {
            id: positive(f[14])?,
            generation,
            node,
            lane,
            kind,
            opened_ms,
            closed_ms,
            resolution,
            ack_ms,
            member,
            observed_ms,
            response_ms,
        }),
    ))
}
impl Report {
    fn new(scope: Scope) -> Self {
        let summary = Summary {
            scope,
            open: 0,
            unacknowledged: 0,
            recovered: 0,
            replaced: 0,
            ended: 0,
            union_ms: 0,
            sum_ms: 0,
            longest_ms: 0,
            max_response_ms: None,
            affected_lanes: 0,
            unmatched: 0,
        };
        Self {
            summary,
            bins: [Bucket::default(); BINS],
            offsets: Vec::new(),
            focus: None,
        }
    }
    fn add(&mut self, n: usize, e: Incident, previous_end: u64) -> Result<u64> {
        let a = &mut self.summary;
        let s = a.scope;
        match e.resolution {
            None => a.open += 1,
            Some(Resolution::Recovered) => a.recovered += 1,
            Some(Resolution::Replaced) => a.replaced += 1,
            Some(Resolution::Ended) => a.ended += 1,
        }
        if e.member.is_none() {
            a.unacknowledged += 1;
        }
        if e.lane.is_none() && matches!(e.kind, Kind::Delivery | Kind::NoVideo) {
            a.unmatched += 1;
        }
        a.sum_ms = a.sum_ms.checked_add(e.observed_ms).ok_or(INVALID)?;
        a.longest_ms = a.longest_ms.max(e.observed_ms);
        a.max_response_ms = a.max_response_ms.max(e.response_ms);
        let end = e.closed_ms.unwrap_or(s.as_of_ms);
        let begin = e.opened_ms.max(previous_end);
        a.union_ms += end.saturating_sub(begin);
        let first = s.bin(e.opened_ms);
        self.bins[first].opened += 1;
        self.bins[first].first.get_or_insert(n);
        if begin < end {
            for (i, bin) in self
                .bins
                .iter_mut()
                .enumerate()
                .take(s.bin(end - 1) + 1)
                .skip(s.bin(begin))
            {
                bin.covered_ms += s
                    .boundary(i + 1)
                    .min(end)
                    .saturating_sub(s.boundary(i).max(begin));
                bin.first.get_or_insert(n);
            }
        }
        Ok(previous_end.max(end))
    }
    pub fn pages(&self) -> usize {
        self.offsets.len()
    }
    pub fn read_page(&self, mut file: impl Read + Seek, page: usize) -> Result<Vec<Incident>> {
        let offset = *self.offsets.get(page).ok_or(INCOMPLETE)?;
        file.seek(SeekFrom::Start(offset)).map_err(|_| INVALID)?;
        let mut input = BufReader::new(file);
        let mut line = String::new();
        let mut result = Vec::new();
        let scope = self.summary.scope;
        for n in page * PAGE..((page + 1) * PAGE).min(scope.alerts as usize) {
            if read_line(&mut input, &mut line)? == 0 {
                return Err(INCOMPLETE);
            }
            let (current, e) = parse(&line, n)?;
            if current != scope {
                return Err(CHANGED);
            }
            result.push(e.ok_or(INCOMPLETE)?);
        }
        Ok(result)
    }
}

pub fn scan(input: impl Read) -> Result<Report> {
    scan_for(input, None)
}
pub fn scan_for(input: impl Read, focus: Option<i64>) -> Result<Report> {
    let mut input = BufReader::new(input);
    let mut line = String::new();
    let mut offset = read_line(&mut input, &mut line)? as u64;
    if line.trim_start_matches('\u{feff}') != HEADER {
        return Err(INVALID);
    }
    let mut report = None;
    let mut latest = None;
    let mut previous_end = 0;
    let mut seen = HashSet::new();
    let mut lanes = HashMap::new();
    let mut nodes = HashMap::new();
    loop {
        let length = read_line(&mut input, &mut line)?;
        if length == 0 {
            break;
        }
        let n = seen.len();
        let (scope, item) = parse(&line, n)?;
        if item.is_none() && report.is_some() {
            return Err(INCOMPLETE);
        }
        let out = report.get_or_insert_with(|| Report::new(scope));
        if scope != out.summary.scope {
            return Err(CHANGED);
        }
        if let Some(e) = item {
            if latest.is_some_and(|last| last >= (e.opened_ms, e.id)) || !seen.insert(e.id) {
                return Err(INCOMPLETE);
            }
            if nodes
                .insert(e.generation, e.node)
                .is_some_and(|v| v != e.node)
            {
                return Err(CHANGED);
            }
            if let Some(lane) = e.lane
                && lanes
                    .insert((e.generation, lane.slot), lane)
                    .is_some_and(|v| v != lane)
            {
                return Err(CHANGED);
            }
            if n.is_multiple_of(PAGE) {
                out.offsets.push(offset);
            }
            if focus == Some(e.id) {
                out.focus = Some(n);
            }
            latest = Some((e.opened_ms, e.id));
            previous_end = out.add(n, e, previous_end)?;
        }
        offset = offset.checked_add(length as u64).ok_or(INVALID)?;
    }
    let mut out = report.ok_or(INCOMPLETE)?;
    let s = out.summary.scope;
    if seen.len() as u64 != s.alerts
        || s.until_ms
            != s.ends_ms
                .min(s.as_of_ms)
                .max(s.starts_ms + 1)
                .max(previous_end)
    {
        return Err(INCOMPLETE);
    }
    out.summary.affected_lanes = lanes.len();
    Ok(out)
}
