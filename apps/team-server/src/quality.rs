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
    let generations: Vec<_> = attempts.iter().map(|r| r.generation).collect();
    let rows = tx
        .query(
            "SELECT m.generation,count(DISTINCT m.minute),
        max(m.minute)+1-count(DISTINCT m.minute),
        count(DISTINCT m.minute) FILTER (WHERE NOT m.closed),
        least(sum((lane->>'skipped_frames')::bigint),9223372036854775807)::bigint,
        least(sum((lane->>'lagged_packets')::bigint),9223372036854775807)::bigint,
        least(sum((lane->>'retries')::bigint),9223372036854775807)::bigint,
        max((lane->>'queue_peak')::bigint) FILTER (WHERE (lane->>'queue_reads')::bigint>0),
        max((lane->>'max_age_ms')::bigint) FILTER (WHERE (lane->>'queue_reads')::bigint>0),
        max((lane->>'max_video_gap_ms')::bigint),
        min(((lane->>'frames')::float8-1)*1000/nullif((lane->>'last_video_ms')::bigint-(lane->>'first_video_ms')::bigint,0))
            FILTER (WHERE (lane->>'last_video_ms')::bigint-(lane->>'first_video_ms')::bigint>=5000)
        FROM os_output_minutes m JOIN os_schedules s ON s.id=m.schedule
        CROSS JOIN LATERAL jsonb_array_elements(m.lanes) AS lane
        WHERE s.team=$1 AND s.id=$2 AND m.generation=ANY($3)
        GROUP BY m.generation",
            &[&team, &id, &generations],
        )
        .await
        .map_err(|_| DB)?;
    for row in rows {
        if let Some(run) = attempts
            .iter_mut()
            .find(|r| r.generation == row.get::<_, i32>(0))
        {
            run.output_quality = Some(Summary {
                minutes: row.get(1),
                missing: row.get(2),
                open: row.get(3),
                skipped: row.get(4),
                lagged: row.get(5),
                retries: row.get(6),
                peak: row.get(7),
                oldest_ms: row.get(8),
                max_video_gap_ms: row.get(9),
                min_send_fps: row.get(10),
            });
        }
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
                cardinality(r.targets) AS configured,count(*) OVER () AS csv_rows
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
