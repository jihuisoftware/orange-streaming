//! Track observed output quality under the same publisher fence as the
//! resource sampler. No readings here can change usage, quotas or fees.
use crate::store::Api;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
};
use orange_program::{
    output_minutes::{Report, Summary},
    team::Run,
};
use tokio_postgres::Transaction;

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
pub(crate) async fn record(
    tx: &Transaction<'_>,
    schedule: i64,
    generation: i32,
    report: Option<&Report>,
) -> Result<(), tokio_postgres::Error> {
    let Some(report) = report else { return Ok(()) };
    let rows = report
        .previous
        .iter()
        .chain(std::iter::once(&report.current))
        .collect::<Vec<_>>();
    let payload = serde_json::json!(rows).to_string();
    tx.execute(
        include_str!("output_checkpoint.sql"),
        &[&schedule, &generation, &payload],
    )
    .await?;
    Ok(())
}

pub(crate) async fn summaries(
    tx: &Transaction<'_>,
    team: i64,
    id: i64,
    attempts: &mut [Run],
) -> Api<()> {
    use futures_util::TryStreamExt;
    use orange_program::output_minutes::{Minute, video::Timeline};
    let slots: std::collections::HashMap<_, _> = attempts
        .iter()
        .enumerate()
        .map(|(i, r)| (r.generation, i))
        .collect();
    let generations: Vec<_> = slots.keys().copied().collect();
    if generations.is_empty() {
        return Ok(());
    }
    // One ordered stream, bounded to the selected attempts. Holding the
    // entire archive in the response would exceed the desktop body limit.
    let params: [&(dyn tokio_postgres::types::ToSql + Sync); 3] = [&team, &id, &generations];
    let rows = tx
        .query_raw(
            "SELECT m.generation,m.minute,m.duration_ms,m.closed,m.lanes::text
        FROM os_output_minutes m JOIN os_schedules s ON s.id=m.schedule
        WHERE s.team=$1 AND s.id=$2 AND m.generation=ANY($3)
        ORDER BY m.generation,m.minute",
            params,
        )
        .await
        .map_err(|_| DB)?;
    futures_util::pin_mut!(rows);
    let mut timeline = Timeline::default();
    while let Some(row) = rows.try_next().await.map_err(|_| DB)? {
        let generation: i32 = row.get(0);
        let index = *slots.get(&generation).ok_or(DB)?;
        let m = Minute {
            minute: row.get::<_, i64>(1) as u64,
            duration_ms: row.get::<_, i32>(2) as u64,
            closed: row.get(3),
            lanes: serde_json::from_str(row.get(4)).map_err(|_| DB)?,
        };
        attempts[index]
            .output_quality
            .get_or_insert_with(Summary::default)
            .append(generation as u64, &m, &mut timeline);
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Export {
    show: i64,
}

pub(crate) async fn download(
    State(pool): State<deadpool_postgres::Pool>,
    headers: HeaderMap,
    Json(export): Json<Export>,
) -> axum::response::Response {
    let result:Api<_>=async{
        let token=headers.get(header::AUTHORIZATION).and_then(|h|h.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).ok_or(StatusCode::UNAUTHORIZED)?;
        let mut conn=pool.get().await.map_err(|_|DB)?;
        let tx=conn.transaction().await.map_err(|_|DB)?;
        let (team,_,_)=crate::store::authorize(&tx,token,false).await?;
        let id=export.show;
        crate::schedule::one(&tx,team,id).await?;
        // COPY interpolates only typed integers. No host, label, runner,
        // script, observation, destination identifier or URL is selected.
        let extra=if crate::graphics_requested(&headers){
            ", m.stats#>>'{graphics,samples}' AS gpu_samples,
               m.stats#>>'{graphics,nonlocal_samples}' AS gpu_nonlocal_samples,
               m.stats#>>'{graphics,over_budget_samples}' AS gpu_over_budget_samples,
               m.stats#>>'{graphics,peak_local_bytes}' AS gpu_peak_local_bytes,
               m.stats#>>'{graphics,peak_nonlocal_bytes}' AS gpu_peak_nonlocal_bytes"
        }else{""};
        let sql=format!("COPY (
            WITH output AS (SELECT * FROM os_output_minutes WHERE schedule={id}),
            resource AS (SELECT * FROM os_process_minutes WHERE schedule={id}),
            samples AS (
              SELECT schedule,generation,minute,duration_ms,closed,lanes,stats
              FROM output FULL JOIN resource USING(schedule,generation,minute)
            )
            SELECT s.room,s.id AS schedule,x.generation,x.node,x.began AS started_unix,
                m.minute,m.duration_ms,m.closed,d.ordinal AS destination,
                d.lane->>'frames' AS video_frames,d.lane->>'bytes' AS media_bytes,
                d.lane->>'target_fps' AS target_fps,d.lane->>'first_video_ms' AS first_video_ms,
                d.lane->>'last_video_ms' AS last_video_ms,d.lane->>'max_video_gap_ms' AS max_video_gap_ms,
                d.lane->>'retries' AS retries,d.lane->>'skipped_frames' AS skipped_frames,
                d.lane->>'lagged_packets' AS lagged_packets,d.lane->>'queue_reads' AS queue_reads,
                CASE WHEN (d.lane->>'queue_reads')::bigint>0 THEN d.lane->>'queue_peak' END AS queue_peak,
                round((d.lane->>'queue_sum')::numeric/nullif((d.lane->>'queue_reads')::bigint,0),3) AS queue_mean,
                CASE WHEN (d.lane->>'queue_reads')::bigint>0 THEN d.lane->>'max_age_ms' END AS max_age_ms,
                m.stats->>'measured_ms' AS measured_ms,m.stats->>'cpu_us' AS cpu_us,
                m.stats->>'rss_bytes' AS rss_bytes,m.stats->>'peak_rss_bytes' AS peak_rss_bytes,
                m.stats->>'dedicated_bytes' AS dedicated_bytes,m.stats->>'peak_dedicated_bytes' AS peak_dedicated_bytes,
                m.stats->>'samples' AS process_samples,m.stats->>'missing' AS process_missing,
                m.stats->>'longest_gap_ms' AS longest_gap_ms,
                cardinality(r.targets) AS configured,count(*) OVER () AS csv_rows{extra}
            FROM os_schedules s JOIN os_playout_runs x ON x.schedule=s.id
            JOIN os_routes r ON r.id=s.route AND r.team=s.team AND r.room=s.room
            LEFT JOIN samples m ON m.schedule=x.schedule AND m.generation=x.generation
            LEFT JOIN LATERAL jsonb_array_elements(m.lanes) WITH ORDINALITY AS d(lane,ordinal) ON true
            WHERE s.id={id} AND s.team={team} ORDER BY x.generation,m.minute,d.ordinal
        ) TO STDOUT WITH (FORMAT CSV,HEADER true)");
        crate::billing::spool(tx,&sql).await
    }.await;
    crate::billing::csv_response(result)
}
