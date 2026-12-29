pub(crate) mod dispatch;
pub(crate) mod maintenance;
pub(crate) mod preflight;
pub(crate) mod retime;
use orange_program::team::SchedulePage;
pub(crate) mod series;
pub(crate) mod transfer;
pub(crate) mod versions;
use crate::store::{Api, audit, read_room};
use axum::http::StatusCode;
use orange_program::team::{Booking, Calendar, Route, Show};
use tokio_postgres::{Row, Transaction};

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
pub async fn runs(tx: &Transaction<'_>, team: i64, id: i64) -> Api<orange_program::team::Reply> {
    one(tx, team, id).await?;
    let rows=tx.query("SELECT x.generation,x.runner,x.began,x.ended,x.reason,n.name,
          floor(extract(epoch FROM x.lost_at-x.last_grant_at)*1000)::bigint,
          floor(extract(epoch FROM x.first_sent_at-prior.lost_at)*1000)::bigint,x.model_dispatch
        FROM os_playout_runs x
        LEFT JOIN os_playout_runs prior ON prior.schedule=x.schedule AND prior.generation=x.generation-1
        LEFT JOIN os_nodes n ON n.id=x.node
        JOIN os_schedules s ON s.id=x.schedule WHERE s.team=$1 AND s.id=$2 ORDER BY x.generation DESC LIMIT 100",&[&team,&id]).await.map_err(|_|DB)?;
    let mut recoveries = crate::viewing::recovery::summaries(tx, team, id, None).await?;
    let mut attempts: Vec<_> = rows
        .iter()
        .map(|r| orange_program::team::Run {
            recovery: recoveries.remove(&r.get::<_, i32>(0)),
            transfers: Vec::new(),
            model_dispatch: dispatch::receipt(r.get(8)),
            output_quality: None,
            resources: Vec::new(),
            scene_changes: Vec::new(),
            generation: r.get(0),
            runner: r.get(1),
            began: r.get(2),
            ended: r.get(3),
            reason: r.get(4),
            node_name: r.get(5),
            lease_wait_ms: r.get::<_, Option<i64>>(6).filter(|n| *n >= 0),
            restart_ms: r.get::<_, Option<i64>>(7).filter(|n| *n >= 0),
        })
        .collect();
    for row in tx.query("SELECT generation,receipt::text FROM os_transfer_receipts WHERE team=$1 AND schedule=$2 ORDER BY id DESC LIMIT 100",&[&team,&id]).await.map_err(|_|DB)?{
        if let Some(run)=attempts.iter_mut().find(|run| run.generation==row.get::<_,i32>(0)){
            run.transfers.push(serde_json::from_str(row.get(1)).map_err(|_|DB)?);
        }
    }
    let changes=tx.query("SELECT generation,revision,receipt,output,sample_48k,elapsed_ms FROM os_scene_changes WHERE schedule=$1 ORDER BY generation DESC,revision DESC LIMIT 200",&[&id]).await.map_err(|_|DB)?;
    for row in changes {
        if let Some(run) = attempts
            .iter_mut()
            .find(|run| run.generation == row.get::<_, i32>(0))
        {
            run.scene_changes.push(orange_program::team::SceneChange {
                revision: row.get(1),
                receipt: row.get(2),
                output: row.get(3),
                sample_48k: row.get(4),
                elapsed_ms: row.get(5),
            });
        }
    }
    let minutes = tx
        .query(
            "SELECT p.generation,p.stats::text FROM os_process_minutes p
        JOIN os_schedules s ON s.id=p.schedule WHERE s.team=$1 AND s.id=$2
        ORDER BY p.generation DESC,p.minute DESC LIMIT 1440",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?;
    for row in minutes.into_iter().rev() {
        if let Some(run) = attempts
            .iter_mut()
            .find(|r| r.generation == row.get::<_, i32>(0))
            && let Ok(minute) =
                serde_json::from_str::<orange_program::resources::Minute>(row.get(1))
            && minute.valid()
        {
            run.resources.push(minute);
        }
    }
    crate::quality::summaries(tx, team, id, &mut attempts).await?;
    Ok(orange_program::team::Reply::Runs {
        id,
        attempts,
        observations: crate::viewing::history(tx, team, id).await?,
    })
}
const SELECT_SHOW:&str="SELECT id,room,route,revision,draft->>'title',starts,ends,
    to_char(to_timestamp(starts) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
    to_char(to_timestamp(ends) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
    CASE WHEN state='queued' AND attempts>0 AND ends<=floor(extract(epoch from clock_timestamp())) THEN 'interrupted'
         WHEN state='queued' AND ends<=floor(extract(epoch from clock_timestamp())) THEN 'missed'
         WHEN state IN ('starting','sending','stopping') AND NOT os_publisher_live(heartbeat,granted_at) THEN 'unreachable'
         ELSE state END, attempts,sent,runner,asset_digest,(SELECT v.required_voice FROM os_show_voices v
           WHERE v.id=os_schedules.id),scene_digest,backup_digest,
           (SELECT x.scene_output FROM os_playout_runs x WHERE x.schedule=os_schedules.id AND x.generation=os_schedules.attempts),
           EXISTS(SELECT 1 FROM os_scenes p WHERE p.team=os_schedules.team AND p.digest=os_schedules.scene_digest AND p.host IS NOT NULL),
           preferred_model,(SELECT x.model_dispatch FROM os_playout_runs x WHERE x.schedule=os_schedules.id AND x.generation=os_schedules.attempts),
           CASE WHEN preferred_model IS NOT NULL AND state IN ('starting','sending') THEN
             os_model_state(route,node,runner,preferred_model,floor(extract(epoch FROM clock_timestamp()))::bigint) END,
           (SELECT h.receipt::text FROM os_transfer_receipts h WHERE h.team=os_schedules.team AND h.schedule=os_schedules.id ORDER BY h.id DESC LIMIT 1)
           ,time_revision,request_id FROM os_schedules";
fn show(row: Row) -> Api<Show> {
    Ok(Show {
        time_revision: Some(row.get(23)),
        series_number: series::member(row.get(24)).map(|(_, number)| number),
        transfer: row
            .get::<_, Option<&str>>(22)
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| DB)?,

        scene_host: row.get(18),
        preferred_model: row.get(19),
        model_dispatch: dispatch::receipt(row.get(20)),
        model_state: preflight::model_state(row.get(21)),
        scene_digest: row.get(15),
        backup_digest: row.get(16),
        scene_output: row.get(17),
        required_voice: row.get(14),
        asset_digest: row.get(13),
        budget_warning: None,
        runner: row.get(12),
        id: row.get(0),
        room: row.get(1),
        route: row.get(2),
        revision: row.get(3),
        title: row.get::<_, Option<String>>(4).unwrap_or_default(),
        starts: row.get(5),
        ends: row.get(6),
        starts_utc: row.get(7),
        ends_utc: row.get(8),
        state: row.get(9),
        attempts: row.get(10),
        sent: row.get(11),
    })
}
pub(crate) async fn one(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Show> {
    let query = format!("{SELECT_SHOW} WHERE team=$1 AND id=$2");
    tx.query_opt(&query, &[&team, &id])
        .await
        .map_err(|_| DB)?
        .map(show)
        .transpose()?
        .ok_or(StatusCode::NOT_FOUND)
}
pub async fn calendar(tx: &Transaction<'_>, team: i64, room: i64) -> Api<Calendar> {
    browse(tx, team, room, SchedulePage::Home).await
}

pub async fn browse(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    page: SchedulePage,
) -> Api<Calendar> {
    let row=tx.query_opt("SELECT t.parallel_limit FROM os_rooms r JOIN os_teams t ON t.id=r.team WHERE r.team=$1 AND r.id=$2",&[&team,&room]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    let routes = tx
        .query(
            "SELECT id,name,seen_at>=floor(extract(epoch from clock_timestamp()))-15,actor_digest,canvases::text,
        EXISTS(SELECT 1 FROM os_node_workers w WHERE w.route=os_routes.id AND w.scene_protocol>=1 AND w.seen_at>=floor(extract(epoch FROM clock_timestamp()))-15),needs_source
        FROM os_routes WHERE team=$1 AND room=$2 ORDER BY id DESC",
            &[&team, &room],
        )
        .await
        .map_err(|_| DB)?
        .iter()
        .map(|r| Ok(Route {
            scene_ready:r.get(5),needs_source:r.get(6),
            canvases:serde_json::from_str(r.get(4)).map_err(|_|DB)?,
            id: r.get(0),
            name: r.get(1),
            online: r.get(2),
            actor_digest: r.get(3),
        }))
        .collect::<Api<_>>()?;
    let sql = format!("{SELECT_SHOW} WHERE team=$1 AND room=$2");
    let mut rows=match page{
        SchedulePage::Home=>tx.query(&format!("{sql} ORDER BY
        (state IN ('queued','starting','sending','stopping') AND ends>floor(extract(epoch from clock_timestamp()))) DESC,
        CASE WHEN ends>floor(extract(epoch from clock_timestamp())) THEN starts END ASC, starts DESC,id DESC LIMIT 200"),&[&team,&room]).await,
        SchedulePage::Recent{before}=>{
            if before.is_some_and(|v|v<=0){return Err(BAD);}
            tx.query(&format!("{sql} AND ($3::bigint IS NULL OR id<$3) ORDER BY id DESC LIMIT 51"),&[&team,&room,&before]).await
        }
        SchedulePage::Exact{id}=>tx.query(&format!("{sql} AND id=$3"),&[&team,&room,&id]).await,
        SchedulePage::Series{id}=>{
            let target=tx.query_opt("SELECT creator,request_id FROM os_schedules WHERE team=$1 AND room=$2 AND id=$3",&[&team,&room,&id]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
            let (key,_)=series::member(target.get(1)).ok_or(StatusCode::NOT_FOUND)?;
            let creator:i64=target.get(0);
            tx.query(&format!("{sql} AND creator=$3 AND request_id=ANY($4) ORDER BY request_id"),&[&team,&room,&creator,&series::keys(key)]).await
        }
    }.map_err(|_|DB)?;
    if rows.is_empty()
        && matches!(
            page,
            SchedulePage::Exact { .. } | SchedulePage::Series { .. }
        )
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let more = matches!(page, SchedulePage::Recent { .. }) && rows.len() > 50;
    if more {
        rows.truncate(50);
    }
    let shows = rows.into_iter().map(show).collect::<Api<Vec<_>>>()?;
    Ok(Calendar {
        page: Some(page),
        more,
        room,
        nodes: crate::nodes::list(tx, team, room).await?,
        capacity: row.get(0),
        routes,
        shows,
    })
}
// Count simultaneous bookings, including tickets that started before the requested window.
// Group boundary deltas first so ending a show releases its slot at the same second.
async fn peak(tx: &Transaction<'_>, team: i64, lo: i64, hi: i64, except: Option<i64>) -> Api<i64> {
    let row=tx.query_one("WITH slots AS (
        SELECT GREATEST(starts,$2) AS a,LEAST(ends,$3) AS b FROM os_schedules
        WHERE team=$1 AND id IS DISTINCT FROM $4 AND ends>$2 AND starts<$3 AND state IN ('queued','starting','sending','stopping')),
        points AS (SELECT a AS t,1 AS d FROM slots UNION ALL SELECT b,-1 FROM slots),
        counts AS (SELECT sum(sum(d)) OVER(ORDER BY t) AS n FROM points GROUP BY t)
        SELECT coalesce(max(n),0)::bigint FROM counts",&[&team,&lo,&hi,&except]).await.map_err(|_|DB)?;
    Ok(row.get(0))
}
async fn clock(tx: &Transaction<'_>) -> Api<i64> {
    Ok(tx
        .query_one(
            "SELECT floor(extract(epoch from clock_timestamp()))::bigint",
            &[],
        )
        .await
        .map_err(|_| DB)?
        .get(0))
}
pub async fn capacity(tx: &Transaction<'_>, team: i64, user: i64, limit: i32) -> Api<()> {
    if !(1..=128).contains(&limit) {
        return Err(BAD);
    }
    if peak(tx, team, clock(tx).await?, i64::MAX, None).await? > i64::from(limit) {
        return Err(CONFLICT);
    }
    tx.execute(
        "UPDATE os_teams SET parallel_limit=$2 WHERE id=$1",
        &[&team, &limit],
    )
    .await
    .map_err(|_| DB)?;
    audit(tx, team, user, "capacity_set", team, &limit.to_string()).await
}
pub async fn book(tx: &Transaction<'_>, team: i64, user: i64, b: Booking) -> Api<Show> {
    if !(1..=7 * 86400).contains(&b.duration_secs)
        || b.preferred_model
            .as_deref()
            .is_some_and(|tag| !orange_program::team::preflight::valid_model(tag))
        || b.request_id.len() != 32
        || !b.request_id.bytes().all(|v| v.is_ascii_hexdigit())
    {
        return Err(BAD);
    }
    if let Some(r) = tx
        .query_opt(
            "SELECT id,room,route,revision,requested_start,ends-starts,preferred_model FROM os_schedules
        WHERE team=$1 AND creator=$2 AND request_id=$3",
            &[&team, &user, &b.request_id],
        )
        .await
        .map_err(|_| DB)?
    {
        let saved: [i64; 5] = [r.get(1), r.get(2), r.get(3), r.get(4), r.get(5)];
        if [b.room, b.route, b.revision, b.start, b.duration_secs] != saved
            || r.get::<_,Option<&str>>(6)!=b.preferred_model.as_deref() {
            return Err(CONFLICT);
        }
        return one(tx, team, r.get(0)).await;
    }
    let now = clock(tx).await?;
    let window = orange_program::team::preflight::Request::from(&b);
    let (start, end) = window.window(now).ok_or(BAD)?;
    let source = preflight::source(tx, team, &window, now).await?;
    lock_source(tx, &source, b.preferred_model.is_some()).await?;
    let (id, warning) = reserve_window(tx, team, user, &source, &b, start, end).await?;
    let mut show = one(tx, team, id).await?;
    show.budget_warning = warning;
    Ok(show)
}

async fn lock_source(
    tx: &Transaction<'_>,
    source: &preflight::Source,
    prefer_model: bool,
) -> Api<()> {
    source.admit()?;
    if prefer_model && source.room.asset.is_none() && source.default_digest.is_none() {
        return Err(BAD);
    }
    lock_targets(tx, &source.targets).await
}

async fn lock_targets(tx: &Transaction<'_>, targets: &[String]) -> Api<()> {
    // Only an actual reservation takes destination locks. Re-evaluate
    // conflicts after acquiring every lock, regardless of earlier checks.
    // Series and single bookings can share several destinations across teams.
    // Always acquire those locks in the same order.
    let mut keys: Vec<_> = targets.iter().collect();
    keys.sort_unstable();
    for key in keys {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended($1,52391))",
            &[key],
        )
        .await
        .map_err(|_| DB)?;
    }
    Ok(())
}

async fn reserve_window(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    source: &preflight::Source,
    b: &Booking,
    start: i64,
    end: i64,
) -> Api<(i64, Option<String>)> {
    if !preflight::check_window(tx, team, source, start, end)
        .await?
        .issues
        .is_empty()
    {
        return Err(CONFLICT);
    }
    let scene = source.room.scene.as_ref().map(|s| s.digest.as_str());
    let backup = source.room.backup.as_ref().map(|s| s.digest.as_str());
    let asset = source.room.asset.as_ref().map(|s| s.digest.as_str());
    let default_digest = source.default_digest.as_deref();
    let targets = &source.targets;
    let draft = serde_json::to_string(&source.room.draft).map_err(|_| BAD)?;
    let id=tx.query_one("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,asset_digest,default_actor_digest,scene_digest,backup_digest,preferred_model)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::text::jsonb,$11,$12,$13,$14,$15) RETURNING id",
        &[&team,&b.room,&b.route,&user,&b.request_id,&b.start,&start,&end,&b.revision,&draft,&asset,&default_digest,&scene,&backup,&b.preferred_model]).await.map_err(|_|DB)?.get(0);
    let warning = crate::billing::reserve(tx, team, id, targets.len()).await?;
    audit(tx, team, user, "show_booked", id, &b.revision.to_string()).await?;
    Ok((id, warning))
}
pub async fn stop(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    id: i64,
    expected: Option<i64>,
) -> Api<Show> {
    // A queued cancellation must never turn into a stop of an active show.
    // Legacy clients can still stop live shows and cancel unmodified bookings.
    let state = tx
        .query_opt(
            "SELECT state,attempts,time_revision FROM os_schedules
        WHERE team=$1 AND id=$2 FOR UPDATE",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let queued = state.get::<_, &str>(0) == "queued" && state.get::<_, i32>(1) == 0;
    let revision: i64 = state.get(2);
    if (queued && expected.unwrap_or(0) != revision) || (!queued && expected.is_some()) {
        return Err(CONFLICT);
    }
    let affected = tx
        .execute(
            "UPDATE os_schedules SET state=CASE
        WHEN state='queued' AND attempts>0 THEN 'interrupted'
        WHEN state='queued' AND ends<=floor(extract(epoch from clock_timestamp())) THEN 'missed'
        WHEN state='queued' THEN 'cancelled' ELSE 'stopping' END
        WHERE team=$1 AND id=$2 AND state IN ('queued','starting','sending')",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?;
    if affected > 0 {
        tx.execute("UPDATE os_node_transfers SET phase='aborted' WHERE team=$1 AND schedule=$2 AND phase IN ('waiting','ready','releasing')",&[&team,&id]).await.map_err(|_|DB)?;
        audit(tx, team, user, "show_stop_requested", id, "").await?;
    }
    one(tx, team, id).await
}
