//! Database inspection never calls the startup path. Keep the report numeric
//! and categorical so it can be shared without team or connection details.
use super::{Failure, MIGRATIONS, Pool, Transaction, pool};
use serde::Serialize;
use tokio_postgres::IsolationLevel;

const TARGET: usize = MIGRATIONS.len();
const VERSION: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Empty,
    UpgradeRequired,
    Current,
    Newer,
    InvalidHistory,
    Unrecognized,
}

#[derive(Serialize)]
pub struct Report {
    version: &'static str,
    required_schema: usize,
    installed_schema: Option<usize>,
    pending_migrations: Option<usize>,
    pub status: Status,
    activity: Option<Activity>,
}
#[derive(Serialize)]
struct Activity {
    active_shows: i64,
    due_now: i64,
    starts_within_15_minutes: i64,
    recent_workers: i64,
}

fn history(first: Option<i32>, last: Option<i32>, rows: i64, distinct: i64) -> Status {
    if first != Some(1) || rows <= 0 || distinct != rows || last.map(i64::from) != Some(rows) {
        Status::InvalidHistory
    } else if rows > TARGET as i64 {
        Status::Newer
    } else if rows == TARGET as i64 {
        Status::Current
    } else {
        Status::UpgradeRequired
    }
}

async fn schema(tx: &Transaction<'_>) -> Result<Report> {
    let mut report = Report {
        version: VERSION,
        required_schema: TARGET,
        installed_schema: None,
        pending_migrations: None,
        status: Status::Unrecognized,
        activity: None,
    };
    let exists: bool = tx
        .query_one("SELECT to_regclass('os_schema') IS NOT NULL", &[])
        .await?
        .get(0);
    if !exists {
        let occupied:bool=tx.query_one("SELECT EXISTS(
            SELECT 1 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
            WHERE n.nspname=current_schema() AND c.relkind IN ('r','p','f','m','v','S'))",&[]).await?.get(0);
        if !occupied {
            report.status = Status::Empty;
            report.installed_schema = Some(0);
            report.pending_migrations = Some(TARGET);
        }
        return Ok(report);
    }
    let row = tx
        .query_one(
            "SELECT min(version),max(version),count(*),count(DISTINCT version) FROM os_schema",
            &[],
        )
        .await?;
    let count: i64 = row.try_get(2)?;
    report.status = history(row.try_get(0)?, row.try_get(1)?, count, row.try_get(3)?);
    if report.status == Status::InvalidHistory {
        return Ok(report);
    }
    let installed = usize::try_from(count)?;
    report.installed_schema = Some(installed);
    if report.status == Status::Newer {
        return Ok(report);
    }
    // Check milestones used by this command, including the newest migration.
    // This is a compatibility check, not a full structural or data audit.
    let ok: bool = tx
        .query_one(
            "SELECT to_regclass('os_teams') IS NOT NULL
        AND to_regclass('os_members') IS NOT NULL AND to_regclass('os_rooms') IS NOT NULL
        AND to_regclass('os_events') IS NOT NULL
        AND ($1::bigint<2 OR to_regclass('os_schedules') IS NOT NULL)
        AND ($1<3 OR to_regclass('os_show_rates') IS NOT NULL)
        AND ($1<7 OR to_regclass('os_node_workers') IS NOT NULL)
        AND ($1<25 OR to_regclass('os_alert_watch') IS NOT NULL)
        AND ($1<26 OR EXISTS(SELECT FROM pg_catalog.pg_attribute
            WHERE attrelid=to_regclass('os_schedules') AND attname='time_revision'
            AND atttypid='bigint'::regtype AND attnotnull AND NOT attisdropped))
        AND ($1<27 OR 2=(SELECT count(*) FROM pg_catalog.pg_constraint
            WHERE conrelid=to_regclass('os_alerts') AND contype='c' AND convalidated
            AND conname IN ('os_alert_kind_v27','os_alert_lane_v27')))
        AND ($1<28 OR (to_regclass('os_transfer_holds') IS NOT NULL
            AND to_regprocedure('os_team_slot_available(bigint,bigint,bigint,text,integer)') IS NOT NULL
            AND to_regprocedure('os_node_slot_available(bigint,bigint,text)') IS NOT NULL
            AND EXISTS(SELECT FROM pg_catalog.pg_trigger WHERE tgrelid=to_regclass('os_node_transfers')
                AND tgname='os_guard_transfer_capacity' AND tgenabled IN ('O','A'))))",
            &[&count],
        )
        .await?
        .get(0);
    if !ok {
        report.status = Status::InvalidHistory;
        return Ok(report);
    }
    report.pending_migrations = Some(TARGET - installed);
    Ok(report)
}

async fn activity(tx: &Transaction<'_>, installed: usize) -> Result<Activity> {
    let mut a = Activity {
        active_shows: 0,
        due_now: 0,
        starts_within_15_minutes: 0,
        recent_workers: 0,
    };
    if installed >= 2 {
        let now: i64 = tx
            .query_one(
                "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
                &[],
            )
            .await?
            .get(0);
        let r = tx
            .query_one(
                "SELECT
            count(*) FILTER (WHERE state IN ('starting','sending','stopping')),
            count(*) FILTER (WHERE state='queued' AND starts<=$1 AND ends>$1),
            count(*) FILTER (WHERE state='queued' AND starts>$1 AND starts<=$1+900)
            FROM os_schedules WHERE state IN ('starting','sending','stopping','queued')",
                &[&now],
            )
            .await?;
        a.active_shows = r.get(0);
        a.due_now = r.get(1);
        a.starts_within_15_minutes = r.get(2);
        if installed >= 7 {
            a.recent_workers = tx
                .query_one(
                    "SELECT count(*) FROM os_node_workers WHERE seen_at>=$1::bigint-15",
                    &[&now],
                )
                .await?
                .get(0);
        }
    }
    Ok(a)
}

async fn inspect(pool: &Pool, with_activity: bool) -> Result<Report> {
    let mut conn = pool.get().await?;
    let tx = conn
        .build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await?;
    let mut report = schema(&tx).await?;
    if with_activity && let Some(n) = report.pending_migrations {
        report.activity = Some(activity(&tx, TARGET - n).await?);
    }
    tx.rollback().await?;
    Ok(report)
}

pub async fn check(dsn: &str) -> Result<Report> {
    let pool = pool(dsn)?;
    inspect(&pool, true)
        .await
        .map_err(|_| "database inspection unavailable".into())
}

/// Refuse missing or pending versions before starting services. The database
/// work for the selected command still runs with its ordinary permissions.
pub async fn current(dsn: &str) -> Result<Pool> {
    let pool = pool(dsn)?;
    let report = inspect(&pool, false)
        .await
        .map_err(|_| "database inspection unavailable")?;
    if report.status != Status::Current {
        return Err("team schema is not current, run check-database".into());
    }
    Ok(pool)
}

pub async fn migrate(dsn: &str, from: usize) -> Result<usize> {
    let pool = pool(dsn)?;
    upgrade(&pool, Some(from)).await.map_err(|e| {
        // Database errors can carry connection details or sensitive SQL context.
        if e.is::<tokio_postgres::Error>() || e.is::<deadpool_postgres::PoolError>() {
            "database migration unavailable, check service logs and run check-database".into()
        } else {
            e
        }
    })
}

/// All startup migrations serialize on the same transaction-scoped lock.
/// Read the history after acquiring it so concurrent attempts cannot run a
/// migration twice. The explicit maintenance command also checks its baseline.
pub(super) async fn upgrade(pool: &Pool, from: Option<usize>) -> Result<usize> {
    let mut conn = pool.get().await?;
    let tx = conn.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock(1925018395)", &[])
        .await?;
    let before = schema(&tx).await?;
    let Some(pending) = before.pending_migrations else {
        return Err("unsupported team schema, run check-database".into());
    };
    let installed = TARGET - pending;
    if let Some(expected) = from {
        if installed != expected {
            return Err("database version changed, run check-database".into());
        }
        if installed >= 2 && pending > 0 {
            tx.batch_execute("LOCK TABLE os_schedules IN SHARE MODE NOWAIT")
                .await?;
            if installed >= 7 {
                tx.batch_execute("LOCK TABLE os_node_workers IN SHARE MODE NOWAIT")
                    .await?;
            }
            let a = activity(&tx, installed).await?;
            if a.active_shows > 0 || a.due_now > 0 || a.recent_workers > 0 {
                return Err("team playout activity detected, run check-database".into());
            }
        }
    }
    for sql in &MIGRATIONS[installed..] {
        tx.batch_execute(sql).await?;
    }
    if pending > 0 && schema(&tx).await?.status != Status::Current {
        return Err("incomplete team migration".into());
    }
    tx.commit().await?;
    Ok(pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_only_an_unbroken_migration_history() {
        let v = TARGET as i32;
        assert_eq!(
            history(Some(1), Some(v), v.into(), v.into()),
            Status::Current
        );
        assert_eq!(history(Some(1), Some(1), 1, 1), Status::UpgradeRequired);
        assert_eq!(
            history(Some(1), Some(v + 1), (v + 1).into(), (v + 1).into()),
            Status::Newer
        );
        for (first, last, n, d) in [
            (None, None, 0, 0),
            (Some(1), Some(3), 2, 2),
            (Some(2), Some(2), 1, 1),
            (Some(1), Some(3), 3, 2),
        ] {
            assert_eq!(history(first, last, n, d), Status::InvalidHistory);
        }
    }
}
