pub(crate) mod recovery;
use crate::store::{Api, audit};
use axum::http::StatusCode;
use orange_program::team::recovery::Recognition;
use orange_program::viewing::{Check, Observation};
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
    recognition: Option<Recognition>,
) -> Api<()> {
    if !check.valid() || (recognition.is_some() && (!check.picture || generation < 2)) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let row=tx.query_opt("SELECT attempts,state,heartbeat>=floor(extract(epoch FROM clock_timestamp()))-3 AND ends>floor(extract(epoch FROM clock_timestamp()))
        FROM os_schedules WHERE team=$1 AND id=$2 FOR UPDATE",&[&team,&show]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    let old=tx.query_opt(
        "SELECT generation,data::text,recognition::text FROM os_viewer_checks WHERE schedule=$1 AND member=$2 AND request_id=$3",
        &[&show,&user,&check.request_id],
    ).await.map_err(|_|DB)?;
    if let Some(old) = old {
        let previous: Check = serde_json::from_str(old.get(1)).map_err(|_| DB)?;
        let prior: Option<Recognition> = old
            .get::<_, Option<&str>>(2)
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| DB)?;
        if old.get::<_, i32>(0) != generation || previous != *check || prior != recognition {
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
    // The viewer may observe buffered media during an outage. Keep
    // ordinary reports independent of optional worker telemetry.
    let sending: bool = tx
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM os_control_status c
         CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(c.value->'delivery')='array'
             THEN c.value->'delivery' END) d
         WHERE c.schedule=$1 AND c.generation=$2 AND d->>'state'='sending'
             AND d->'destination'=to_jsonb($3::text) AND d->'connection'=to_jsonb($4::bigint))",
            &[&show, &generation, &check.destination, &check.connection],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    if !sending {
        return Err(StatusCode::CONFLICT);
    }
    if let Some(mark) = recognition {
        let offers = recovery::offers(tx, team, show, generation).await?;
        if !offers.get(&check.destination).is_some_and(|offer| {
            offer.connection == check.connection
                && offer.expected == mark
                && offer.accepts(check.receiver, check.sound)
        }) {
            return Err(StatusCode::CONFLICT);
        }
    }
    let recognized = recognition
        .map(|r| serde_json::to_string(&r))
        .transpose()
        .map_err(|_| DB)?;
    let data = serde_json::to_string(check).map_err(|_| DB)?;
    tx.execute("INSERT INTO os_viewer_checks(schedule,generation,member,request_id,data,recognition) VALUES($1,$2,$3,$4,$5::text::jsonb,$6::text::jsonb)",
        &[&show,&generation,&user,&check.request_id,&data,&recognized]).await.map_err(|_|DB)?;
    audit(
        tx,
        team,
        user,
        "viewer_check",
        show,
        &format!(
            "{} · 第 {} 代 · {} #{} · {}{}",
            check.receiver.label(),
            generation,
            check.destination,
            check.connection,
            check.result(),
            recognition
                .map(|r| format!(" · 接管确认 {}", r.picture.label()))
                .unwrap_or_default()
        ),
    )
    .await
}
