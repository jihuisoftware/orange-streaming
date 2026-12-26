//! A planned move keeps the normal lease and generation boundaries.
//! The idle receiver acknowledges first. Only the current owner may then
//! stop its child, settle usage and release the room and output claims.
use super::{Api, BAD, CONFLICT, DB, Row, Transaction, audit, preflight};
use axum::http::StatusCode;
use orange_program::team::{
    Draft,
    preflight::ModelState,
    transfer::{Options, Receipt, Request, Target},
};
use std::collections::BTreeMap;

const UNAVAILABLE: StatusCode = StatusCode::PRECONDITION_FAILED;
const FROZEN:&str="SELECT s.id,s.team,s.room,s.route,s.node,s.attempts,s.asset_digest,s.default_actor_digest,
    s.scene_digest,s.draft::text AS content,s.preferred_model,
    EXISTS(SELECT 1 FROM os_scenes p WHERE p.team=s.team AND p.digest=s.scene_digest AND p.needs_capture) AS needs_capture,
    (SELECT v.required_voice FROM os_show_voices v WHERE v.id=s.id) AS required_voice,
    s.state='sending' AND s.ends>floor(extract(epoch FROM clock_timestamp()))
        AND s.granted_at IS NOT NULL AND os_publisher_live(s.heartbeat,s.granted_at) AS live,
    origin.name AS source,coalesce(w.transfer_ready,false) AS supported
    FROM os_schedules s LEFT JOIN os_nodes origin ON origin.id=s.node
    LEFT JOIN os_node_workers w ON w.route=s.route AND w.node=s.node AND w.runner=s.runner
    WHERE s.team=$1 AND s.id=$2";

async fn frozen(tx: &Transaction<'_>, team: i64, id: i64, generation: i32, lock: bool) -> Api<Row> {
    let sql = if lock {
        format!("{FROZEN} FOR UPDATE OF s")
    } else {
        FROZEN.to_owned()
    };
    let row = tx
        .query_opt(&sql, &[&team, &id])
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if generation <= 0 || row.get::<_, i32>("attempts") != generation || !row.get::<_, bool>("live")
    {
        return Err(CONFLICT);
    }
    if !row.get::<_, bool>("supported") {
        return Err(UNAVAILABLE);
    }
    Ok(row)
}

async fn eligible(tx: &Transaction<'_>, row: &Row) -> Api<Vec<preflight::Candidate>> {
    let draft: Draft = serde_json::from_str(row.get("content")).map_err(|_| DB)?;
    let requirements = preflight::frozen(row, &draft);
    let owner: i64 = row.get("node");
    let now = super::clock(tx).await?;
    Ok(preflight::candidates(tx, &requirements, now)
        .await
        .map_err(|_| DB)?
        .into_iter()
        .filter(|c| {
            c.transfer_ready
                && c.worker.node != owner
                && c.runner.is_some()
                && c.worker.obstacles.is_empty()
        })
        .collect())
}

pub(crate) async fn options(
    tx: &Transaction<'_>,
    team: i64,
    id: i64,
    generation: i32,
) -> Api<Options> {
    let row = frozen(tx, team, id, generation, false).await?;
    let mut nodes = BTreeMap::new();
    for candidate in eligible(tx, &row).await? {
        let w = candidate.worker;
        let t = nodes.entry(w.node).or_insert_with(|| Target {
            node: w.node,
            name: w.name,
            eligible: 0,
            with_model: 0,
        });
        t.eligible += 1;
        t.with_model += usize::from(w.model == Some(ModelState::Present));
    }
    Ok(Options {
        show: id,
        generation,
        source: row.get("source"),
        targets: nodes.into_values().collect(),
    })
}

async fn receipt(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Receipt> {
    let row = tx
        .query_opt(
            "SELECT receipt::text FROM os_transfer_receipts WHERE team=$1 AND id=$2",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    serde_json::from_str(row.get(0)).map_err(|_| DB)
}

pub(crate) async fn request(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    r: Request,
) -> Api<Receipt> {
    if r.request_id.len() != 32
        || !r.request_id.bytes().all(|b| b.is_ascii_hexdigit())
        || r.target <= 0
    {
        return Err(BAD);
    }
    if let Some(row) = tx
        .query_opt(
            "SELECT id,schedule,generation,target FROM os_node_transfers
        WHERE team=$1 AND creator=$2 AND request_id=$3",
            &[&team, &user, &r.request_id],
        )
        .await
        .map_err(|_| DB)?
    {
        if (row.get(1), row.get(2), row.get(3)) != (r.show, r.generation, r.target) {
            return Err(CONFLICT);
        }
        return receipt(tx, team, row.get(0)).await;
    }
    let row = frozen(tx, team, r.show, r.generation, true).await?;
    if !eligible(tx, &row)
        .await?
        .iter()
        .any(|w| w.worker.node == r.target)
    {
        return Err(UNAVAILABLE);
    }
    tx.execute(
        "UPDATE os_node_transfers SET phase='expired' WHERE schedule=$1 AND generation=$2
        AND phase IN ('waiting','ready') AND requested_at<=clock_timestamp()-interval '15 seconds'",
        &[&r.show, &r.generation],
    )
    .await
    .map_err(|_| DB)?;
    let id = tx
        .query_opt(
            "INSERT INTO os_node_transfers(team,creator,request_id,schedule,generation,target)
        VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING RETURNING id",
            &[
                &team,
                &user,
                &r.request_id,
                &r.show,
                &r.generation,
                &r.target,
            ],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(CONFLICT)?
        .get::<_, i64>(0);
    audit(
        tx,
        team,
        user,
        "transfer_requested",
        r.show,
        &format!("{} → #{}", r.generation, r.target),
    )
    .await?;
    receipt(tx, team, id).await
}

pub(crate) async fn cancel(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    show: i64,
    generation: i32,
    id: i64,
) -> Api<Receipt> {
    let before = receipt(tx, team, id).await?;
    if before.show != show || before.generation != generation {
        return Err(CONFLICT);
    }
    if before.phase == orange_program::team::transfer::Phase::Cancelled {
        return Ok(before);
    }
    if !before.phase.cancellable() {
        return Err(CONFLICT);
    }
    if tx
        .execute(
            "UPDATE os_node_transfers SET phase='cancelled' WHERE team=$1 AND id=$2
        AND phase IN ('waiting','ready') AND requested_at>clock_timestamp()-interval '15 seconds'",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        != 1
    {
        return Err(CONFLICT);
    }
    audit(
        tx,
        team,
        user,
        "transfer_cancelled",
        show,
        &generation.to_string(),
    )
    .await?;
    receipt(tx, team, id).await
}

// Called after this process has renewed its registration and before a new
// claim. No media child or output credential is created while waiting.
pub(crate) async fn acknowledge(
    tx: &Transaction<'_>,
    team: i64,
    route: i64,
    node: i64,
    runner: &str,
) -> Api<bool> {
    let Some(t)=tx.query_opt("SELECT t.id,t.schedule,t.generation,t.phase
        FROM os_node_transfers t JOIN os_schedules s ON s.id=t.schedule AND s.team=t.team
        WHERE t.team=$1 AND s.route=$2 AND t.target=$3 AND (t.receiver IS NULL OR t.receiver=$4)
        AND t.phase IN ('waiting','ready','releasing') AND s.state='sending' AND t.generation=s.attempts
        AND t.requested_at>clock_timestamp()-interval '15 seconds' FOR UPDATE OF s SKIP LOCKED",
        &[&team,&route,&node,&runner]).await.map_err(|_|DB)? else{return Ok(false)};
    if t.get::<_, &str>(3) != "waiting" {
        return Ok(true);
    }
    let current = match frozen(tx, team, t.get(1), t.get(2), false).await {
        Ok(row) => row,
        Err(DB) => return Err(DB),
        Err(_) => return Ok(false),
    };
    if !eligible(tx, &current)
        .await?
        .iter()
        .any(|c| c.worker.node == node && c.runner.as_deref() == Some(runner))
    {
        return Ok(false);
    }
    let n = tx
        .execute(
            "UPDATE os_node_transfers SET phase='ready',receiver=$2,ready_at=clock_timestamp()
        WHERE id=$1 AND phase='waiting' AND requested_at>clock_timestamp()-interval '15 seconds'",
            &[&t.get::<_, i64>(0), &runner],
        )
        .await
        .map_err(|_| DB)?;
    Ok(n == 1)
}

// The owner's heartbeat already holds the schedule lock. Recheck the
// administrator, the exact acknowledging process and its present capacity.
// A failed check leaves publication with the original owner.
pub(crate) async fn release_ready(tx: &Transaction<'_>, show: i64, generation: i32) -> Api<bool> {
    let Some(t) = tx
        .query_opt(
            "SELECT id,team,creator,target,receiver,
             coalesce(ready_at>clock_timestamp()-interval '3 seconds',false),
             requested_at<=clock_timestamp()-interval '15 seconds'
             FROM os_node_transfers WHERE schedule=$1 AND generation=$2
             AND (phase='ready' OR (phase='waiting' AND requested_at<=clock_timestamp()-interval '15 seconds'))
             FOR UPDATE",
            &[&show,&generation],
        )
        .await.map_err(|_|DB)? else{return Ok(false)};
    if t.get::<_, bool>(6) {
        tx.execute(
            "UPDATE os_node_transfers SET phase='expired' WHERE id=$1",
            &[&t.get::<_, i64>(0)],
        )
        .await
        .map_err(|_| DB)?;
        return Ok(false);
    }
    let team = t.get::<_, i64>(1);
    let confirmed = t.get::<_, bool>(5)
        && tx
            .query_opt(
                "SELECT id FROM os_members WHERE team=$1
        AND id=$2 AND active AND role='admin' FOR SHARE",
                &[&team, &t.get::<_, i64>(2)],
            )
            .await
            .map_err(|_| DB)?
            .is_some();
    let approved = if confirmed {
        match frozen(tx, team, show, generation, false).await {
            Ok(row) => eligible(tx, &row).await?.iter().any(|c| {
                c.worker.node == t.get::<_, i64>(3)
                    && c.runner.as_deref() == t.get::<_, Option<&str>>(4)
            }),
            Err(DB) => return Err(DB),
            Err(_) => false,
        }
    } else {
        false
    };
    let phase:String=tx.query_one("UPDATE os_node_transfers SET phase=CASE WHEN $2 AND
        ready_at>clock_timestamp()-interval '3 seconds' AND requested_at>clock_timestamp()-interval '15 seconds'
        THEN 'releasing' ELSE 'aborted' END WHERE id=$1 RETURNING phase",
        &[&t.get::<_,i64>(0),&approved]).await.map_err(|_|DB)?.get(0);
    Ok(phase == "releasing")
}
