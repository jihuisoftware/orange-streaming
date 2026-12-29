//! Move only the time of an unclaimed booking. The team lock also serializes
//! this transaction with the first worker claim. Keep the original retry key,
//! requested_start, immutable draft, route and price snapshot.
use super::{
    Api, BAD, CONFLICT, DB, Show, StatusCode, Transaction, audit, clock, lock_targets, one,
    preflight,
};

pub(crate) async fn apply(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    id: i64,
    expected: i64,
    start: i64,
) -> Api<Show> {
    if expected < 0 || start <= 0 {
        return Err(BAD);
    }
    let row = tx
        .query_opt(
            "SELECT s.room,s.starts,s.ends,s.time_revision,s.state,s.attempts,r.targets,
        EXISTS(SELECT 1 FROM os_show_rates WHERE schedule=s.id)
        FROM os_schedules s JOIN os_routes r ON r.id=s.route
        WHERE s.team=$1 AND s.id=$2 FOR UPDATE OF s",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let room: i64 = row.get(0);
    let old: i64 = row.get(1);
    let end: i64 = row.get(2);
    let revision: i64 = row.get(3);
    if row.get::<_, &str>(4) != "queued" || row.get::<_, i32>(5) != 0 || !row.get::<_, bool>(7) {
        return Err(CONFLICT);
    }
    if expected.checked_add(1) == Some(revision) && start == old {
        return one(tx, team, id).await;
    }
    if revision != expected || old == start {
        return Err(CONFLICT);
    }
    let targets: Vec<String> = row.get(6);
    lock_targets(tx, &targets).await?;
    let now = clock(tx).await?;
    if old <= now {
        return Err(CONFLICT);
    }
    if start <= now || start > now + 366 * 86400 {
        return Err(BAD);
    }
    let new_end = start
        .checked_add(end.checked_sub(old).ok_or(BAD)?)
        .ok_or(BAD)?;
    let window = preflight::occupancy(tx, team, room, &targets, start, new_end, Some(id)).await?;
    if !window.issues.is_empty() {
        return Err(CONFLICT);
    }
    let moved = tx
        .query_one(
            "UPDATE os_schedules SET starts=$3,ends=$4,time_revision=time_revision+1
        WHERE team=$1 AND id=$2 RETURNING
        date_trunc('month',to_timestamp($5::bigint) AT TIME ZONE 'UTC') <>
        date_trunc('month',to_timestamp(starts) AT TIME ZONE 'UTC')",
            &[&team, &id, &start, &new_end, &old],
        )
        .await
        .map_err(|_| DB)?;
    let warning = if moved.get::<_, bool>(0) {
        crate::billing::moved_budget(tx, team, id).await?
    } else {
        None
    };
    tx.execute(
        "INSERT INTO os_alert_watch(schedule,starts) VALUES($1,$2)
        ON CONFLICT(schedule) DO UPDATE SET starts=excluded.starts",
        &[&id, &start],
    )
    .await
    .map_err(|_| DB)?;
    if clock(tx).await? >= old.min(start) {
        return Err(CONFLICT);
    }
    audit(
        tx,
        team,
        user,
        "show_rescheduled",
        id,
        &format!("{old} -> {start}"),
    )
    .await?;
    let mut show = one(tx, team, id).await?;
    show.budget_warning = warning;
    Ok(show)
}
