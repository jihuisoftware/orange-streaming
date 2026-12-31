use crate::store::{Api, audit};
use axum::http::StatusCode;
use deadpool_postgres::Pool;
use orange_program::team::{NodeHardware, NodeRoute};
use tokio_postgres::Transaction;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

#[cfg(windows)]
fn adapters() -> Option<Vec<orange_program::team::Adapter>> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, IDXGIFactory1,
    };
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut result = Vec::new();
    for index in 0.. {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => return Some(result),
            Err(_) => return None,
        };
        let info = unsafe { adapter.GetDesc1() }.ok()?;
        if info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let end = info
            .Description
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.Description.len());
        result.push(orange_program::team::Adapter {
            name: String::from_utf16_lossy(&info.Description[..end]),
            dedicated_mib: (info.DedicatedVideoMemory / 1048576) as u64,
            shared_mib: (info.SharedSystemMemory / 1048576) as u64,
        });
    }
    None
}
#[cfg(not(windows))]
fn adapters() -> Option<Vec<orange_program::team::Adapter>> {
    None
}

pub struct RouteSpec<'a> {
    pub team: i64,
    pub room: i64,
    pub name: &'a str,
    pub actor_digest: Option<&'a str>,
    pub transfer_ready: bool,
    pub scene_protocol: i32,
    pub bound_scene: Option<&'a str>,
    pub fingerprint: &'a str,
    pub targets: &'a [String],
    pub canvases: std::collections::BTreeSet<orange_program::canvas::Canvas>,
}
pub async fn register(pool: &Pool, spec: RouteSpec<'_>, runner: &str) -> Result<(i64, i64)> {
    let RouteSpec {
        team,
        room,
        name: route_name,
        actor_digest,
        transfer_ready,
        scene_protocol,
        bound_scene,
        fingerprint,
        targets,
        canvases,
    } = spec;
    let name = std::env::var("ORANGE_NODE_ID")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .map_err(|_| "set ORANGE_NODE_ID to a stable identifier for this host")?
        .to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 80
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return Err(
            "invalid node identifier; use 1-80 ASCII letters, digits, dots, hyphens or underscores"
                .into(),
        );
    }
    let slots = std::env::var("ORANGE_NODE_SLOTS")
        .ok()
        .map(|v| v.parse::<i32>())
        .transpose()?;
    if slots.is_some_and(|v| !(1..=128).contains(&v)) {
        return Err("ORANGE_NODE_SLOTS must be 1-128".into());
    }
    let hardware = serde_json::to_string(&NodeHardware {
        voices: None,
        arch: std::env::consts::ARCH.to_owned(),
        cpu_threads: std::thread::available_parallelism().ok().map(usize::from),
        adapters: adapters(),
    })?;
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    tx.query_one("SELECT id FROM os_teams WHERE id=$1 FOR UPDATE", &[&team])
        .await?;
    let row = tx
        .query_one(
            "INSERT INTO os_nodes(name,slots,hardware) VALUES($1,$2,$3::text::jsonb)
         ON CONFLICT(name) DO UPDATE SET hardware=EXCLUDED.hardware RETURNING id,slots",
            &[&name, &slots, &hardware],
        )
        .await?;
    let node: i64 = row.get(0);
    if row.get::<_, Option<i32>>(1) != slots {
        let live: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM os_node_workers WHERE node=$1
             AND seen_at>=floor(extract(epoch from clock_timestamp()))-15)",
                &[&node],
            )
            .await?
            .get(0);
        if live {
            return Err("node slot limit conflicts with another live worker on this host".into());
        }
        tx.execute("UPDATE os_nodes SET slots=$2 WHERE id=$1", &[&node, &slots])
            .await?;
    }
    tx.execute(
        "INSERT INTO os_team_nodes(team,node) VALUES($1,$2) ON CONFLICT DO NOTHING",
        &[&team, &node],
    )
    .await?;
    let route: i64 = tx
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,actor_digest,canvases,needs_source,seen_at)
            VALUES($1,$2,$3,$4,$5,$6,$7::text::jsonb,($6::text IS NULL),floor(extract(epoch from clock_timestamp()))::bigint)
            ON CONFLICT(team,room,fingerprint) DO UPDATE SET seen_at=EXCLUDED.seen_at,actor_digest=EXCLUDED.actor_digest,canvases=EXCLUDED.canvases,needs_source=EXCLUDED.needs_source RETURNING id",
            &[&team, &room, &route_name, &fingerprint, &targets,&actor_digest,&serde_json::to_string(&canvases)?],
        )
        .await?
        .get(0);
    tx.execute("INSERT INTO os_node_routes(team,room,route,node) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
        &[&team,&room,&route,&node]).await?;
    tx.execute(
        "UPDATE os_schedules SET default_actor_digest=$2 WHERE route=$1 AND asset_digest IS NULL
        AND default_actor_digest IS NULL AND scene_digest IS NULL AND state='queued'",
        &[&route, &actor_digest],
    )
    .await?;
    let now: i64 = tx
        .query_one(
            "SELECT floor(extract(epoch from clock_timestamp()))::bigint",
            &[],
        )
        .await?
        .get(0);
    tx.execute(
        "DELETE FROM os_node_workers WHERE route=$1 AND node=$2 AND seen_at<$3::bigint-86400",
        &[&route, &node, &now],
    )
    .await?;
    pulse(
        &tx,
        route,
        node,
        runner,
        now,
        Capabilities {
            transfer_ready,
            scene_protocol,
            bound_scene,
            actor_digest,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((route, node))
}

pub struct Capabilities<'a> {
    pub transfer_ready: bool,
    pub scene_protocol: i32,
    pub bound_scene: Option<&'a str>,
    pub actor_digest: Option<&'a str>,
}

pub async fn pulse(
    tx: &Transaction<'_>,
    route: i64,
    node: i64,
    runner: &str,
    now: i64,
    capabilities: Capabilities<'_>,
) -> Result<()> {
    let Capabilities {
        transfer_ready,
        scene_protocol,
        bound_scene,
        actor_digest,
    } = capabilities;
    if tx
        .execute(
            "UPDATE os_node_workers SET seen_at=$4 WHERE route=$1 AND node=$2 AND runner=$3",
            &[&route, &node, &runner, &now],
        )
        .await?
        == 0
    {
        #[cfg(windows)]
        let voices = orange_voice::installed()
            .ok()
            .map(|v| serde_json::to_string(&v))
            .transpose()?;
        #[cfg(not(windows))]
        let voices: Option<String> = None;
        tx.execute("INSERT INTO os_node_workers(route,node,runner,seen_at,voices,scene_protocol,bound_scene,actor_digest,transfer_ready) VALUES($1,$2,$3,$4,$5::text::jsonb,$6,$7,$8,$9)",
            &[&route,&node,&runner,&now,&voices,&scene_protocol,&bound_scene,&actor_digest,&transfer_ready]).await?;
    }
    Ok(())
}

pub async fn available(
    tx: &Transaction<'_>,
    team: i64,
    node: i64,
    show: i64,
    runner: &str,
) -> Result<bool> {
    // The team lock orders drain vs. claim. This separate row lock orders two teams
    // competing for the last slot on the same physical host.
    let policy = tx
        .query_one(
            "SELECT n.slots,t.draining FROM os_nodes n
        JOIN os_team_nodes t ON n.id=t.node WHERE t.team=$1 AND n.id=$2 FOR UPDATE OF n",
            &[&team, &node],
        )
        .await?;
    if policy.get::<_, bool>(1) {
        return Ok(false);
    }
    if policy.get::<_, Option<i32>>(0).is_none() {
        return Ok(true);
    }
    // Read committed takes a new snapshot after the row lock has been acquired.
    Ok(tx
        .query_one(
            "SELECT os_node_slot_available($1,$2,$3)",
            &[&node, &show, &runner],
        )
        .await?
        .get(0))
}

pub async fn list(tx: &Transaction<'_>, team: i64, room: i64) -> Api<Vec<NodeRoute>> {
    let rows = tx
        .query(
            "SELECT n.id,n.name,r.route,t.revision,t.draining,n.slots,n.hardware::text,
        ARRAY(SELECT runner FROM os_node_workers w WHERE w.route=r.route AND w.node=n.id
            AND seen_at>=floor(extract(epoch from clock_timestamp()))-15 ORDER BY runner),
        (SELECT max(seen_at) FROM os_node_workers w WHERE w.route=r.route AND w.node=n.id),
        (SELECT id FROM os_schedules s WHERE s.team=r.team AND s.route=r.route AND s.node=n.id
            AND s.state IN ('starting','sending','stopping') ORDER BY s.starts DESC LIMIT 1),
        cap.slot_available,
        (SELECT CASE WHEN count(w.voices)>0 THEN coalesce(jsonb_agg(DISTINCT v) FILTER(WHERE v IS NOT NULL),'[]') END
           FROM os_node_workers w LEFT JOIN LATERAL jsonb_array_elements(w.voices) v ON true
           WHERE w.route=r.route AND w.node=n.id AND w.seen_at>=floor(extract(epoch from clock_timestamp()))-15)::text,
        ARRAY(SELECT DISTINCT w.bound_scene FROM os_capture_workers w WHERE w.route=r.route AND w.node=n.id ORDER BY w.bound_scene)
        FROM os_node_routes r JOIN os_nodes n ON n.id=r.node
        JOIN os_node_capacity cap ON cap.id=n.id
        JOIN os_team_nodes t ON t.team=r.team AND t.node=r.node
        WHERE r.team=$1 AND r.room=$2 ORDER BY r.route,n.name",
            &[&team, &room],
        )
        .await
        .map_err(|_| DB)?;
    rows.into_iter()
        .map(|r| {
            let mut hardware: NodeHardware = serde_json::from_str(r.get(6)).map_err(|_| DB)?;
            hardware.voices = r
                .get::<_, Option<&str>>(11)
                .map(serde_json::from_str)
                .transpose()
                .map_err(|_| DB)?;
            Ok(NodeRoute {
                node: r.get(0),
                name: r.get(1),
                route: r.get(2),
                revision: r.get(3),
                draining: r.get(4),
                slots: r.get(5),
                hardware,
                workers: r.get(7),
                last_seen: r.get::<_, Option<i64>>(8).unwrap_or_default(),
                active_show: r.get(9),
                slot_available: r.get(10),
                bound_scenes: r.get(12),
            })
        })
        .collect()
}

pub(crate) async fn policy(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    node: i64,
    revision: i64,
) -> Api<bool> {
    let row = tx
        .query_opt(
            "SELECT t.revision,t.draining FROM os_team_nodes t
        WHERE t.team=$1 AND t.node=$2 AND EXISTS(SELECT 1 FROM os_node_routes r
        WHERE r.team=t.team AND r.node=t.node AND r.room=$3) FOR SHARE OF t",
            &[&team, &node, &room],
        )
        .await
        .map_err(|e| {
            if e.code() == Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE) {
                StatusCode::CONFLICT
            } else {
                DB
            }
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    if row.get::<_, i64>(0) != revision {
        return Err(StatusCode::CONFLICT);
    }
    Ok(row.get(1))
}

pub async fn drain(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    room: i64,
    node: i64,
    revision: i64,
    drain: bool,
) -> Api<()> {
    if policy(tx, team, room, node, revision).await? != drain {
        tx.execute(
            "UPDATE os_team_nodes SET draining=$3, revision=revision+1 WHERE team=$1 AND node=$2",
            &[&team, &node, &drain],
        )
        .await
        .map_err(|_| DB)?;
        audit(
            tx,
            team,
            user,
            if drain {
                "node_draining"
            } else {
                "node_resumed"
            },
            node,
            "",
        )
        .await?;
    }
    Ok(())
}
