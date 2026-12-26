//! A new media generation never shares a publisher grant with its predecessor.
use super::{Pool, Result};
use orange_program::team::PUBLISH_LEASE_MS;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio_postgres::Transaction;

pub(super) fn deadline() -> Result<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok((now + Duration::from_millis(PUBLISH_LEASE_MS)).as_millis() as u64)
}

/// Called with the team's row locked. Closing the run, invalidating its
/// controls and freeing all output claims must commit in one transaction.
pub(super) async fn reap(tx: &Transaction<'_>, team: i64, now: i64) -> Result<()> {
    tx.execute(
        "WITH expired AS (SELECT id,granted_at FROM os_schedules
         WHERE team=$1 AND state IN ('starting','sending','stopping') AND NOT os_publisher_live(heartbeat,granted_at)
         FOR UPDATE),
        stale AS (UPDATE os_schedules s SET granted_at=NULL,state=CASE WHEN state='stopping' OR ends<=$2 THEN 'interrupted' ELSE 'queued' END
         FROM expired e WHERE s.id=e.id
         RETURNING s.id,s.attempts,s.route,s.node,s.runner,s.heartbeat,e.granted_at),
        closed AS (UPDATE os_playout_runs x SET ended=$2,reason='lease_expired',lost_at=clock_timestamp(),last_grant_at=stale.granted_at
                    FROM stale WHERE x.schedule=stale.id AND x.generation=stale.attempts AND x.ended IS NULL),
        retired AS (DELETE FROM os_node_workers w USING stale
                    WHERE w.route=stale.route AND w.node=stale.node AND w.runner=stale.runner AND w.seen_at<=stale.heartbeat),
        transfers AS (UPDATE os_node_transfers t SET phase='aborted' FROM stale
            WHERE t.schedule=stale.id AND t.generation=stale.attempts AND t.phase IN ('waiting','ready','releasing')),
        cleared AS (DELETE FROM os_control_status c USING stale WHERE c.schedule=stale.id AND c.generation=stale.attempts),
        pictures AS (DELETE FROM os_previews p USING stale WHERE p.schedule=stale.id AND p.generation=stale.attempts),
        abandoned AS (UPDATE os_live_cues q SET state=CASE WHEN q.state='claimed' THEN 'unconfirmed' ELSE 'cancelled' END,payload=NULL FROM stale
            WHERE q.schedule=stale.id AND q.generation=stale.attempts AND q.state IN ('queued','claimed'))
        DELETE FROM os_live_outputs WHERE schedule IN (SELECT id FROM stale)",
        &[&team,&now],
    ).await?;
    Ok(())
}

/// A team can lose every supervisor. The service still has to release
/// shared destinations so another team's next booking is not stranded.
pub(crate) async fn sweep(pool: &Pool) -> Result<()> {
    let mut db = pool.get().await?;
    let expired=db.query("SELECT DISTINCT team FROM os_schedules WHERE state IN ('starting','sending','stopping')
        AND NOT os_publisher_live(heartbeat,granted_at) ORDER BY team LIMIT 64",&[]).await?;
    for row in expired {
        let team: i64 = row.get(0);
        let tx = db.transaction().await?;
        if let Some(clock) = tx
            .query_opt(
                "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint FROM os_teams
            WHERE id=$1 FOR UPDATE SKIP LOCKED",
                &[&team],
            )
            .await?
        {
            reap(&tx, team, clock.get(0)).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
