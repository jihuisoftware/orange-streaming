//! Team alerts use a separate sampler. No lease or worker command waits
//! for a page read, a recovery decision or a member acknowledgement.
pub(crate) mod export;
use crate::store::{Api, audit};
use axum::http::StatusCode;
use deadpool_postgres::Pool;
use orange_program::{
    team::{
        Member,
        alerts::{Entry, Filter, PAGE, Page},
    },
    viewing::SEND_PROGRESS_MS,
};
use tokio_postgres::Transaction;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

pub(crate) async fn sweep(pool: &Pool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut db = pool.get().await?;
    let mut after = 0i64;
    loop {
        let tx = db.transaction().await?;
        // Replicated services serialize each bounded batch. A failed
        // connection cannot leave a persistent owner lock behind.
        if !tx
            .query_one("SELECT pg_try_advisory_xact_lock(1925018396)", &[])
            .await?
            .get::<_, bool>(0)
        {
            return Ok(());
        }
        let next: Option<i64> = tx
            .query_one(
                include_str!("alerts/scan.sql"),
                &[&after, &(SEND_PROGRESS_MS as i64)],
            )
            .await?
            .get(0);
        if next.is_none() {
            tx.execute(
                "UPDATE os_alert_health SET checked_at=clock_timestamp() WHERE singleton AND
                (checked_at IS NULL OR checked_at<clock_timestamp()-interval '2 seconds')",
                &[],
            )
            .await?;
        }
        tx.commit().await?;
        let Some(id) = next else {
            return Ok(());
        };
        after = id;
    }
}

pub(crate) async fn read(
    tx: &Transaction<'_>,
    team: i64,
    user: &Member,
    filter: Filter,
    before: Option<i64>,
) -> Api<Page> {
    if before.is_some_and(|n| n <= 0) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let clause = match filter {
        Filter::Unread => "a.acknowledged IS NULL",
        Filter::Active => "a.closed IS NULL",
        Filter::All => "true",
    };
    let sql=format!("WITH totals AS (
        SELECT (SELECT count(*) FROM os_alerts WHERE team=$1 AND closed IS NULL) AS active,
               (SELECT count(*) FROM os_alerts WHERE team=$1 AND acknowledged IS NULL) AS unread,
               coalesce((SELECT checked_at BETWEEN clock_timestamp()-interval '10 seconds' AND clock_timestamp()
                  FROM os_alert_health WHERE singleton),false) AS fresh
        )
        SELECT totals.*,p.id,p.room,p.schedule,p.generation,p.kind,p.destination,
            to_char(p.opened AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
            to_char(p.closed AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),p.resolution,
            to_char(p.acknowledged AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),p.acknowledged_by
        FROM totals LEFT JOIN (
            SELECT a.*,s.room FROM os_alerts a JOIN os_schedules s ON s.id=a.schedule AND s.team=a.team
            WHERE a.team=$1 AND ($2::bigint IS NULL OR a.id<$2) AND {clause}
            ORDER BY a.id DESC LIMIT $3
        ) p ON true ORDER BY p.id DESC");
    let rows = tx
        .query(&sql, &[&team, &before, &(PAGE as i64 + 1)])
        .await
        .map_err(|_| DB)?;
    let counts = rows.first().ok_or(DB)?;
    let mut page = Page {
        team,
        member: user.id,
        role: user.role,
        filter,
        before,
        active: counts.get(0),
        unread: counts.get(1),
        fresh: counts.get(2),
        more: rows.len() > PAGE,
        entries: vec![],
    };
    for row in rows.iter().take(PAGE) {
        let Some(id) = row.get::<_, Option<i64>>(3) else {
            break;
        };
        page.entries.push(Entry {
            id,
            room: row.get(4),
            show: row.get(5),
            generation: row.get(6),
            kind: serde_json::from_value(row.get::<_, String>(7).into()).map_err(|_| DB)?,
            destination: row.get(8),
            opened_utc: row.get(9),
            closed_utc: row.get(10),
            resolution: row
                .get::<_, Option<String>>(11)
                .map(|v| serde_json::from_value(v.into()))
                .transpose()
                .map_err(|_| DB)?,
            acknowledged_utc: row.get(12),
            acknowledged_by: row.get(13),
        });
    }
    Ok(page)
}

pub(crate) async fn acknowledge(tx: &Transaction<'_>, team: i64, member: i64, id: i64) -> Api<()> {
    let row = tx
        .query_opt(
            "SELECT schedule,generation,kind,acknowledged_by FROM os_alerts
        WHERE team=$1 AND id=$2 FOR UPDATE",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if let Some(by) = row.get::<_, Option<i64>>(3) {
        return if by == member {
            Ok(())
        } else {
            Err(StatusCode::CONFLICT)
        };
    }
    tx.execute("UPDATE os_alerts SET acknowledged=clock_timestamp(),acknowledged_by=$3 WHERE team=$1 AND id=$2",
        &[&team,&id,&member]).await.map_err(|_|DB)?;
    audit(
        tx,
        team,
        member,
        "alert_acknowledged",
        id,
        &format!(
            "show {} generation {} {}",
            row.get::<_, i64>(0),
            row.get::<_, i32>(1),
            row.get::<_, String>(2)
        ),
    )
    .await
}
