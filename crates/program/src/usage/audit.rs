//! Read-only reconciliation of one ordered, version-14 usage CSV snapshot.
//! Rows are checked against one another, not against mutable live balances.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Read};

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub shows: u64,
    pub generations: u64,
    pub outputs: u64,
    pub partial: u64,
    pub unmetered: u64,
    pub live: u64,
    pub rejected_checkpoints: u64,
    pub cost_fen: u64,
}

#[derive(Deserialize)]
struct Row {
    row_kind: String,
    team: u64,
    month: String,
    room: u64,
    show: u64,
    generation: Option<u64>,
    destination: String,
    state: String,
    coverage: String,
    programme_ms: Option<u64>,
    output_ms: Option<u64>,
    model_calls: Option<u64>,
    media_bytes: Option<u64>,
    retries: Option<u64>,
    programme_fen_hour: Option<u64>,
    output_fen_hour: Option<u64>,
    model_fen_call: Option<u64>,
    cost_fen: Option<u64>,
    gpu_engine_ms: Option<u64>,
    gpu_sample_ms: Option<u64>,
    rejected_checkpoints: Option<u64>,
    last_checkpoint_issue: Option<String>,
    show_count: Option<u64>,
    generation_count: Option<u64>,
    targets_per_generation: Option<u64>,
}

type Check<T> = Result<T, &'static str>;
fn require(condition: bool, reason: &'static str) -> Check<()> {
    if condition { Ok(()) } else { Err(reason) }
}
fn add(value: &mut u64, increment: u64) -> Check<()> {
    *value = value.checked_add(increment).ok_or("累计值超出范围")?;
    Ok(())
}
impl Row {
    fn amount(&self) -> Check<u64> {
        let rate = |v: Option<u64>| {
            v.filter(|v| *v <= 1_000_000)
                .map(u128::from)
                .ok_or("缺少有效单价")
        };
        let programme =
            u128::from(self.programme_ms.ok_or("缺少节目时长")?) * rate(self.programme_fen_hour)?;
        let outputs =
            u128::from(self.output_ms.ok_or("缺少目标时长")?) * rate(self.output_fen_hour)?;
        let calls =
            u128::from(self.model_calls.ok_or("缺少调用次数")?) * rate(self.model_fen_call)?;
        u64::try_from((programme + outputs + 1_800_000) / 3_600_000 + calls)
            .map_err(|_| "金额超出范围")
    }
}

#[derive(Default)]
struct Totals {
    generations: u64,
    sealed: u64,
    missing: u64,
    programme: u64,
    outputs: u64,
    calls: u64,
    bytes: u64,
    retries: u64,
    gpu: Option<u64>,
    sampled: u64,
    rejected: u64,
    current: Option<String>,
    targets: BTreeSet<String>,
}
impl Totals {
    fn end_generation(&self, show: &Row) -> Check<()> {
        if self.current.as_deref().is_some_and(|v| v != "unmeasured") {
            require(
                show.targets_per_generation == Some(self.targets.len() as u64),
                "目标数量与本场不符",
            )?;
        }
        Ok(())
    }
    fn detail(&mut self, show: &Row, row: Row, summary: &mut Summary) -> Check<()> {
        require(
            (show.room, show.show) == (row.room, row.show) && row.state == show.state,
            "明细与场次不匹配",
        )?;
        require(
            row.cost_fen.is_none()
                && row.programme_fen_hour.is_none()
                && row.output_fen_hour.is_none()
                && row.model_fen_call.is_none()
                && row.show_count.is_none()
                && row.generation_count.is_none()
                && row.targets_per_generation.is_none(),
            "明细不得重复计价或声明总数",
        )?;
        match row.row_kind.as_str() {
            "generation" => {
                self.end_generation(show)?;
                self.targets.clear();
                self.generations += 1;
                summary.generations += 1;
                require(
                    row.generation == Some(self.generations) && row.destination.is_empty(),
                    "代次缺失或重复",
                )?;
                require(
                    row.output_ms.is_none() && row.media_bytes.is_none() && row.retries.is_none(),
                    "代次混入目标读数",
                )?;
                let n = row.rejected_checkpoints.unwrap_or(0);
                require(
                    (n > 0) == row.last_checkpoint_issue.is_some(),
                    "异常读数和原因不一致",
                )?;
                add(&mut self.rejected, n)?;
                match row.coverage.as_str() {
                    "unmeasured" => {
                        self.missing += 1;
                        require(
                            row.programme_ms.is_none()
                                && row.model_calls.is_none()
                                && row.gpu_engine_ms.is_none()
                                && row.gpu_sample_ms.is_none(),
                            "未取得读数的代次包含用量",
                        )?;
                    }
                    "complete" | "checkpoint" => {
                        self.sealed += u64::from(row.coverage == "complete");
                        add(
                            &mut self.programme,
                            row.programme_ms.ok_or("缺少代次节目时长")?,
                        )?;
                        add(&mut self.calls, row.model_calls.ok_or("缺少代次调用次数")?)?;
                        add(
                            &mut self.sampled,
                            row.gpu_sample_ms.ok_or("缺少 GPU 采样时长")?,
                        )?;
                        if let Some(n) = row.gpu_engine_ms {
                            add(self.gpu.get_or_insert(0), n)?;
                        }
                    }
                    _ => return Err("无法识别代次状态"),
                }
                self.current = Some(row.coverage);
            }
            "output" => {
                require(
                    row.generation == Some(self.generations)
                        && self.current.as_ref() == Some(&row.coverage)
                        && row.coverage != "unmeasured",
                    "目标缺少对应代次",
                )?;
                require(
                    row.programme_ms.is_none()
                        && row.model_calls.is_none()
                        && row.gpu_engine_ms.is_none()
                        && row.gpu_sample_ms.is_none()
                        && row.rejected_checkpoints.is_none()
                        && row.last_checkpoint_issue.is_none(),
                    "目标混入代次读数",
                )?;
                let name = row
                    .destination
                    .strip_prefix("output:")
                    .ok_or("无效的目标")?;
                require(
                    (1..=64).contains(&name.len())
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                        && self.targets.len() < 16
                        && self.targets.insert(name.into()),
                    "目标重复或无效",
                )?;
                add(&mut self.outputs, row.output_ms.ok_or("缺少目标时长")?)?;
                add(&mut self.bytes, row.media_bytes.ok_or("缺少目标字节数")?)?;
                add(&mut self.retries, row.retries.ok_or("缺少重试次数")?)?;
                summary.outputs += 1;
            }
            _ => return Err("无法识别明细行"),
        }
        Ok(())
    }

    fn finish(self, row: Row, summary: &mut Summary) -> Check<()> {
        self.end_generation(&row)?;
        require(
            row.generation_count == Some(self.generations),
            "执行代次数不匹配",
        )?;
        require(
            row.rejected_checkpoints == Some(self.rejected) && row.last_checkpoint_issue.is_none(),
            "异常读数合计不匹配",
        )?;
        summary.shows += 1;
        add(&mut summary.rejected_checkpoints, self.rejected)?;
        if row.coverage == "unmetered" {
            require(
                row.cost_fen.is_none()
                    && row.programme_ms.is_none()
                    && row.output_ms.is_none()
                    && row.media_bytes.is_none()
                    && row.retries.is_none()
                    && row.model_calls.is_none()
                    && self.generations == self.missing
                    && row.targets_per_generation.is_none(),
                "历史未计量场次含有计费读数",
            )?;
            summary.unmetered += 1;
            return Ok(());
        }
        require(
            row.targets_per_generation
                .is_some_and(|n| (1..=16).contains(&n)),
            "本场目标数无效",
        )?;
        match row.coverage.as_str() {
            "unstarted" if self.generations == 0 => {}
            "complete" if self.generations > 0 && self.sealed == self.generations => {}
            "live" if self.missing == 0 && self.sealed + 1 == self.generations => summary.live += 1,
            "partial" if self.sealed < self.generations => summary.partial += 1,
            _ => return Err("场次状态与代次不匹配"),
        }
        require(
            row.programme_ms == Some(self.programme)
                && row.output_ms == Some(self.outputs)
                && row.model_calls == Some(self.calls)
                && row.media_bytes == Some(self.bytes)
                && row.retries == Some(self.retries)
                && row.gpu_engine_ms == self.gpu
                && row.gpu_sample_ms == Some(self.sampled),
            "用量明细合计与场次不符",
        )?;
        let cost = row.amount()?;
        require(row.cost_fen == Some(cost), "单价与用量折算金额不符")?;
        add(&mut summary.cost_fen, cost)
    }
}

pub fn verify(input: impl Read) -> Result<Summary, String> {
    let mut reader = csv::Reader::from_reader(input);
    let headers = reader.headers().map_err(|_| "无法读取账单表头")?;
    const COLUMNS: &str = "row_kind,team,month,room,show,generation,destination,state,coverage,programme_ms,output_ms,model_calls,media_bytes,retries,programme_fen_hour,output_fen_hour,model_fen_call,cost_fen,gpu_engine_ms,gpu_sample_ms,gpu_status,rejected_checkpoints,last_checkpoint_issue,node_id,began_utc,ended_utc,show_count,generation_count,targets_per_generation";
    if !headers.iter().eq(COLUMNS.split(',')) {
        return Err("需要包含完整原始列的版本 14 账单 CSV".into());
    }
    let mut summary = Summary::default();
    let mut current: Option<Row> = None;
    let mut totals = Totals::default();
    let mut expected = None;
    let mut seen = BTreeSet::new();
    for (index, record) in reader.deserialize::<Row>().enumerate() {
        let number = index + 2;
        let row = record.map_err(|_| format!("第 {number} 行格式错误"))?;
        let result: Check<()> = (|| {
            if let Some(show) = current.as_ref() {
                require(
                    show.team == row.team && show.month == row.month,
                    "混入其他团队或月份",
                )?;
            }
            if row.row_kind == "show" {
                require(
                    row.team > 0
                        && row.show > 0
                        && row.room > 0
                        && row.destination.is_empty()
                        && row.generation.is_none(),
                    "场次标识无效",
                )?;
                require(seen.insert(row.show), "重复的场次编号")?;
                require(
                    row.month.len() == 7
                        && row.month.as_bytes()[4] == b'-'
                        && row.month.as_bytes()[..4].iter().all(u8::is_ascii_digit)
                        && row.month[5..]
                            .parse::<u8>()
                            .is_ok_and(|v| (1..=12).contains(&v)),
                    "无效账期",
                )?;
                let count = row.show_count.ok_or("缺少场次总数")?;
                require(*expected.get_or_insert(count) == count, "场次总数不一致")?;
                if let Some(prev) = current.take() {
                    require(
                        (prev.room, prev.show) < (row.room, row.show),
                        "场次重复或顺序异常",
                    )?;
                    std::mem::take(&mut totals).finish(prev, &mut summary)?;
                }
                current = Some(row);
                Ok(())
            } else {
                totals.detail(
                    current.as_ref().ok_or("明细之前缺少场次")?,
                    row,
                    &mut summary,
                )
            }
        })();
        result.map_err(|e| format!("第 {number} 行附近，{e}"))?;
    }
    if let Some(last) = current {
        totals.finish(last, &mut summary)?;
    }
    require(summary.shows == expected.unwrap_or(0), "部分场次缺失")?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DATA: &str = concat!(
        "row_kind,team,month,room,show,generation,destination,state,coverage,programme_ms,output_ms,model_calls,media_bytes,retries,programme_fen_hour,output_fen_hour,model_fen_call,cost_fen,gpu_engine_ms,gpu_sample_ms,gpu_status,rejected_checkpoints,last_checkpoint_issue,node_id,began_utc,ended_utc,show_count,generation_count,targets_per_generation\n",
        "show,5,2026-12,5,11,,,ended,partial,14040,28080,0,5057331,0,3600,1800,17,28,,0,unavailable,0,,,,,1,2,2\n",
        "generation,5,2026-12,5,11,1,,ended,checkpoint,7640,,0,,,,,,,,0,unavailable,0,,4,2026-12-20 19:21:45,2026-12-20 19:22:02,,,\n",
        "output,5,2026-12,5,11,1,output:out0,ended,checkpoint,,7640,,1644576,0,,,,,,,not_per_output,,,,,,,,\n",
        "output,5,2026-12,5,11,1,output:out1,ended,checkpoint,,7640,,1146877,0,,,,,,,not_per_output,,,,,,,,\n",
        "generation,5,2026-12,5,11,2,,ended,complete,6400,,0,,,,,,,,0,unavailable,0,,5,2026-12-20 19:22:02,2026-12-20 19:22:09,,,\n",
        "output,5,2026-12,5,11,2,output:out0,ended,complete,,6400,,1336084,0,,,,,,,not_per_output,,,,,,,,\n",
        "output,5,2026-12,5,11,2,output:out1,ended,complete,,6400,,929794,0,,,,,,,not_per_output,,,,,,,,\n"
    );
    #[test]
    fn recomputes_once_per_show_and_preserves_partial_coverage() {
        let report = verify(DATA.as_bytes()).unwrap();
        assert_eq!(
            (report.shows, report.generations, report.outputs),
            (1, 2, 4)
        );
        assert_eq!((report.partial, report.cost_fen), (1, 28));
        assert_eq!(
            verify(DATA.lines().next().unwrap().as_bytes())
                .unwrap()
                .shows,
            0
        );
    }
    #[test]
    fn missing_duplicate_mixed_and_repriced_rows_fail() {
        for (before, after) in [
            ("17,28", "17,27"),
            ("output:out1", "output:out0"),
            ("1644576", "1644577"),
            ("output,5", "output,6"),
            ("2026-12,5", "2026-11,5"),
            ("1,2,2\n", "2,2,2\n"),
            ("partial", "complete"),
            ("output:out0", "output:invalid id"),
            ("28080", "-28080"),
            ("generation,5", "invalid,5"),
        ] {
            let changed = DATA.replacen(before, after, 1);
            assert_ne!(changed, DATA);
            assert!(verify(changed.as_bytes()).is_err(), "{before}");
        }
        assert!(
            verify(
                DATA.lines()
                    .take(7)
                    .collect::<Vec<_>>()
                    .join("\n")
                    .as_bytes()
            )
            .is_err()
        );
    }
}
