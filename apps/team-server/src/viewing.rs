use crate::store::{Api, audit};
use axum::http::StatusCode;
use orange_program::viewing::{Check, Delivery, Observation};
use tokio_postgres::Transaction;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

pub async fn history(tx: &Transaction<'_>, team: i64, show: i64) -> Api<Vec<Observation>> {
    let rows=tx.query("SELECT v.seq,to_char(v.at AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS.MS'),v.member,v.generation,v.data::text
        FROM os_viewer_checks v JOIN os_schedules s ON s.id=v.schedule WHERE s.team=$1 AND s.id=$2 ORDER BY v.seq DESC LIMIT 200",&[&team,&show]).await.map_err(|_|DB)?;
    rows.iter().map(parse).collect()
}
pub async fn latest(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: i32,
) -> Api<Vec<Observation>> {
    let rows=tx.query("SELECT DISTINCT ON (v.data->>'destination',v.data->>'receiver') v.seq,to_char(v.at AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS.MS'),v.member,v.generation,v.data::text
        FROM os_viewer_checks v JOIN os_schedules s ON s.id=v.schedule WHERE s.team=$1 AND s.id=$2 AND v.generation=$3
        ORDER BY v.data->>'destination',v.data->>'receiver',v.seq DESC",&[&team,&show,&generation]).await.map_err(|_|DB)?;
    rows.iter().map(parse).collect()
}
fn parse(r: &tokio_postgres::Row) -> Api<Observation> {
    Ok(Observation {
        sequence: r.get(0),
        at_utc: r.get(1),
        member: Some(r.get(2)),
        generation: r.get(3),
        check: serde_json::from_str(r.get(4)).map_err(|_| DB)?,
    })
}
pub async fn save(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    show: i64,
    generation: i32,
    check: &Check,
) -> Api<()> {
    if !check.valid() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let row=tx.query_opt("SELECT attempts,state,heartbeat>=floor(extract(epoch FROM clock_timestamp()))-3 AND ends>floor(extract(epoch FROM clock_timestamp()))
        FROM os_schedules WHERE team=$1 AND id=$2 FOR UPDATE",&[&team,&show]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    let old=tx.query_opt(
        "SELECT generation,data::text FROM os_viewer_checks WHERE schedule=$1 AND member=$2 AND request_id=$3",
        &[&show,&user,&check.request_id],
    ).await.map_err(|_|DB)?;
    if let Some(old) = old {
        let previous: Check = serde_json::from_str(old.get(1)).map_err(|_| DB)?;
        if old.get::<_, i32>(0) != generation || previous != *check {
            return Err(StatusCode::CONFLICT);
        }
        return Ok(());
    }
    if row.get::<_, i32>(0) != generation
        || row.get::<_, &str>(1) != "sending"
        || row.get::<_, Option<bool>>(2) != Some(true)
    {
        return Err(StatusCode::CONFLICT);
    }
    let status=tx.query_opt("SELECT (value->'delivery')::text FROM os_control_status WHERE schedule=$1 AND generation=$2",&[&show,&generation]).await.map_err(|_|DB)?;
    let targets: Vec<Delivery> = status
        .and_then(|r| r.get::<_, Option<String>>(0))
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !targets.iter().any(|d| {
        d.destination == check.destination
            && d.connection == check.connection
            && d.state == "sending"
    }) {
        return Err(StatusCode::CONFLICT);
    }
    let data = serde_json::to_string(check).map_err(|_| DB)?;
    tx.execute("INSERT INTO os_viewer_checks(schedule,generation,member,request_id,data) VALUES($1,$2,$3,$4,$5::text::jsonb)",
        &[&show,&generation,&user,&check.request_id,&data]).await.map_err(|_|DB)?;
    audit(
        tx,
        team,
        user,
        "viewer_check",
        show,
        &format!(
            "{} · 第 {} 代 · {} #{} · {}",
            check.receiver.label(),
            generation,
            check.destination,
            check.connection,
            check.result()
        ),
    )
    .await
}
