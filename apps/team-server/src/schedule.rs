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
          floor(extract(epoch FROM x.first_sent_at-prior.lost_at)*1000)::bigint
        FROM os_playout_runs x
        LEFT JOIN os_playout_runs prior ON prior.schedule=x.schedule AND prior.generation=x.generation-1
        LEFT JOIN os_nodes n ON n.id=x.node
        JOIN os_schedules s ON s.id=x.schedule WHERE s.team=$1 AND s.id=$2 ORDER BY x.generation DESC LIMIT 100",&[&team,&id]).await.map_err(|_|DB)?;
    let mut attempts: Vec<_> = rows
        .iter()
        .map(|r| orange_program::team::Run {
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
           EXISTS(SELECT 1 FROM os_scenes p WHERE p.team=os_schedules.team AND p.digest=os_schedules.scene_digest AND p.host IS NOT NULL)
           FROM os_schedules";
fn show(row: Row) -> Show {
    Show {
        scene_host: row.get(18),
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
        title: row.get(4),
        starts: row.get(5),
        ends: row.get(6),
        starts_utc: row.get(7),
        ends_utc: row.get(8),
        state: row.get(9),
        attempts: row.get(10),
        sent: row.get(11),
    }
}
pub(crate) async fn one(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Show> {
    let query = format!("{SELECT_SHOW} WHERE team=$1 AND id=$2");
    tx.query_opt(&query, &[&team, &id])
        .await
        .map_err(|_| DB)?
        .map(show)
        .ok_or(StatusCode::NOT_FOUND)
}
pub async fn calendar(tx: &Transaction<'_>, team: i64, room: i64) -> Api<Calendar> {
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
    let sql=format!("{SELECT_SHOW} WHERE team=$1 AND room=$2 ORDER BY
        (state IN ('queued','starting','sending','stopping') AND ends>floor(extract(epoch from clock_timestamp()))) DESC,
        CASE WHEN ends>floor(extract(epoch from clock_timestamp())) THEN starts END ASC, starts DESC,id DESC LIMIT 200");
    let shows = tx
        .query(&sql, &[&team, &room])
        .await
        .map_err(|_| DB)?
        .into_iter()
        .map(show)
        .collect();
    Ok(Calendar {
        room,
        nodes: crate::nodes::list(tx, team, room).await?,
        capacity: row.get(0),
        routes,
        shows,
    })
}
// Count simultaneous bookings, including tickets that started before the requested window.
// Group boundary deltas first so ending a show releases its slot at the same second.
async fn peak(tx: &Transaction<'_>, team: i64, lo: i64, hi: i64) -> Api<i64> {
    let row=tx.query_one("WITH slots AS (
        SELECT GREATEST(starts,$2) AS a,LEAST(ends,$3) AS b FROM os_schedules
        WHERE team=$1 AND ends>$2 AND starts<$3 AND state IN ('queued','starting','sending','stopping')),
        points AS (SELECT a AS t,1 AS d FROM slots UNION ALL SELECT b,-1 FROM slots),
        counts AS (SELECT sum(sum(d)) OVER(ORDER BY t) AS n FROM points GROUP BY t)
        SELECT coalesce(max(n),0)::bigint FROM counts",&[&team,&lo,&hi]).await.map_err(|_|DB)?;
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
    if peak(tx, team, clock(tx).await?, i64::MAX).await? > i64::from(limit) {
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
        || b.request_id.len() != 32
        || !b.request_id.bytes().all(|v| v.is_ascii_hexdigit())
    {
        return Err(BAD);
    }
    if let Some(r) = tx
        .query_opt(
            "SELECT id,room,route,revision,requested_start,ends-starts FROM os_schedules
        WHERE team=$1 AND creator=$2 AND request_id=$3",
            &[&team, &user, &b.request_id],
        )
        .await
        .map_err(|_| DB)?
    {
        let saved: [i64; 5] = [r.get(1), r.get(2), r.get(3), r.get(4), r.get(5)];
        if [b.room, b.route, b.revision, b.start, b.duration_secs] != saved {
            return Err(CONFLICT);
        }
        return one(tx, team, r.get(0)).await;
    }
    let now = clock(tx).await?;
    let start = if b.start == 0 { now } else { b.start };
    if start < now || start > now + 366 * 86400 {
        return Err(BAD);
    }
    let end = start + b.duration_secs;
    let mut room = read_room(tx, team, b.room).await?;
    if room.revision != b.revision {
        return Err(CONFLICT);
    }
    let route = tx
        .query_opt(
            "SELECT targets,actor_digest,needs_source FROM os_routes WHERE team=$1 AND room=$2 AND id=$3",
            &[&team, &b.room, &b.route],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let targets: Vec<String> = route.get(0);
    let scene = room.scene.as_ref().map(|s| s.digest.as_str());
    let backup = room.backup.as_ref().map(|s| s.digest.as_str());
    let mut default_digest: Option<&str> = route.get(1);
    let mut asset = room.asset.as_ref().map(|v| v.digest.as_str());
    if scene.is_none() && asset.is_none() && route.get::<_, bool>(2) {
        return Err(BAD);
    }
    if let Some(selected) = &room.scene {
        if let Some(host) = selected.host.as_deref() {
            if asset.or(default_digest) != Some(host) {
                return Err(BAD);
            }
        } else {
            asset = None;
            default_digest = None;
            // A graphics-only booking must not inherit private scripts, a
            // model or an unrelated host's voice from the room draft.
            room.draft.opening.clear();
            room.draft.rundown = Default::default();
        }
        if selected.needs_capture {
            let voice = asset
                .or(default_digest)
                .and_then(|key| room.draft.rundown.presenters.get(key))
                .map(|p| p.voice.id.as_str())
                .filter(|id| !id.is_empty());
            let granted:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_capture_workers WHERE team=$1 AND room=$2 AND route=$3 AND bound_scene=$4 AND
             ($5::text IS NULL OR voices @> jsonb_build_array(jsonb_build_object('id',$5::text))))",&[&team,&b.room,&b.route,&selected.digest,&voice]).await.map_err(|_|DB)?.get(0);
            if !granted {
                return Err(StatusCode::PRECONDITION_FAILED);
            }
        }
        let supported:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_node_workers w JOIN os_node_routes r ON r.node=w.node AND r.route=w.route
             WHERE w.route=$1 AND w.scene_protocol>=1 AND w.seen_at >= $2::bigint-15)",&[&b.route,&now]).await.map_err(|_|DB)?.get(0);
        if !supported {
            return Err(StatusCode::PRECONDITION_FAILED);
        }
    }
    room.draft.rundown.freeze(asset.or(default_digest));
    room.draft.rundown.validate(true).map_err(|_| BAD)?;
    for key in &targets {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended($1,52391))",
            &[key],
        )
        .await
        .map_err(|_| DB)?;
    }
    let overlap:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_schedules s JOIN os_routes r ON r.id=s.route
        WHERE s.state IN ('queued','starting','sending','stopping') AND s.starts<$2 AND s.ends>$3 AND (s.room=$1 OR r.targets && $4))",&[&b.room,&end,&start,&targets]).await.map_err(|_|DB)?.get(0);
    let limit: i32 = tx
        .query_one("SELECT parallel_limit FROM os_teams WHERE id=$1", &[&team])
        .await
        .map_err(|_| DB)?
        .get(0);
    if overlap || peak(tx, team, start, end).await? >= i64::from(limit) {
        return Err(CONFLICT);
    }
    let draft = serde_json::to_string(&room.draft).map_err(|_| BAD)?;
    let id=tx.query_one("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,asset_digest,default_actor_digest,scene_digest,backup_digest)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::text::jsonb,$11,$12,$13,$14) RETURNING id",
        &[&team,&b.room,&b.route,&user,&b.request_id,&b.start,&start,&end,&b.revision,&draft,&asset,&default_digest,&scene,&backup]).await.map_err(|_|DB)?.get(0);
    let warning = crate::billing::reserve(tx, team, id, targets.len()).await?;
    audit(tx, team, user, "show_booked", id, &b.revision.to_string()).await?;
    let mut show = one(tx, team, id).await?;
    show.budget_warning = warning;
    Ok(show)
}
pub async fn stop(tx: &Transaction<'_>, team: i64, user: i64, id: i64) -> Api<Show> {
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
        audit(tx, team, user, "show_stop_requested", id, "").await?;
    }
    one(tx, team, id).await
}
