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
    pub(super) peak: i64,
}

pub(super) async fn check_window(
    tx: &Transaction<'_>,
    team: i64,
    source: &Source,
    start: i64,
    end: i64,
) -> Api<Window> {
    occupancy(tx, team, source.room.id, &source.targets, start, end, None).await
}

pub(super) async fn occupancy(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    targets: &[String],
    start: i64,
    end: i64,
    except: Option<i64>,
) -> Api<Window> {
    // A shared destination can be occupied in another team. Expose only
    // the conflict flag, never the other team, booking or target identifier.
    let overlap=tx.query_one("SELECT coalesce(bool_or(s.room=$1),false),coalesce(bool_or(r.targets && $4),false)
        FROM os_schedules s JOIN os_routes r ON r.id=s.route
        WHERE s.state IN ('queued','starting','sending','stopping') AND s.id IS DISTINCT FROM $5 AND s.starts<$2 AND s.ends>$3 AND (s.room=$1 OR r.targets && $4)",
        &[&room,&end,&start,&targets,&except]).await.map_err(|_|DB)?;
    let capacity: i32 = tx
        .query_one("SELECT parallel_limit FROM os_teams WHERE id=$1", &[&team])
        .await
        .map_err(|_| DB)?
        .get(0);
    let peak = peak(tx, team, start, end, except).await?;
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

pub(super) struct Requirements<'a> {
    pub team: i64,
    pub room: i64,
    pub route: i64,
    pub scene: Option<&'a str>,
    pub capture: bool,
    pub default_actor: Option<&'a str>,
    pub voice: Option<&'a str>,
    pub speech: bool,
    pub model: Option<&'a str>,
}

pub(super) fn frozen<'a>(show: &'a Row, draft: &orange_program::team::Draft) -> Requirements<'a> {
    frozen_requirements(
        show,
        !draft.opening.trim().is_empty() || !draft.rundown.items.is_empty(),
    )
}

pub(super) fn frozen_requirements(show: &Row, speech: bool) -> Requirements<'_> {
    Requirements {
        team: show.get("team"),
        room: show.get("room"),
        route: show.get("route"),
        scene: show.get("scene_digest"),
        capture: show.get("needs_capture"),
        default_actor: if show.get::<_, Option<&str>>("asset_digest").is_none() {
            show.get("default_actor_digest")
        } else {
            None
        },
        voice: show.get("required_voice"),
        speech,
        model: show.get("preferred_model"),
    }
}

// Internal identity is required for selection but never serialized.
pub(super) struct Candidate {
    pub transfer_ready: bool,
    pub runner: Option<String>,
    pub worker: Worker,
}

impl Candidate {
    pub(super) fn transfer_target(&self, owner: i64) -> bool {
        self.transfer_ready
            && self.worker.node != owner
            && self.runner.is_some()
            && self.worker.obstacles.is_empty()
    }
}

pub(super) fn model_state(code: Option<&str>) -> Option<ModelState> {
    match code? {
        "not_advertised" => Some(ModelState::NotAdvertised),
        "stale" => Some(ModelState::Stale),
        "unavailable" => Some(ModelState::Unavailable),
        "missing" => Some(ModelState::Missing),
        "present" => Some(ModelState::Present),
        _ => None,
    }
}

fn worker(row: &Row, req: &Requirements<'_>) -> Worker {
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
        if req.scene.is_some() && protocol < if req.capture { 2 } else { 1 } {
            obstacles.push(Obstacle::Protocol);
        }
        if req.capture && !row.get::<_, bool>("bound") {
            obstacles.push(Obstacle::Capture);
        }
        if req.default_actor.is_some()
            && req.default_actor != row.get::<_, Option<&str>>("actor_digest")
        {
            obstacles.push(Obstacle::ActorVersion);
        }
        if req.voice.is_some() || req.speech {
            match row.get::<_, Option<bool>>("voice_ok") {
                Some(false) => obstacles.push(Obstacle::Voice),
                None => obstacles.push(Obstacle::VoiceUnknown),
                Some(true) => {}
            }
        }
    }
    let model = if online {
        model_state(row.get("model_state"))
    } else {
        None
    };
    Worker {
        node: row.get("node"),
        name: row.get("name"),
        obstacles,
        model,
    }
}

pub(super) async fn candidates(
    tx: &Transaction<'_>,
    req: &Requirements<'_>,
    now: i64,
) -> Result<Vec<Candidate>, tokio_postgres::Error> {
    let mut result = batch(tx, std::slice::from_ref(req), now).await?;
    Ok(result.pop().unwrap())
}

// Keep every (show, worker) pair separate. In particular, two visits to
// one route can need different frozen voices, captures or model checks.
pub(super) async fn batch(
    tx: &Transaction<'_>,
    requests: &[Requirements<'_>],
    now: i64,
) -> Result<Vec<Vec<Candidate>>, tokio_postgres::Error> {
    let mut groups: Vec<Vec<Candidate>> = (0..requests.len()).map(|_| Vec::new()).collect();
    if requests.is_empty() {
        return Ok(groups);
    }
    let teams: Vec<_> = requests.iter().map(|r| r.team).collect();
    let rooms: Vec<_> = requests.iter().map(|r| r.room).collect();
    let routes: Vec<_> = requests.iter().map(|r| r.route).collect();
    let scenes: Vec<_> = requests.iter().map(|r| r.scene).collect();
    let voices: Vec<_> = requests.iter().map(|r| r.voice).collect();
    let models: Vec<_> = requests.iter().map(|r| r.model).collect();
    let rows=tx.query("SELECT q.idx,n.id AS node,n.name,t.draining,cap.slot_available IS FALSE AS full_node,
        w.runner,w.actor_digest,coalesce(w.transfer_ready,false) AS transfer_ready,w.runner IS NOT NULL AS online,coalesce(w.scene_protocol,0) AS protocol,
        w.bound_scene IS NOT DISTINCT FROM q.scene AS bound,
        CASE WHEN q.voice IS NULL THEN jsonb_array_length(w.voices)>0
            ELSE w.voices @> jsonb_build_array(jsonb_build_object('id',q.voice)) END AS voice_ok,
        EXISTS(SELECT 1 FROM os_schedules a WHERE a.team=r.team AND a.route=r.route AND a.node=r.node
             AND a.runner=w.runner AND a.state IN ('starting','sending','stopping')) AS busy,
        os_model_state(r.route,r.node,w.runner,q.model,$4::bigint) AS model_state
        FROM unnest($1::bigint[],$2::bigint[],$3::bigint[],$5::text[],$6::text[],$7::text[])
             WITH ORDINALITY AS q(team,room,route,scene,voice,model,idx)
        JOIN os_node_routes r ON r.team=q.team AND r.room=q.room AND r.route=q.route
        JOIN os_nodes n ON n.id=r.node
        JOIN os_node_capacity cap ON cap.id=r.node
        JOIN os_team_nodes t ON t.team=r.team AND t.node=r.node
        LEFT JOIN os_node_workers w ON w.route=r.route AND w.node=r.node AND w.seen_at>=$4::bigint-15
        ORDER BY q.idx,n.name,w.runner",
        &[&teams,&rooms,&routes,&now,&scenes,&voices,&models]).await?;
    for row in rows {
        let i = (row.get::<_, i64>("idx") - 1) as usize;
        groups[i].push(Candidate {
            transfer_ready: row.get("transfer_ready"),
            runner: row.get("runner"),
            worker: worker(&row, &requests[i]),
        });
    }
    Ok(groups)
}

pub(crate) async fn inspect(tx: &Transaction<'_>, team: i64, request: Request) -> Api<Report> {
    Ok(inspect_source(tx, team, request, clock(tx).await?).await?.0)
}

pub(super) async fn inspect_source(
    tx: &Transaction<'_>,
    team: i64,
    request: Request,
    checked_at: i64,
) -> Api<(Report, Source)> {
    let (starts, ends) = request.window(checked_at).ok_or(BAD)?;
    let source = source(tx, team, &request, checked_at).await?;
    let window = check_window(tx, team, &source, starts, ends).await?;
    let mut issues = source.issues.clone();
    issues.extend(window.issues);
    let outputs = source.targets.len();
    let estimate: Estimate =
        crate::billing::estimate(tx, team, starts, request.duration_secs, outputs).await?;
    if estimate.deny_over_budget && estimate.over() {
        issues.push(Issue::Budget);
    }
    let primary_complete = scene_complete(tx, team, source.room.scene.as_ref()).await?;
    let backup_complete = scene_complete(tx, team, source.room.backup.as_ref()).await?;
    let actor_complete = if let Some(actor) = &source.room.asset {
        Some(tx.query_one("SELECT EXISTS(SELECT 1 FROM os_assets WHERE team=$1 AND digest=$2 AND octet_length(payload)=$3)",
            &[&team,&actor.digest,&actor.bytes]).await.map_err(|_|DB)?.get(0))
    } else {
        None
    };
    let requirements = Requirements {
        team,
        room: request.room,
        route: request.route,
        scene: source
            .room
            .scene
            .as_ref()
            .map(|scene| scene.digest.as_str()),
        capture: source.capture(),
        default_actor: if source.room.asset.is_none() {
            source.default_digest.as_deref()
        } else {
            None
        },
        voice: source.voice(),
        speech: source.actor().is_some()
            && (!source.room.draft.opening.trim().is_empty()
                || !source.room.draft.rundown.items.is_empty()),
        model: source
            .actor()
            .and_then(|_| (!request.model.is_empty()).then_some(request.model.as_str())),
    };
    let workers = candidates(tx, &requirements, checked_at)
        .await
        .map_err(|_| DB)?
        .into_iter()
        .map(|c| c.worker)
        .collect();
    Ok((
        Report {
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
            issues,
        },
        source,
    ))
}

// Reuse the same capability test as admission and transfer. Read here
// after package verification, which can outlast a worker heartbeat.
pub(crate) async fn booked_readiness(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    id: i64,
) -> Api<orange_program::team::package_check::Readiness> {
    let row=tx.query_opt(
        "SELECT s.team,s.room,s.route,s.asset_digest,s.default_actor_digest,s.scene_digest,s.preferred_model,
        v.required_voice,coalesce(p.needs_capture,false) AS needs_capture,
        (btrim(coalesce(s.draft->>'opening',''))<>'' OR coalesce(jsonb_array_length(s.draft #> '{rundown,items}'),0)>0) AS speech
        FROM os_schedules s
        LEFT JOIN os_scenes p ON p.team=s.team AND p.digest=s.scene_digest
        LEFT JOIN os_show_voices v ON v.id=s.id
        WHERE s.team=$1 AND s.room=$2 AND s.id=$3",
        &[&team,&room,&id]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    let req = frozen_requirements(&row, row.get("speech"));
    let checked_at = clock(tx).await?;
    let mut nodes = std::collections::BTreeSet::new();
    let mut ready_workers = 0;
    let mut with_model = req.model.map(|_| 0usize);
    let mut obstacles = Vec::new();
    for candidate in candidates(tx, &req, checked_at).await.map_err(|_| DB)? {
        let w = candidate.worker;
        if w.obstacles.is_empty() {
            ready_workers += 1;
            nodes.insert(w.node);
            if let Some(count) = &mut with_model
                && w.model == Some(ModelState::Present)
            {
                *count += 1;
            }
        }
        for reason in w.obstacles {
            if !obstacles.contains(&reason) {
                obstacles.push(reason);
            }
        }
    }
    Ok(orange_program::team::package_check::Readiness {
        checked_at,
        ready_workers,
        ready_nodes: nodes.len(),
        with_model,
        obstacles,
    })
}
