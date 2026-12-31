//! Trusted playout host. The HTTP service can restart independently of this process.
mod binding;
pub(crate) mod leases;
mod models;
mod source;
mod usage;
mod withdrawals;
use crate::{nodes::Capabilities, schedule::dispatch};
use deadpool_postgres::Pool;
use orange_program::{canvas::Canvas, team::Draft};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, error::Error, io::Write, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::watch,
    time::timeout,
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    team: i64,
    room: i64,
    name: String,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    preflight_models: Vec<String>,
    destinations: Vec<Target>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    #[serde(default)]
    ca_file: Option<std::path::PathBuf>,
    #[serde(default)]
    platform: orange_program::output::Platform,
    id: String,
    server: String,
    key_env: String,
    #[serde(default)]
    canvas: Canvas,
}
pub(super) struct Output {
    short_lease: bool,
    local: Option<binding::Local>,
    actor_digest: Option<String>,
    scene_protocol: i32,
    profile: Profile,
    destinations: Vec<Value>,
    hashes: Vec<String>,
    fingerprint: String,
}
impl Output {
    fn load(file: &str) -> Result<Self> {
        let profile: Profile = serde_json::from_slice(&std::fs::read(file)?)
            .map_err(|_| "invalid playout profile JSON")?;
        if profile.team < 1
            || profile.room < 1
            || profile.name.trim().is_empty()
            || profile.name.chars().count() > 80
            || !matches!(
                profile.actor.as_str(),
                "" | "orange-duck" | "copper-fox" | "seed-san" | "studio-fox"
            )
            || !(1..=16).contains(&profile.destinations.len())
        {
            return Err("invalid team, room, profile name, actor or destination count".into());
        }
        if !models::valid(&profile.preflight_models) {
            return Err(
                "preflight_models must contain at most 32 distinct local model tags".into(),
            );
        }
        let mut destinations = vec![];
        let mut hashes = vec![];
        let mut ids = HashSet::new();
        for d in &profile.destinations {
            if d.id.is_empty()
                || d.id.len() > 64
                || !d
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || !ids.insert(&d.id)
                || !d.key_env.starts_with("ORANGE_OUTPUT_")
                || !d
                    .key_env
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b == b'_' || b.is_ascii_digit())
            {
                return Err("invalid output ID or ORANGE_OUTPUT_ environment variable name".into());
            }
            let key = std::env::var(&d.key_env).map_err(|_| "missing output credential")?;
            let url = orange_program::output::server_url(&d.server, &key)?;
            let mut h = Sha256::new();
            h.update(url.as_str());
            h.update([0]);
            h.update(&key);
            hashes.push(format!("{:x}", h.finalize()));
            let mut destination =
                json!({"id":d.id,"server":url.as_str(),"stream_key":key,"canvas":d.canvas});
            if let Some(ca) = &d.ca_file {
                let parent = std::path::Path::new(file)
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."));
                let anchor =
                    orange_credentials::rtmps::TrustAnchor::import(&url, &parent.join(ca))?;
                destination["trust_anchor"] = json!(anchor);
            }
            // Preserve immutable fingerprints of routes created before named profiles.
            if d.platform != orange_program::output::Platform::Custom {
                destination["platform"] = json!(d.platform);
            }
            destinations.push(destination);
        }
        hashes.sort();
        if hashes.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("duplicate output endpoint".into());
        }
        let immutable = json!([profile.name, profile.actor, destinations]);
        let fingerprint = format!("{:x}", Sha256::digest(serde_json::to_vec(&immutable)?));
        Ok(Self {
            actor_digest: if profile.actor.is_empty() {
                None
            } else {
                Some(
                    orange_avatar::Asset::Builtin {
                        id: profile.actor.clone(),
                    }
                    .content_digest()?
                    .to_owned(),
                )
            },
            scene_protocol: 0,
            short_lease: false,
            local: None,
            profile,
            destinations,
            hashes,
            fingerprint,
        })
    }
}
struct Job {
    transfer_ready: bool,
    actor_digest: Option<String>,
    bound_scene: Option<String>,
    scene_protocol: i32,
    scene: Option<String>,
    backup: Option<String>,
    character_name: String,
    node: i64,
    runner: String,
    asset_digest: Option<String>,
    generation: i32,
    id: i64,
    draft: Draft,
}
async fn claim(
    pool: &Pool,
    out: &Output,
    route: i64,
    node: i64,
    runner: &str,
) -> Result<Option<Job>> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let team = out.profile.team;
    let room = out.profile.room;
    let cap: i32 = tx
        .query_one(
            "SELECT parallel_limit FROM os_teams WHERE id=$1 FOR UPDATE",
            &[&team],
        )
        .await?
        .get(0);
    let now: i64 = tx
        .query_one(
            "SELECT floor(extract(epoch from clock_timestamp()))::bigint",
            &[],
        )
        .await?
        .get(0);
    tx.execute(
        "UPDATE os_routes SET seen_at=$2 WHERE id=$1",
        &[&route, &now],
    )
    .await?;
    tx.execute(
        "UPDATE os_schedules SET state=CASE WHEN attempts>0 THEN 'interrupted' ELSE 'missed' END WHERE team=$1 AND state='queued' AND ends<=$2",
        &[&team, &now],
    )
    .await?;
    let grant = out.local.as_ref().map(|p| p.digest.as_str());
    crate::nodes::pulse(
        &tx,
        route,
        node,
        runner,
        now,
        Capabilities {
            transfer_ready: out.short_lease,
            scene_protocol: out.scene_protocol,
            bound_scene: grant,
            actor_digest: out.actor_digest.as_deref(),
        },
    )
    .await?;
    leases::reap(&tx, team, now).await?;
    if out.short_lease
        && crate::schedule::transfer::acknowledge(&tx, team, route, node, runner)
            .await
            .map_err(|_| "transfer acknowledgement failed")?
    {
        tx.commit().await?;
        return Ok(None);
    }
    let row = tx
        .query_opt(
            "SELECT id,draft::text,asset_digest,(SELECT a.name FROM os_assets a
            WHERE a.team=s.team AND a.digest=s.asset_digest),s.scene_digest,s.backup_digest,
            s.team,s.room,s.route,s.starts,s.ends,s.attempts,s.preferred_model,s.default_actor_digest,
            EXISTS(SELECT 1 FROM os_scenes p WHERE p.team=s.team AND p.digest=s.scene_digest AND p.needs_capture) AS needs_capture,
            (SELECT v.required_voice FROM os_show_voices v WHERE v.id=s.id) AS required_voice
            FROM os_schedules s WHERE route=$1 AND state='queued'
        AND (s.scene_digest IS NULL OR $6::integer>=1)
        AND (NOT EXISTS(SELECT 1 FROM os_scenes p WHERE p.team=s.team AND p.digest=s.scene_digest AND p.needs_capture)
          OR ($6::integer>=2 AND (s.scene_digest IS NOT DISTINCT FROM $7::text OR
             NOT EXISTS(SELECT 1 FROM os_capture_workers w WHERE w.route=$1 AND w.bound_scene=s.scene_digest
                 AND w.slot_available IS DISTINCT FROM false AND (s.attempts>0 OR
                     NOT EXISTS(SELECT 1 FROM os_show_voices v WHERE v.id=s.id AND v.required_voice IS NOT NULL
                       AND NOT coalesce(w.voices @> jsonb_build_array(jsonb_build_object('id',v.required_voice)),false)))))))
        AND (s.asset_digest IS NOT NULL OR s.default_actor_digest IS NULL OR s.default_actor_digest=$5 OR (s.scene_digest IS NOT NULL AND s.attempts>0))
        AND NOT EXISTS(SELECT 1 FROM os_show_voices v WHERE v.id=s.id AND v.required_voice IS NOT NULL AND (s.scene_digest IS NULL OR s.attempts=0)
          AND NOT EXISTS(SELECT 1 FROM os_node_workers w WHERE w.route=$1 AND w.node=$3 AND w.runner=$4
             AND w.voices @> jsonb_build_array(jsonb_build_object('id',v.required_voice))))
        AND NOT EXISTS(SELECT 1 FROM os_node_transfers t WHERE t.schedule=s.id AND t.generation=s.attempts
            AND t.phase='released' AND t.released_at>clock_timestamp()-interval '3 seconds'
            AND (t.target<>$3 OR t.receiver IS DISTINCT FROM $4))
        AND starts<=$2 AND ends>$2 ORDER BY starts,id LIMIT 1 FOR UPDATE",
            &[&route, &now,&node,&runner,&out.actor_digest,&out.scene_protocol,&grant],
        )
        .await?;
    // A transfer is already counted until the source stops. Preserve its
    // team seat during the short queued priority window as well.
    if let Some(row) = row
        && tx
            .query_one(
                "SELECT os_team_slot_available($1,$2,$3,$4,$5)",
                &[&team, &row.get::<_, i64>(0), &node, &runner, &cap],
            )
            .await?
            .get::<_, bool>(0)
        && crate::nodes::available(&tx, team, node, row.get(0), runner).await?
    {
        let id: i64 = row.get(0);
        let draft = serde_json::from_str(row.get::<_, &str>(1))?;
        let decision = match dispatch::decide(&tx, &row, &draft, node, runner, now).await? {
            dispatch::Decision::Wait => {
                // Commit the pulse, but leave the show and all output claims untouched.
                tx.commit().await?;
                return Ok(None);
            }
            dispatch::Decision::Claim(choice) => choice.map(dispatch::code),
        };
        let asset_digest = row.get(2);
        let character_name = row
            .get::<_, Option<String>>(3)
            .unwrap_or_else(|| out.profile.actor.clone());
        let mut keys = out.hashes.clone();
        keys.push(format!("room-{room}"));
        let inserted = tx
            .execute(
                "INSERT INTO os_live_outputs(target,schedule)
            SELECT key,$2 FROM unnest($1::text[]) AS key ORDER BY key ON CONFLICT DO NOTHING",
                &[&keys, &id],
            )
            .await?;
        if inserted != keys.len() as u64 {
            tx.rollback().await?;
            return Ok(None);
        }
        let generation=tx.query_one(
            "UPDATE os_schedules SET state='starting',heartbeat=$2,attempts=attempts+1,runner=$3,node=$4,granted_at=CASE WHEN $5 THEN clock_timestamp() END WHERE id=$1 RETURNING attempts",
            &[&id,&now,&runner,&node,&out.short_lease]).await?.get(0);
        tx.execute(
            "INSERT INTO os_playout_runs(schedule,generation,runner,began,node,usage_rejected,model_dispatch) VALUES($1,$2,$3,$4,$5,0,$6)",
            &[&id, &generation, &runner, &now,&node,&decision],
        )
        .await?;
        if generation > 1 {
            // Freeze identifiers and local-only classification in the claim
            // transaction, including lanes that never connect.
            let mut targets = Vec::new();
            for (d, endpoint) in out.profile.destinations.iter().zip(&out.destinations) {
                let url = reqwest::Url::parse(
                    endpoint["server"].as_str().ok_or("missing output server")?,
                )?;
                let local =
                    orange_program::output::is_loopback(url.host_str().ok_or("missing host")?);
                targets.push(json!({"destination":d.id,"canvas":d.canvas,"loopback":local}));
            }
            tx.execute(
                "INSERT INTO os_recovery_targets(schedule,generation,destination,canvas,loopback)
                SELECT $1,$2,destination,canvas,loopback FROM jsonb_to_recordset($3::text::jsonb)
                    AS t(destination text,canvas text,loopback boolean)",
                &[&id, &generation, &json!(targets).to_string()],
            )
            .await?;
        }
        tx.commit().await?;
        return Ok(Some(Job {
            actor_digest: out.actor_digest.clone(),
            bound_scene: grant.map(str::to_owned),
            transfer_ready: out.short_lease,
            scene_protocol: out.scene_protocol,
            scene: row.get(4),
            backup: row.get(5),
            character_name,
            node,
            runner: runner.to_owned(),
            asset_digest,
            id,
            draft,
            generation,
        }));
    }
    tx.commit().await?;
    Ok(None)
}
// The row update both grants the next lease and orders it against a concurrent stop.
enum Grant {
    Continue(Option<Value>),
    Transfer,
    Stop,
    Lost,
}
async fn heartbeat(pool: &Pool, job: &Job, route: i64, media: &Media) -> Result<Grant> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let now: i64 = tx
        .query_one(
            "SELECT floor(extract(epoch from clock_timestamp()))::bigint",
            &[],
        )
        .await?
        .get(0);
    let changed = tx
        .execute(
            "UPDATE os_schedules SET heartbeat=$2,sent=sent OR $3,
        granted_at=CASE WHEN granted_at IS NOT NULL THEN clock_timestamp() END,
        state=CASE WHEN $3 THEN 'sending' ELSE state END
        WHERE id=$1 AND attempts=$4 AND route=$5 AND node=$6 AND runner=$7 AND state IN ('starting','sending')
        AND ends>$2 AND heartbeat >= $2::bigint-15 AND os_publisher_live(heartbeat,granted_at)",
            &[&job.id, &now, &media.sent,&job.generation,&route,&job.node,&job.runner],
        )
        .await?;
    let grant = if changed == 1 {
        tx.execute(
            "UPDATE os_routes SET seen_at=$2 WHERE id=$1",
            &[&route, &now],
        )
        .await?;
        crate::nodes::pulse(
            &tx,
            route,
            job.node,
            &job.runner,
            now,
            Capabilities {
                transfer_ready: job.transfer_ready,
                scene_protocol: job.scene_protocol,
                bound_scene: job.bound_scene.as_deref(),
                actor_digest: job.actor_digest.as_deref(),
            },
        )
        .await?;
        media.usage.persist(&tx, job.id, job.generation).await?;
        crate::control::record_resources(&tx, job.id, job.generation, &media.status).await?;
        crate::quality::record(&tx, job.id, job.generation, media.quality.as_ref()).await?;
        if media.sent
            && job.transfer_ready
            && crate::schedule::transfer::release_ready(&tx, job.id, job.generation)
                .await
                .map_err(|_| "transfer validation failed")?
        {
            Grant::Transfer
        } else if media.sent {
            Grant::Continue(
                crate::control::next(&tx, job.id, job.generation, &media.status, media.ack).await?,
            )
        } else {
            Grant::Continue(None)
        }
    } else {
        let requested: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM os_schedules
            WHERE id=$1 AND attempts=$2 AND (state='stopping' OR ends<=$3))",
                &[&job.id, &job.generation, &now],
            )
            .await?
            .get(0);
        if requested { Grant::Stop } else { Grant::Lost }
    };
    tx.commit().await?;
    Ok(grant)
}
async fn finish(pool: &Pool, job: &Job, state: &str, media: &Media) -> Result<()> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let changed=tx.execute(
        "UPDATE os_schedules SET state=CASE WHEN $2='asset_unavailable' THEN 'failed' WHEN $2='ended' AND NOT sent AND state='stopping' THEN 'cancelled'
          WHEN $2='ended' AND NOT sent THEN 'failed'
          WHEN $2 IN ('interrupted','transferred') AND state!='stopping' AND ends>floor(extract(epoch from clock_timestamp())) THEN 'queued'
          WHEN $2='transferred' THEN 'ended'
          ELSE $2 END,granted_at=NULL WHERE id=$1 AND attempts=$3 AND node=$4 AND runner=$5 AND state IN ('starting','sending','stopping')
          AND os_publisher_live(heartbeat,granted_at)",
        &[&job.id, &state,&job.generation,&job.node,&job.runner],
    )
    .await?;
    if changed == 1 {
        crate::control::answers::observe(&tx, job.id, job.generation, &media.status).await?;
        crate::control::close(&tx, job.id, job.generation, media.ack).await?;
        tx.execute(
            "DELETE FROM os_previews WHERE schedule=$1 AND generation=$2",
            &[&job.id, &job.generation],
        )
        .await?;
        media.usage.persist(&tx, job.id, job.generation).await?;
        crate::control::record_resources(&tx, job.id, job.generation, &media.status).await?;
        crate::quality::record(&tx, job.id, job.generation, media.quality.as_ref()).await?;
        tx.execute("DELETE FROM os_live_outputs WHERE schedule=$1", &[&job.id])
            .await?;
        tx.execute("UPDATE os_node_transfers t SET
            phase=CASE WHEN $3='transferred' AND t.phase='releasing' AND s.state='queued' THEN 'released' ELSE 'aborted' END,
            released_at=CASE WHEN $3='transferred' AND t.phase='releasing' AND s.state='queued' THEN clock_timestamp() END
            FROM os_schedules s WHERE t.schedule=$1 AND t.generation=$2 AND s.id=t.schedule
            AND t.phase IN ('waiting','ready','releasing')",&[&job.id,&job.generation,&state]).await?;
        tx.execute("UPDATE os_playout_runs SET closed_at=clock_timestamp(),ended=floor(extract(epoch from clock_timestamp()))::bigint,reason=$3
            WHERE schedule=$1 AND generation=$2",&[&job.id,&job.generation,&state]).await?;
    }
    tx.commit().await?;
    Ok(())
}
#[derive(Clone, Default)]
struct Media {
    quality: Option<orange_program::output_minutes::Report>,
    status: Value,
    ack: Option<(i64, bool)>,
    usage: usage::Feed,
    sent: bool,
    failed: bool,
}
async fn play(
    pool: &Pool,
    out: &Output,
    route: i64,
    job: &Job,
    drain: &watch::Receiver<bool>,
) -> Result<(&'static str, Media)> {
    let stage = source::prepare(pool, out, job);
    tokio::pin!(stage);
    let source = loop {
        tokio::select! {
            built=&mut stage=>match built{
                Ok(source)=>break source,
                Err(_)=>return Ok(("asset_unavailable",Media::default())),
            },
            _=tokio::time::sleep(Duration::from_secs(2))=>{
                if *drain.borrow(){return Ok(("interrupted",Media::default()))}
                match timeout(Duration::from_secs(3),heartbeat(pool,job,route,&Media::default())).await??{
                    Grant::Continue(_)=>{},
                    Grant::Stop | Grant::Transfer=>return Ok(("ended",Media::default())),
                    Grant::Lost=>return Ok(("interrupted",Media::default())),
                }
            }
        }
    };
    if let Some(mode) = source.mode {
        let updated=pool.get().await?.execute("UPDATE os_playout_runs SET scene_output=$3 WHERE schedule=$1 AND generation=$2 AND ended IS NULL",
            &[&job.id,&job.generation,&mode]).await?;
        if updated != 1 {
            return Ok(("interrupted", Media::default()));
        }
    }
    let mut cmd = source.worker()?;
    cmd.arg("--supervised");
    if source.config["captures"].is_object() {
        cmd.arg("--node-capture");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = child.stdin.take().ok_or("missing worker input")?;
    let stdout = child.stdout.take().ok_or("missing worker output")?;
    let (events, observed) = watch::channel(Media::default());
    let (pictures, latest) = watch::channel(crate::preview::Pictures::new());
    let (demand, requests) = watch::channel(None);
    let mut preview_task = tokio::task::JoinSet::new();
    preview_task.spawn(crate::preview::relay(
        pool.clone(),
        job.id,
        job.generation,
        latest,
        demand,
    ));
    let expected = out
        .profile
        .destinations
        .iter()
        .map(|d| d.id.clone())
        .collect::<Vec<_>>();
    let generation = job.generation as u64;
    let reader = tokio::spawn(async move {
        let mut live_video = orange_program::output_minutes::video::Live::default();
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(mut value) = serde_json::from_str::<Value>(&line) {
                if let Some(raw) = value
                    .as_object_mut()
                    .and_then(|v| v.remove("supervised_preview"))
                {
                    if let Ok(frame) = serde_json::from_value::<crate::preview::Capture>(raw)
                        && frame.jpeg.len() <= 65536
                    {
                        pictures.send_modify(|p| {
                            p.insert(frame.canvas, std::sync::Arc::new(frame));
                        });
                    }
                    continue;
                }
                events.send_modify(|state| {
                    if let Some(status) = value.get("operator_status") {
                        state.status = status.clone();
                        if let Some(raw) = value.get("output_quality")
                            && let Ok(report) = serde_json::from_value::<
                                orange_program::output_minutes::Report,
                            >(raw.clone())
                            && report.valid_after(&expected, state.quality.as_ref())
                        {
                            state.quality = Some(report);
                        }
                        if let Some(map) = state.status.as_object_mut() {
                            // A new worker under an older supervisor must never invite
                            // a cue that supervisor cannot decode or acknowledge.
                            map.remove("retry_output_version");
                            if map.remove("worker_retry_version") == Some(json!(1)) {
                                map.insert("retry_output_version".into(), json!(1));
                            }
                            map.remove("output_quality");
                            map.remove("video_progress");
                            if let Some(report) = &state.quality {
                                map.insert(
                                    "video_progress".into(),
                                    json!(live_video.update(generation, report)),
                                );
                                let mut live = report.clone();
                                live.previous = None;
                                map.insert("output_quality".into(), json!(live));
                            }
                        }
                    }
                    if let Some(ack) = value.get("operator_ack")
                        && let (Some(id), Some(accepted)) =
                            (ack["id"].as_i64(), ack["accepted"].as_bool())
                    {
                        state.ack = Some((id, accepted));
                    }
                    state.sent |= value["state"] == "sending";
                    state.failed |= value["source"] == "failed";
                    if let Some(raw) = value.get("usage") {
                        state.usage.receive(raw, &expected);
                    }
                });
            }
        }
    });
    let mut config = source.config.clone();
    config["destinations"] = json!(out.destinations);
    // Reconfirm the grant immediately before handing any destination credential to the worker.
    let initial_until = leases::deadline()?;
    match timeout(
        Duration::from_secs(3),
        heartbeat(pool, job, route, &Media::default()),
    )
    .await??
    {
        Grant::Continue(_) => {}
        Grant::Stop | Grant::Transfer => return Ok(("ended", Media::default())),
        Grant::Lost => return Ok(("interrupted", Media::default())),
    }
    let mut initial = json!({"config":config,"lease_until_ms":initial_until});
    // A swapped-in incompatible worker must reject the new launch envelope.
    if out.short_lease {
        initial["lease_protocol"] = json!(1);
    }
    let payload = format!("{initial}\n");
    if payload.len() > 256 * 1024 {
        return Ok(("failed", Media::default()));
    }
    input.write_all(payload.as_bytes()).await?;
    let outcome = loop {
        if *drain.borrow() {
            break "interrupted";
        }
        let status = observed.borrow().clone();
        if status.failed {
            break "failed";
        }
        if let Some(exit) = child.try_wait()? {
            break if status.sent || exit.code() == Some(75) {
                "interrupted"
            } else {
                "failed"
            };
        }
        let deadline = leases::deadline()?;
        let pulse = timeout(Duration::from_secs(3), heartbeat(pool, job, route, &status)).await;
        let cue = match pulse {
            Ok(Ok(Grant::Stop)) => break "ended",
            Ok(Ok(Grant::Transfer)) => break "transferred",
            Ok(Ok(Grant::Continue(cue))) => cue,
            _ => break "interrupted",
        };
        let watch = withdrawals::Watch::new(&status.status, cue.as_ref());
        let mut renew = json!({"lease_until_ms":deadline});
        if let Some((at, canvases)) = &*requests.borrow()
            && at.elapsed() < Duration::from_secs(2)
        {
            renew["preview_canvases"] = json!(canvases);
        }
        input.write_all(format!("{renew}\n").as_bytes()).await?;
        if let Some(mut cue) = cue {
            cue["valid_until_ms"] = deadline.into();
            input.write_all(format!("{cue}\n").as_bytes()).await?;
        }
        watch
            .until_next_heartbeat(pool, job, &mut input, deadline)
            .await?;
    };
    let _ = input.write_all(b"{\"command\":\"shutdown\"}\n").await;
    match timeout(Duration::from_secs(3), child.wait()).await {
        Ok(exit) => {
            exit?;
        }
        Err(_) => child.kill().await?,
    }
    let _ = timeout(Duration::from_secs(2), reader).await;
    Ok((outcome, observed.borrow().clone()))
}
pub(super) async fn prepare(file: &str, digest: Option<&str>) -> Result<Output> {
    let mut out = Output::load(file)?;
    (out.scene_protocol, out.short_lease) = source::protocol().await;
    if let Some(key) = digest {
        binding::validate_request(&out, key)?;
    }
    Ok(out)
}
pub(super) async fn run(pool: &Pool, mut out: Output, digest: Option<&str>) -> Result<()> {
    if let Some(key) = digest {
        out.local = Some(binding::authorize(pool, &out, key).await?);
    }
    run_profile(pool, out).await
}
async fn run_profile(pool: &Pool, out: Output) -> Result<()> {
    let runner = format!(
        "{}-{}-{:08x}",
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "playout".into()),
        std::process::id(),
        rand::random::<u32>()
    );
    let (route, node) = crate::nodes::register(
        pool,
        crate::nodes::RouteSpec {
            team: out.profile.team,
            room: out.profile.room,
            name: &out.profile.name,
            actor_digest: out.actor_digest.as_deref(),
            transfer_ready: out.short_lease,
            scene_protocol: out.scene_protocol,
            bound_scene: out.local.as_ref().map(|g| g.digest.as_str()),
            fingerprint: &out.fingerprint,
            targets: &out.hashes,
            canvases: out.profile.destinations.iter().map(|d| d.canvas).collect(),
        },
        &runner,
    )
    .await?;
    println!(
        "{}",
        json!({"route":route,"room":out.profile.room,"runner":runner,"node":node})
    );
    std::io::stdout().flush()?;
    let (stop, mut drain) = watch::channel(false);
    if !out.profile.preflight_models.is_empty() {
        tokio::spawn(models::monitor(
            pool.clone(),
            route,
            node,
            runner.clone(),
            out.profile.preflight_models.clone(),
            drain.clone(),
        ));
    }
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        stop.send_replace(true);
    });
    loop {
        if *drain.borrow() {
            break;
        }
        match claim(pool, &out, route, node, &runner).await {
            Ok(Some(job)) => match play(pool, &out, route, &job, &drain).await {
                Ok((outcome, media)) => {
                    if finish(pool, &job, outcome, &media).await.is_err() {
                        eprintln!("could not record final playout state");
                    }
                }
                Err(_) => eprintln!("worker exited without confirmation; waiting for lease expiry"),
            },
            Ok(None) => {}
            Err(_) => {
                eprintln!("playout database unavailable");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        tokio::select! {_=drain.changed()=>break,_=tokio::time::sleep(Duration::from_millis(500))=>{}}
    }
    // Do not leave an apparently available grant until the stale threshold
    // on an orderly stop. A dead process is still covered by the heartbeat.
    if out.local.is_some() {
        let _=timeout(Duration::from_secs(2),async{
            let db=pool.get().await.ok()?;
            db.execute("UPDATE os_node_workers SET bound_scene=NULL WHERE route=$1 AND node=$2 AND runner=$3",&[&route,&node,&runner]).await.ok()
        }).await;
    }
    Ok(())
}
