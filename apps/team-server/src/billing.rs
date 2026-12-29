use crate::store::{Api, audit};
use axum::http::StatusCode;
use orange_program::usage::{Detail, Line, Policy, Report, Sample};
use tokio_postgres::{Row, Transaction};

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

pub(crate) fn valid_month(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && &b[..4] >= b"1970".as_slice()
        && b[5..].iter().all(u8::is_ascii_digit)
        && (1..=12).contains(&s[5..].parse::<u8>().unwrap_or(0))
}
async fn policy(tx: &Transaction<'_>, team: i64) -> Api<(Policy, i64)> {
    let r = tx
        .query_one(
            "SELECT usage_policy::text,usage_revision FROM os_teams WHERE id=$1",
            &[&team],
        )
        .await
        .map_err(|_| DB)?;
    Ok((serde_json::from_str(r.get(0)).map_err(|_| DB)?, r.get(1)))
}
pub async fn set_policy(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    revision: i64,
    p: &Policy,
) -> Api<()> {
    if !p.valid() {
        return Err(BAD);
    }
    let value = serde_json::to_string(p).map_err(|_| BAD)?;
    let changed=tx.execute("UPDATE os_teams SET usage_policy=$3::text::jsonb,usage_revision=usage_revision+1 WHERE id=$1 AND usage_revision=$2",&[&team,&revision,&value]).await.map_err(|_|DB)?;
    if changed != 1 {
        return Err(StatusCode::CONFLICT);
    }
    audit(tx, team, user, "usage_policy_updated", team, &value).await
}
/// Mirror the UTC month and integer ceiling of os_bill_lines. This is an
/// estimate. Only reserve() takes the booking's actual rate snapshot.
pub(super) async fn estimate(
    tx: &Transaction<'_>,
    team: i64,
    start: i64,
    seconds: i64,
    outputs: usize,
) -> Api<orange_program::team::preflight::Estimate> {
    let (p, _) = policy(tx, team).await?;
    if !p.valid() || !(1..=16).contains(&outputs) {
        return Err(DB);
    }
    let month = chrono::DateTime::from_timestamp(start, 0)
        .ok_or(BAD)?
        .format("%Y-%m")
        .to_string();
    let committed_fen=tx.query_one("SELECT coalesce(sum(cost_fen+reserved_fen),0)::bigint FROM os_bill_lines WHERE team=$1 AND month=$2",
        &[&team,&month]).await.map_err(|_|DB)?.get(0);
    let rate = p.programme_fen_hour + p.output_fen_hour * outputs as i64;
    let additional_fen = (rate * seconds + 3599) / 3600 + p.model_fen_call * p.calls_per_show;
    Ok(orange_program::team::preflight::Estimate {
        month,
        committed_fen,
        additional_fen,
        budget_fen: p.budget_fen,
        deny_over_budget: p.deny_over_budget,
    })
}

pub async fn reserve(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    outputs: usize,
) -> Api<Option<String>> {
    let (p, _) = policy(tx, team).await?;
    tx.execute("INSERT INTO os_show_rates(schedule,programme_fen_hour,output_fen_hour,model_fen_call,calls_per_show,output_count)
        VALUES($1,$2,$3,$4,$5,$6)",&[&show,&p.programme_fen_hour,&p.output_fen_hour,&p.model_fen_call,&p.calls_per_show,&(outputs as i32)]).await.map_err(|_|DB)?;
    check_budget(tx, team, show, &p).await
}

/// Recheck the new start month against current team limits. The reservation
/// itself still uses the rate snapshot taken at the original booking.
pub(super) async fn moved_budget(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
) -> Api<Option<String>> {
    let (p, _) = policy(tx, team).await?;
    check_budget(tx, team, show, &p).await
}

async fn check_budget(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    p: &Policy,
) -> Api<Option<String>> {
    if p.budget_fen > 0 {
        let committed: i64 = tx
            .query_one(
                "SELECT sum(cost_fen+reserved_fen)::bigint FROM os_bill_lines WHERE team=$1
            AND month=(SELECT month FROM os_bill_lines WHERE show=$2)",
                &[&team, &show],
            )
            .await
            .map_err(|_| DB)?
            .get(0);
        if p.deny_over_budget && committed > p.budget_fen {
            return Err(StatusCode::PAYMENT_REQUIRED);
        }
        if committed >= (p.budget_fen * 8 + 9) / 10 {
            return Ok(Some(format!(
                "本月已用及预留 {} 分，预算 {} 分",
                committed, p.budget_fen
            )));
        }
    }
    Ok(None)
}
pub async fn record(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    s: &Sample,
) -> Result<(), tokio_postgres::Error> {
    let out = serde_json::to_string(&s.outputs).expect("numeric output usage");
    tx.execute(
        include_str!("usage_checkpoint.sql"),
        &[
            &show,
            &generation,
            &s.sequence,
            &s.programme_frames,
            &s.model_calls,
            &out,
            &s.sealed,
            &s.gpu_engine_ms,
            &s.gpu_sample_ms,
        ],
    )
    .await?;
    Ok(())
}
pub(crate) async fn scope(
    tx: &Transaction<'_>,
    team: i64,
    month: &str,
    room: Option<i64>,
) -> Api<()> {
    if !valid_month(month) {
        return Err(BAD);
    }
    if let Some(id) = room
        && tx
            .query_opt(
                "SELECT id FROM os_rooms WHERE team=$1 AND id=$2",
                &[&team, &id],
            )
            .await
            .map_err(|_| DB)?
            .is_none()
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(())
}
fn line(r: Row) -> Line {
    Line {
        rejected: r.get("rejected"),
        gpu_engine_ms: r.get("gpu_engine_ms"),
        gpu_sample_ms: r.get("gpu_sample_ms"),
        room: r.get("room"),
        show: r.get("show"),
        state: r.get("state"),
        coverage: r.get("coverage"),
        programme_ms: r.get("programme_ms"),
        output_ms: r.get("output_ms"),
        media_bytes: r.get("media_bytes"),
        model_calls: r.get("model_calls"),
        retries: r.get("retries"),
        cost_fen: r.get("cost_fen"),
        reserved_fen: r.get("reserved_fen"),
        programme_fen_hour: r.get("programme_fen_hour"),
        output_fen_hour: r.get("output_fen_hour"),
        model_fen_call: r.get("model_fen_call"),
    }
}
pub async fn report(
    tx: &Transaction<'_>,
    team: i64,
    month: String,
    room: Option<i64>,
    after: i64,
    comparison: orange_program::usage::RoomQuery,
) -> Api<Report> {
    scope(tx, team, &month, room).await?;
    if after < 0 {
        return Err(BAD);
    }
    let (policy, revision) = policy(tx, team).await?;
    // A single statement gives the amounts and the page the same snapshot during active playout.
    use orange_program::usage::{ROOMS_PER_PAGE, RoomOrder, RoomPage};
    if room.is_some() && !comparison.is_default() {
        return Err(BAD);
    }
    let order = match comparison.order {
        RoomOrder::Committed => "committed",
        RoomOrder::Programme => "programme",
        RoomOrder::Retries => "retries",
    };
    let rows = tx
        .query(
            include_str!("billing/report.sql"),
            &[
                &team,
                &month,
                &room,
                &after,
                &comparison.offset(),
                &comparison.review_only,
                &order,
                &ROOMS_PER_PAGE,
            ],
        )
        .await
        .map_err(|_| DB)?;
    let sums = &rows[0];
    let by_room = Some(Box::new(RoomPage {
        query: comparison,
        count: sums.get("room_count"),
        flagged: sums.get("flagged"),
        shows: sums.get("show_count"),
        reserved_fen: sums.get("scope_reserved"),
        items: serde_json::from_str(sums.get("room_rows")).map_err(|_| DB)?,
    }));
    let totals = orange_program::usage::Totals {
        rejected: sums.get("scope_rejected"),
        programme_ms: sums.get("scope_programme"),
        output_ms: sums.get("scope_output"),
        model_calls: sums.get("scope_calls"),
        media_bytes: sums.get("scope_bytes"),
        retries: sums.get("scope_retries"),
        gpu_engine_ms: sums.get("scope_gpu"),
        gpu_sample_ms: sums.get("scope_sample"),
    };
    let (spent_fen, committed_fen, scope_fen, unknown) = (
        sums.get("spent"),
        sums.get("committed"),
        sums.get("scope_fen"),
        sums.get("unknown"),
    );
    let more = rows.len() > 100;
    let lines = rows
        .into_iter()
        .take(100)
        .filter(|r| r.get::<_, Option<i64>>("show").is_some())
        .map(line)
        .collect();
    Ok(Report {
        by_room,
        totals,
        month,
        room,
        policy,
        revision,
        spent_fen,
        committed_fen,
        scope_fen,
        unknown,
        lines,
        more,
    })
}
pub async fn detail(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Vec<Detail>> {
    if tx
        .query_opt(
            "SELECT id FROM os_schedules WHERE team=$1 AND id=$2",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .is_none()
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let rows=tx.query("SELECT r.generation,to_char(u.seen AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),u.sequence,
        u.programme_frames,u.model_calls,u.outputs::text,u.sealed,u.gpu_engine_ms,u.gpu_sample_ms,
        r.node,r.usage_rejected,r.usage_issue,
        to_char(to_timestamp(r.began) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS') AS began_utc,
        to_char(to_timestamp(r.ended) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS') AS ended_utc
        FROM os_playout_runs r LEFT JOIN os_usage_generations u USING(schedule,generation)
        WHERE r.schedule=$1 ORDER BY r.generation",&[&id]).await.map_err(|_|DB)?;
    rows.iter()
        .map(|r| {
            Ok(Detail {
                generation: r.get(0),
                node: r.get("node"),
                began_utc: r.get("began_utc"),
                ended_utc: r.get("ended_utc"),
                rejected: r.get("usage_rejected"),
                issue: r.get("usage_issue"),
                seen_utc: r.get(1),
                sample: match r.get::<_, Option<i64>>(2) {
                    Some(sequence) => Some(Sample {
                        sequence,
                        programme_frames: r.get(3),
                        model_calls: r.get(4),
                        outputs: serde_json::from_str(r.get(5)).map_err(|_| DB)?,
                        sealed: r.get(6),
                        gpu_engine_ms: r.get(7),
                        gpu_sample_ms: r.get(8),
                    }),
                    None => None,
                },
            })
        })
        .collect()
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    month: String,
    room: Option<i64>,
}
pub async fn download(
    axum::extract::State(pool): axum::extract::State<deadpool_postgres::Pool>,
    headers: axum::http::HeaderMap,
    axum::Json(query): axum::Json<Export>,
) -> impl axum::response::IntoResponse {
    let result:Api<_>=async{
        let token=headers.get(axum::http::header::AUTHORIZATION).and_then(|h|h.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).ok_or(StatusCode::UNAUTHORIZED)?;
        let mut conn=pool.get().await.map_err(|_|DB)?;
        let tx=conn.transaction().await.map_err(|_|DB)?;
        let (team,_,_)=crate::store::authorize(&tx,token,false).await?;
        scope(&tx,team,&query.month,query.room).await?;
        // COPY cannot bind parameters. The period has a checked digit-only grammar and
        // both IDs are database-authenticated or parsed integers. No free text enters this SQL.
        let room=query.room.map(|r|format!("AND room={r}")).unwrap_or_default();
        let copy=format!("COPY (
            WITH scoped AS MATERIALIZED (SELECT * FROM os_checked_bill_lines WHERE team={team} AND month='{}' {room}),
            lines AS MATERIALIZED (SELECT l.*,s.attempts AS generation_count,r.output_count AS targets_per_generation,
                count(*) OVER () AS show_count FROM scoped l JOIN os_schedules s ON s.id=l.show
                LEFT JOIN os_show_rates r ON r.schedule=l.show)
            SELECT 'show' AS row_kind,team,month,room,show,NULL::integer AS generation,'' AS destination,state,coverage,
                CASE WHEN coverage!='unmetered' THEN programme_ms END AS programme_ms,
                CASE WHEN coverage!='unmetered' THEN output_ms END AS output_ms,
                CASE WHEN coverage!='unmetered' THEN model_calls END AS model_calls,
                CASE WHEN coverage!='unmetered' THEN media_bytes END AS media_bytes,
                CASE WHEN coverage!='unmetered' THEN retries END AS retries,
                programme_fen_hour,output_fen_hour,model_fen_call,CASE WHEN coverage!='unmetered' THEN cost_fen END AS cost_fen,
                gpu_engine_ms,gpu_sample_ms,CASE WHEN gpu_engine_ms IS NULL THEN 'unavailable' ELSE 'sampled_worker_engines' END AS gpu_status,
                rejected AS rejected_checkpoints,NULL::text AS last_checkpoint_issue,NULL::bigint AS node_id,
                NULL::text AS began_utc,NULL::text AS ended_utc,show_count,generation_count,targets_per_generation FROM lines
            UNION ALL SELECT 'generation',l.team,l.month,l.room,l.show,r.generation,'',l.state,
                CASE WHEN u.sealed THEN 'complete' WHEN u.sequence IS NULL THEN 'unmeasured' ELSE 'checkpoint' END,
                u.programme_frames*40,NULL,u.model_calls,NULL,NULL,NULL,NULL,NULL,NULL,u.gpu_engine_ms,u.gpu_sample_ms,
                CASE WHEN u.gpu_engine_ms IS NULL THEN 'unavailable' ELSE 'sampled_worker_engines' END,
                r.usage_rejected,r.usage_issue,r.node,
                to_char(to_timestamp(r.began) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
                to_char(to_timestamp(r.ended) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),NULL,NULL,NULL
                FROM lines l JOIN os_playout_runs r ON r.schedule=l.show LEFT JOIN os_usage_generations u USING(schedule,generation)
            UNION ALL SELECT 'output',l.team,l.month,l.room,l.show,u.generation,'output:'||o.k,l.state,
                CASE WHEN u.sealed THEN 'complete' ELSE 'checkpoint' END,NULL,(o.v->>'frames')::bigint*40,NULL,
                (o.v->>'bytes')::bigint,(o.v->>'retries')::bigint,NULL,NULL,NULL,NULL,NULL,NULL,'not_per_output',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL
                FROM lines l JOIN os_usage_generations u ON u.schedule=l.show CROSS JOIN LATERAL jsonb_each(u.outputs) AS o(k,v)
            ORDER BY room,show,generation NULLS FIRST,row_kind,destination
        ) TO STDOUT WITH (FORMAT CSV,HEADER true)",query.month);
        spool(tx,&copy).await
    }.await;
    csv_response(result)
}
// Spool one database statement snapshot; a slow download holds no transaction or team lock.
pub(crate) async fn spool(
    tx: deadpool_postgres::Transaction<'_>,
    copy: &str,
) -> Api<tokio::fs::File> {
    use futures_util::TryStreamExt;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    let stream = tx.copy_out(copy).await.map_err(|_| DB)?;
    futures_util::pin_mut!(stream);
    let mut f = tokio::fs::File::from_std(tempfile::tempfile().map_err(|_| DB)?);
    f.write_all(&[0xef, 0xbb, 0xbf]).await.map_err(|_| DB)?;
    while let Some(chunk) = stream.try_next().await.map_err(|_| DB)? {
        f.write_all(&chunk).await.map_err(|_| DB)?;
    }
    tx.commit().await.map_err(|_| DB)?;
    f.flush().await.map_err(|_| DB)?;
    f.rewind().await.map_err(|_| DB)?;
    Ok(f)
}
pub(crate) fn csv_response(result: Api<tokio::fs::File>) -> axum::response::Response {
    use axum::response::IntoResponse;
    match result {
        Ok(f) => (
            [
                (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (axum::http::header::CACHE_CONTROL, "no-store"),
            ],
            axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(f)),
        )
            .into_response(),
        Err(status) => status.into_response(),
    }
}
