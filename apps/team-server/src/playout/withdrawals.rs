//! Check only in-flight team responses between the ordinary lease renewals.
//! A delay or failure in the optional checks must not stall a healthy
//! programme. The issuing job and worker each check the exact receipt.
use super::{Job, Pool, Result, Value};
use orange_program::team::answers::{Report, WINDOW, Withdrawal};
use tokio::{
    io::AsyncWriteExt,
    process::ChildStdin,
    time::{Duration, Instant, sleep_until, timeout_at},
};

const HEARTBEAT: Duration = Duration::from_millis(450);
const STEP: Duration = Duration::from_millis(75);
#[cfg(test)]
mod tests;

pub(super) struct Watch(Vec<i64>);
impl Watch {
    pub(super) fn new(status: &Value, cue: Option<&Value>) -> Self {
        let mut ids = Vec::new();
        if status["withdrawal_version"] == 1 {
            if let Some(entries) = status["answer_progress"]
                .as_array()
                .filter(|v| v.len() <= WINDOW)
            {
                for item in entries {
                    if let Ok(report) = serde_json::from_value::<Report>(item.clone())
                        && report.valid()
                        && !report.stage.terminal()
                        && !ids.contains(&report.receipt)
                    {
                        ids.push(report.receipt);
                    }
                }
            }
            // The worker may not have emitted a first status for this new
            // selection yet. A normal operator question is never eligible.
            if let Some(cue) = cue {
                let command = &cue["operator_command"];
                if (command["command"] == "team_reply"
                    || command["command"] == "ask" && command["audience"] == true)
                    && let Some(id) = cue["receipt"].as_i64().filter(|n| *n > 0)
                    && !ids.contains(&id)
                {
                    ids.push(id);
                }
            }
        }
        Self(ids)
    }

    async fn withdrawn(&self, pool: &Pool, job: &Job) -> Result<Vec<i64>> {
        let db = pool.get().await?;
        Ok(db.query("SELECT q.id FROM os_live_cues q JOIN os_schedules s ON s.id=q.schedule
            WHERE q.schedule=$1 AND q.generation=$2 AND q.id=ANY($3::bigint[])
              AND s.attempts=q.generation AND s.node=$4 AND s.runner=$5 AND s.state='sending'
              AND s.ends>extract(epoch FROM clock_timestamp()) AND os_publisher_live(s.heartbeat,s.granted_at)
              AND q.answer_withdrawn AND q.answer_silence IS NULL AND q.answer_number IS NOT NULL
              AND q.state IN ('claimed','accepted','unconfirmed')",
            &[&job.id,&job.generation,&self.0,&job.node,&job.runner]).await?
            .into_iter().map(|r|r.get(0)).collect())
    }

    pub(super) async fn until_next_heartbeat(
        mut self,
        pool: &Pool,
        job: &Job,
        input: &mut ChildStdin,
        deadline: u64,
    ) -> Result<()> {
        let end = Instant::now() + HEARTBEAT;
        while !self.0.is_empty() && Instant::now() < end {
            let start = Instant::now();
            let Ok(Ok(ids)) = timeout_at(end, self.withdrawn(pool, job)).await else {
                break;
            };
            for receipt in ids {
                let signal = Withdrawal {
                    withdraw_team_answer: receipt,
                    valid_until_ms: deadline,
                };
                let payload = format!("{}\n", serde_json::json!(signal));
                input.write_all(payload.as_bytes()).await?;
                self.0.retain(|&id| id != receipt);
            }
            sleep_until((start + STEP).min(end)).await;
        }
        sleep_until(end).await;
        Ok(())
    }
}
