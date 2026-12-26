//! A read-only projection of the same frozen source and time-window rules
//! used at admission. Only book() acquires target locks and reserves money.
use super::{Api, BAD, CONFLICT, DB, Row, StatusCode, Transaction, clock, peak, read_room};
use orange_program::team::{
    Room, SceneVersion,
    preflight::{Estimate, Issue, ModelState, Obstacle, Report, Request, Worker},
};

pub(super) struct Source {
    pub room: Room,
    pub targets: Vec<String>,
    pub default_digest: Option<String>,
    pub issues: Vec<Issue>,
}

impl Source {
    fn actor(&self) -> Option<&str> {
        self.room
            .asset
            .as_ref()
            .map(|v| v.digest.as_str())
            .or(self.default_digest.as_deref())
    }
    fn voice(&self) -> Option<&str> {
        self.actor()
            .and_then(|key| self.room.draft.rundown.presenters.get(key))
            .map(|p| p.voice.id.as_str())
            .filter(|id| !id.is_empty())
    }
    fn capture(&self) -> bool {
        self.room.scene.as_ref().is_some_and(|s| s.needs_capture)
    }
    pub fn admit(&self) -> Api<()> {
        match self.issues.first() {
            None => Ok(()),
            Some(Issue::NoCaptureGrant | Issue::NoSceneWorker) => {
                Err(StatusCode::PRECONDITION_FAILED)
            }
            Some(_) => Err(BAD),
        }
    }
}

pub(super) async fn source(tx: &Transaction<'_>, team: i64, b: &Request, now: i64) -> Api<Source> {
    let mut room = read_room(tx, team, b.room).await?;
    if room.revision != b.revision {
        return Err(CONFLICT);
    }
    let row = tx
        .query_opt(
            "SELECT targets,actor_digest,needs_source FROM os_routes
        WHERE team=$1 AND room=$2 AND id=$3",
            &[&team, &b.room, &b.route],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut default_digest: Option<String> = row.get(1);
    let mut issues = Vec::new();
    if let Some(scene) = &room.scene {
        if let Some(host) = &scene.host {
            let actor = room
                .asset
                .as_ref()
                .map(|a| &a.digest)
                .or(default_digest.as_ref());
            if actor != Some(host) {
                issues.push(Issue::ActorMismatch);
            }
        } else {
            // A graphics-only show never inherits private presenter material.
            room.asset = None;
            default_digest = None;
            room.draft.opening.clear();
            room.draft.rundown = Default::default();
        }
    } else if room.asset.is_none() && row.get::<_, bool>(2) {
        issues.push(Issue::MissingSource);
    }
    let key = room
        .asset
        .as_ref()
        .map(|a| a.digest.as_str())
        .or(default_digest.as_deref());
    room.draft.rundown.freeze(key);
    let mut result = Source {
        room,
        targets: row.get(0),
        default_digest,
        issues,
    };
    if let Some(scene) = &result.room.scene {
        if scene.needs_capture {
            let granted:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_capture_workers
                WHERE team=$1 AND room=$2 AND route=$3 AND bound_scene=$4 AND
                ($5::text IS NULL OR voices @> jsonb_build_array(jsonb_build_object('id',$5::text))))",
                &[&team,&b.room,&b.route,&scene.digest,&result.voice()]).await.map_err(|_|DB)?.get(0);
            if !granted {
                result.issues.push(Issue::NoCaptureGrant);
            }
        }
        let supported: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM os_node_workers w JOIN os_node_routes r
            ON r.node=w.node AND r.route=w.route WHERE r.team=$1 AND r.room=$2 AND r.route=$3
            AND w.scene_protocol>=1 AND w.seen_at >= $4::bigint-15)",
                &[&team, &b.room, &b.route, &now],
            )
            .await
            .map_err(|_| DB)?
            .get(0);
        if !supported {
            result.issues.push(Issue::NoSceneWorker);
        }
    }
    if result.room.draft.rundown.validate(true).is_err() {
        result.issues.push(Issue::InvalidRundown);
    }
    Ok(result)
}

pub(super) struct Window {
    pub issues: Vec<Issue>,
    capacity: i32,
    peak: i64,
}

pub(super) async fn check_window(
    tx: &Transaction<'_>,
    team: i64,
    source: &Source,
    start: i64,
    end: i64,
) -> Api<Window> {
    // A shared destination can be occupied in another team. Expose only
    // the conflict flag, never the other team, booking or target identifier.
    let overlap=tx.query_one("SELECT coalesce(bool_or(s.room=$1),false),coalesce(bool_or(r.targets && $4),false)
        FROM os_schedules s JOIN os_routes r ON r.id=s.route
        WHERE s.state IN ('queued','starting','sending','stopping') AND s.starts<$2 AND s.ends>$3 AND (s.room=$1 OR r.targets && $4)",
        &[&source.room.id,&end,&start,&source.targets]).await.map_err(|_|DB)?;
    let capacity: i32 = tx
        .query_one("SELECT parallel_limit FROM os_teams WHERE id=$1", &[&team])
        .await
        .map_err(|_| DB)?
        .get(0);
    let peak = peak(tx, team, start, end).await?;
    let mut issues = Vec::new();
    if overlap.get::<_, bool>(0) {
        issues.push(Issue::RoomConflict);
    }
    if overlap.get::<_, bool>(1) {
        issues.push(Issue::TargetConflict);
    }
    if peak >= i64::from(capacity) {
        issues.push(Issue::Capacity);
    }
    Ok(Window {
        issues,
        capacity,
        peak,
    })
}

async fn scene_complete(
    tx: &Transaction<'_>,
    team: i64,
    scene: Option<&SceneVersion>,
) -> Api<Option<bool>> {
    let Some(scene) = scene else { return Ok(None) };
    // octet_length reads the stored length. Never stream multi-GiB assets
    // under the membership lock. Workers verify the digest during install.
    let v: bool = tx
        .query_one(
            "SELECT coalesce(min(part)=0 AND max(part)::bigint+1=count(*)
        AND sum(octet_length(payload))=$3, false) FROM os_scene_chunks WHERE team=$1 AND digest=$2",
            &[&team, &scene.digest, &scene.bytes],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    Ok(Some(v))
}

fn worker(row: Row, s: &Source, request: &Request) -> Worker {
    let mut obstacles = Vec::new();
    let online: bool = row.get("online");
    if !online {
        obstacles.push(Obstacle::Offline);
    }
    if row.get::<_, bool>("draining") {
        obstacles.push(Obstacle::Draining);
    }
    if row.get::<_, bool>("full_node") {
        obstacles.push(Obstacle::Full);
    }
    if online {
        if row.get::<_, bool>("busy") {
            obstacles.push(Obstacle::Occupied);
        }
        let protocol: i32 = row.get("protocol");
        if s.room.scene.is_some() && protocol < if s.capture() { 2 } else { 1 } {
            obstacles.push(Obstacle::Protocol);
        }
        if s.capture() && !row.get::<_, bool>("bound") {
            obstacles.push(Obstacle::Capture);
        }
        let scheduled_speech = s.actor().is_some()
            && (!s.room.draft.opening.trim().is_empty() || !s.room.draft.rundown.items.is_empty());
        if s.voice().is_some() || scheduled_speech {
            match row.get::<_, Option<bool>>("voice_ok") {
                Some(false) => obstacles.push(Obstacle::Voice),
                None => obstacles.push(Obstacle::VoiceUnknown),
                Some(true) => {}
            }
        }
    }
    let model = (online && !request.model.is_empty() && s.actor().is_some()).then(|| {
        if !row.get::<_, bool>("advertised") {
            ModelState::NotAdvertised
        } else if !row.get::<_, bool>("fresh") {
            ModelState::Stale
        } else {
            match row.get::<_, Option<bool>>("installed") {
                None => ModelState::Unavailable,
                Some(false) => ModelState::Missing,
                Some(true) => ModelState::Present,
            }
        }
    });
    Worker {
        node: row.get("node"),
        name: row.get("name"),
        obstacles,
        model,
    }
}

async fn workers(
    tx: &Transaction<'_>,
    team: i64,
    s: &Source,
    b: &Request,
    now: i64,
) -> Api<Vec<Worker>> {
    let digest = s.room.scene.as_ref().map(|scene| scene.digest.as_str());
    // Keep capability rows separate, even for two supervisors on one node.
    // Combining inventories could create a candidate that does not exist.
    let rows=tx.query("SELECT n.id AS node,n.name,t.draining,cap.slot_available IS FALSE AS full_node,
        w.runner IS NOT NULL AS online,coalesce(w.scene_protocol,0) AS protocol,
        w.bound_scene IS NOT DISTINCT FROM $5::text AS bound,
        CASE WHEN $6::text IS NULL THEN jsonb_array_length(w.voices)>0
            ELSE w.voices @> jsonb_build_array(jsonb_build_object('id',$6::text)) END AS voice_ok,
        EXISTS(SELECT 1 FROM os_schedules a WHERE a.team=r.team AND a.route=r.route AND a.node=r.node
             AND a.runner=w.runner AND a.state IN ('starting','sending','stopping')) AS busy,
        coalesce($7::text=ANY(m.requested),false) AS advertised,coalesce(m.checked_at BETWEEN $4::bigint-90 AND $4,false) AS fresh,
        $7::text=ANY(m.installed) AS installed
        FROM os_node_routes r JOIN os_nodes n ON n.id=r.node
        JOIN os_node_capacity cap ON cap.id=r.node
        JOIN os_team_nodes t ON t.team=r.team AND t.node=r.node
        LEFT JOIN os_node_workers w ON w.route=r.route AND w.node=r.node AND w.seen_at>=$4::bigint-15
        LEFT JOIN os_node_model_checks m ON m.route=w.route AND m.node=w.node AND m.runner=w.runner
        WHERE r.team=$1 AND r.room=$2 AND r.route=$3 ORDER BY n.name,w.runner",
        &[&team,&b.room,&b.route,&now,&digest,&s.voice(),&b.model]).await.map_err(|_|DB)?;
    Ok(rows.into_iter().map(|row| worker(row, s, b)).collect())
}

pub(crate) async fn inspect(tx: &Transaction<'_>, team: i64, request: Request) -> Api<Report> {
    let checked_at = clock(tx).await?;
    let (starts, ends) = request.window(checked_at).ok_or(BAD)?;
    let mut source = source(tx, team, &request, checked_at).await?;
    let window = check_window(tx, team, &source, starts, ends).await?;
    source.issues.extend(window.issues);
    let outputs = source.targets.len();
    let estimate: Estimate =
        crate::billing::estimate(tx, team, starts, request.duration_secs, outputs).await?;
    if estimate.deny_over_budget && estimate.over() {
        source.issues.push(Issue::Budget);
    }
    let primary_complete = scene_complete(tx, team, source.room.scene.as_ref()).await?;
    let backup_complete = scene_complete(tx, team, source.room.backup.as_ref()).await?;
    let actor_complete = if let Some(actor) = &source.room.asset {
        Some(tx.query_one("SELECT EXISTS(SELECT 1 FROM os_assets WHERE team=$1 AND digest=$2 AND octet_length(payload)=$3)",
            &[&team,&actor.digest,&actor.bytes]).await.map_err(|_|DB)?.get(0))
    } else {
        None
    };
    let workers = workers(tx, team, &source, &request, checked_at).await?;
    Ok(Report {
        request,
        checked_at,
        starts,
        ends,
        outputs,
        capacity: window.capacity,
        peak: window.peak,
        estimate,
        workers,
        primary_complete,
        backup_complete,
        actor_complete,
        needs_capture: source.capture(),
        presenter: source.actor().is_some(),
        named_voice: source.voice().is_some(),
        issues: source.issues,
    })
}
