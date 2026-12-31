pub(crate) mod answers;
mod media_fade;
pub(crate) mod multiview;
mod programme;
mod retry;
use crate::store::{Api, audit};
use axum::http::StatusCode;
use orange_program::team::{Console, CueRecord, LiveCue, SceneControl};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_postgres::Transaction;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
fn content(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max
}
async fn remaining(tx: &Transaction<'_>, id: i64) -> Result<i64, tokio_postgres::Error> {
    // Admission reserves one ticket. A claimed ticket is never recycled after an ambiguous crash.
    let row = tx
        .query_one(
            "SELECT coalesce((SELECT calls_per_show FROM os_show_rates WHERE schedule=$1),0)-
            (SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND kind='ask'
             AND state NOT IN ('expired','revoked','cancelled'))",
            &[&id],
        )
        .await?;
    Ok(row.get(0))
}
pub async fn enqueue(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    id: i64,
    generation: i32,
    key: &str,
    cue: &LiveCue,
) -> Api<i64> {
    let kind = match cue {
        LiveCue::RetryOutput { wait } if wait.valid_for(id, generation, &wait.destination) => {
            "retry_output"
        }
        LiveCue::MediaFade { edit } if edit.valid() => "media_fade",
        LiveCue::Gesture { .. } => "gesture",
        LiveCue::Programme { .. } => "programme",
        LiveCue::SwitchScene { .. } => "scene_switch",
        LiveCue::ReturnMedia { edit } if edit.valid_return() => "scene_switch",
        LiveCue::Ask { model, question }
            if content(model, 256) && model.len() <= 256 && content(question, 800) =>
        {
            "ask"
        }
        LiveCue::Speak { text } if content(text, 2000) => "speak",
        LiveCue::Interrupt => "interrupt",
        LiveCue::Review { turn, text }
            if *turn > 0 && text.as_ref().is_none_or(|s| content(s, 2000)) =>
        {
            "review"
        }
        _ => return Err(BAD),
    };
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let snap = tx
        .query_opt(
            "SELECT attempts,state,heartbeat>=floor(extract(epoch from clock_timestamp()))-10 AND os_publisher_live(heartbeat,granted_at)
                AND ends>floor(extract(epoch from clock_timestamp())),
                scene_digest IS NULL OR EXISTS(SELECT 1 FROM os_scenes p JOIN os_playout_runs x ON x.schedule=os_schedules.id
                 AND x.generation=os_schedules.attempts WHERE p.team=os_schedules.team AND p.digest=os_schedules.scene_digest
                 AND p.host IS NOT NULL AND x.scene_output='primary'),
                (SELECT (value->'scene_control')::text FROM os_control_status c WHERE c.schedule=os_schedules.id AND c.generation=os_schedules.attempts),
                scene_digest IS NOT NULL,
                EXISTS(SELECT 1 FROM os_control_status c WHERE c.schedule=os_schedules.id AND c.generation=os_schedules.attempts
                    AND c.value->'media_return_version'='1'::jsonb)
         FROM os_schedules WHERE team=$1 AND id=$2 FOR UPDATE",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let payload = serde_json::to_string(cue).map_err(|_| BAD)?;
    let hash = Sha256::digest(payload.as_bytes()).to_vec();
    let previous=tx.query_opt(
        "SELECT generation,hash,id FROM os_live_cues WHERE schedule=$1 AND creator=$2 AND request_id=$3",
        &[&id,&user,&key],
    ).await.map_err(|_|DB)?;
    if let Some(old) = previous {
        if old.get::<_, i32>(0) != generation || old.get::<_, Vec<u8>>(1) != hash {
            return Err(StatusCode::CONFLICT);
        }
        return Ok(old.get(2));
    }
    if generation != snap.get::<_, i32>(0)
        || snap.get::<_, &str>(1) != "sending"
        || snap.get::<_, Option<bool>>(2) != Some(true)
    {
        return Err(StatusCode::CONFLICT);
    }
    if let LiveCue::Review {
        turn,
        text: Some(_),
    } = cue
        && answers::withdrawn(tx, id, generation, *turn)
            .await
            .map_err(|_| DB)?
    {
        return Err(StatusCode::CONFLICT);
    }
    let switch = snap
        .get::<_, Option<&str>>(4)
        .and_then(|v| serde_json::from_str::<SceneControl>(v).ok());
    if snap.get::<_, bool>(5) && kind != "retry_output" {
        let pending:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_live_cues WHERE schedule=$1 AND generation=$2 AND kind='scene_switch' AND state IN ('queued','claimed'))",&[&id,&generation]).await.map_err(|_|DB)?.get(0);
        if pending || switch.is_some_and(|s| s.pending) {
            return Err(StatusCode::CONFLICT);
        }
    }
    let mut retry_lifetime = None;
    if let LiveCue::RetryOutput { wait } = cue {
        retry_lifetime = Some(retry::admit(tx, id, generation, wait, &hash).await?);
    } else if let LiveCue::SwitchScene { expected, backup } = cue {
        let current = switch.filter(|_| snap.get::<_, bool>(5)).ok_or(BAD)?;
        if current.revision != *expected
            || current.backup == *backup
            || current.sample_48k.is_none()
            || (!*backup && current.blocked_by.is_some())
        {
            return Err(StatusCode::CONFLICT);
        }
    } else if let LiveCue::MediaFade { edit } | LiveCue::ReturnMedia { edit } = cue {
        let returning = matches!(cue, LiveCue::ReturnMedia { .. });
        let control = switch
            .filter(|c| {
                snap.get::<_, bool>(5)
                    && c.backup == returning
                    && (!returning || snap.get::<_, bool>(6))
            })
            .ok_or(BAD)?;
        let current = media_fade::read(tx, team, id, generation)
            .await?
            .ok_or(BAD)?;
        let allowed = if returning {
            current.allows_return(control, *edit)
        } else {
            current.allows(control, *edit)
        };
        if !allowed {
            return Err(StatusCode::CONFLICT);
        }
    } else if !snap.get::<_, bool>(3) || switch.is_some_and(|s| s.backup) {
        return Err(BAD);
    }
    if let LiveCue::Programme {
        expected,
        scene_revision,
        operation,
    } = cue
    {
        let current = programme::read(tx, team, id, generation)
            .await?
            .ok_or(BAD)?;
        if !current.fresh
            || current.pending
            || current.progress.revision != *expected
            || switch.map(|v| v.revision) != *scene_revision
            || snap.get::<_, bool>(5) != switch.is_some()
            || switch.is_some_and(|s| s.sample_48k.is_none())
            || !current.progress.allows(*operation)
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    if let LiveCue::Gesture { edit } = cue {
        let row = tx
            .query_opt(
                "SELECT (value->'gesture')::text FROM os_control_status
            WHERE schedule=$1 AND generation=$2 AND NOT EXISTS (
              SELECT 1 FROM os_live_cues WHERE schedule=$1 AND generation=$2
              AND kind='gesture' AND state IN ('queued','claimed'))",
                &[&id, &generation],
            )
            .await
            .map_err(|_| DB)?;
        let current = row
            .and_then(|r| r.get::<_, Option<String>>(0))
            .and_then(|s| serde_json::from_str::<orange_program::gesture::Status>(&s).ok());
        if !current.is_some_and(|v| v.allows(*edit)) {
            return Err(StatusCode::CONFLICT);
        }
    }
    if kind == "ask" && remaining(tx, id).await.map_err(|_| DB)? <= 0 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    if kind == "interrupt" || kind == "scene_switch" {
        tx.execute("DELETE FROM os_chat_reply_drafts WHERE schedule=$1", &[&id])
            .await
            .map_err(|_| DB)?;
        tx.execute("UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE schedule=$1 AND state='queued'",&[&id]).await.map_err(|_|DB)?;
    }
    let pending: i64 = tx
        .query_one(
            "SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND state='queued'",
            &[&id],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    if pending >= 16 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let n: i64 = tx
        .query_one(
            "INSERT INTO os_live_cues(schedule,generation,creator,request_id,hash,kind,payload)
         VALUES($1,$2,$3,$4,$5,$6,$7::text::jsonb) RETURNING id",
            &[&id, &generation, &user, &key, &hash, &kind, &payload],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    if let Some(ms) = retry_lifetime {
        tx.execute("UPDATE os_live_cues SET expires=least(expires,clock_timestamp()+$2::bigint*interval '1 millisecond') WHERE id=$1",
            &[&n,&ms]).await.map_err(|_|DB)?;
    }
    if let LiveCue::Review { turn, text } = cue {
        let turn = i64::try_from(*turn).map_err(|_| BAD)?;
        tx.execute(
            "UPDATE os_live_cues SET review_turn=$2,review_approved=$3 WHERE id=$1",
            &[&n, &turn, &text.is_some()],
        )
        .await
        .map_err(|_| DB)?;
    }
    let detail = match cue {
        LiveCue::RetryOutput { wait } => {
            format!("g{generation} · retry_output · wait {} · #{n}", wait.ticket)
        }
        LiveCue::MediaFade { edit } => format!(
            "g{generation} · 素材音量 {}% · {} ms · v{} · #{}",
            edit.target, edit.fade_ms, edit.revision, n
        ),
        LiveCue::Gesture { edit } => format!(
            "g{generation} {} v{} #{n}",
            edit.action.label(),
            edit.revision
        ),
        LiveCue::Programme {
            expected,
            operation,
            ..
        } => format!(
            "第 {generation} 代 · {} · v{expected} · #{n}",
            operation.label()
        ),
        LiveCue::ReturnMedia { edit } => format!(
            "g{generation} · 恢复主场景 · 素材 {}% · {} ms · v{} · #{n}",
            edit.target, edit.fade_ms, edit.scene_revision
        ),
        LiveCue::SwitchScene { backup, expected } => format!(
            "{} · v{expected} · #{n}",
            if *backup {
                "切备用"
            } else {
                "恢复主场景"
            }
        ),
        _ => format!("{kind} #{n}"),
    };
    audit(tx, team, user, "live_cue", id, &detail).await?;
    Ok(n)
}
pub async fn console(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Console> {
    let r = tx
        .query_opt(
            "SELECT s.attempts,CASE WHEN s.state='sending' THEN c.value::text END,
        r.usage_rejected,r.usage_issue,u.outputs::text,
        CASE WHEN s.state='sending' AND os_publisher_live(s.heartbeat,s.granted_at) AND s.ends>extract(epoch FROM clock_timestamp())
            THEN floor(extract(epoch FROM clock_timestamp()-c.received_at)*1000)::bigint END
        FROM os_schedules s
        LEFT JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
        LEFT JOIN os_playout_runs r ON r.schedule=s.id AND r.generation=s.attempts
        LEFT JOIN os_usage_generations u ON u.schedule=r.schedule AND u.generation=r.generation
        WHERE s.team=$1 AND s.id=$2",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let generation = r.get(0);
    let status: Value = r
        .get::<_, Option<&str>>(1)
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();
    let rows=tx.query("SELECT id,kind,state FROM os_live_cues WHERE schedule=$1 AND generation=$2 ORDER BY id DESC LIMIT 16",&[&id,&generation]).await.map_err(|_|DB)?;
    // Use the persisted reading for the same generation. The status packet
    // may carry a newer but rejected meter alongside valid connection data.
    let meters = r
        .get::<_, Option<&str>>(4)
        .and_then(|raw| {
            serde_json::from_str::<
                    std::collections::BTreeMap<String, orange_program::usage::Output>,
                >(raw)
                .ok()
        })
        .unwrap_or_default();
    let mut delivery = vec![];
    let report_age: Option<i64> = r.get(5);
    if let Some(items) = status["delivery"].as_array() {
        for item in items {
            let mut entry = item.clone();
            if let Some(fields) = entry.as_object_mut() {
                fields.remove("meter");
                // The transport clocks are optional. Keep the lane on older
                // workers and omit malformed or stale measurements.
                fields.remove("tracks");
                // The service constructs scoped offers from the live timer.
                fields.remove("retry");
            }
            if let Ok(mut target) =
                serde_json::from_value::<orange_program::viewing::Delivery>(entry)
            {
                target.meter = meters.get(&target.destination).cloned();
                if target.state == "sending"
                    && target.connection > 0
                    && report_age.is_some_and(|age| (0..=10000).contains(&age))
                {
                    target.tracks = serde_json::from_value::<orange_program::viewing::Tracks>(
                        item["tracks"].clone(),
                    )
                    .ok()
                    .filter(|t| {
                        [t.audio_age_ms, t.video_age_ms]
                            .into_iter()
                            .flatten()
                            .all(|ms| ms <= t.elapsed_ms)
                    });
                }
                delivery.push(target);
            }
        }
    }
    retry::attach(tx, id, generation, &status, r.get(5), &mut delivery).await?;
    let programme = if status["programme"].is_null() {
        None
    } else {
        programme::read(tx, team, id, generation).await?
    };
    let turn = status["generation"].as_u64().unwrap_or(0);
    let suppressed = status["state"] == "awaiting_review"
        && answers::withdrawn(tx, id, generation, turn)
            .await
            .map_err(|_| DB)?;
    let media_fade = if status["media_fade"].is_null() {
        None
    } else {
        media_fade::read(tx, team, id, generation).await?
    };
    Ok(Console {
        media_return: media_fade.is_some() && status["media_return_version"] == 1,
        media_fade,
        gesture_cue: serde_json::from_value::<orange_program::gesture::script::Receipt>(
            status["gesture_cue"].clone(),
        )
        .ok()
        .filter(|c| c.valid()),
        gesture: serde_json::from_value(status["gesture"].clone()).ok(),
        programme,
        recovery: crate::viewing::recovery::live(tx, team, id, generation).await?,
        video_progress: serde_json::from_value(status["video_progress"].clone())
            .unwrap_or_default(),
        output_quality: serde_json::from_value(status["output_quality"].clone()).ok(),
        resources: process_reading(&status),
        usage_rejected: r.get("usage_rejected"),
        usage_issue: r.get("usage_issue"),
        scene_control: serde_json::from_value(status["scene_control"].clone()).ok(),
        delivery,
        observations: crate::viewing::latest(tx, team, id, generation).await?,
        audience: crate::audience::feed(tx, id).await?,
        show: id,
        generation,
        remaining_calls: remaining(tx, id).await.map_err(|_| DB)?,
        turn,
        state: status["state"].as_str().unwrap_or("idle").into(),
        draft: status["draft"]
            .as_str()
            .filter(|_| !suppressed)
            .map(str::to_owned),
        requests: rows
            .iter()
            .map(|r| CueRecord {
                id: r.get(0),
                kind: r.get(1),
                state: r.get(2),
            })
            .collect(),
    })
}
fn process_reading(status: &Value) -> Option<orange_program::resources::Minute> {
    serde_json::from_value::<orange_program::resources::Minute>(status.get("resources")?.clone())
        .ok()
        .filter(|r| r.valid())
}

#[test]
fn resource_status_must_match_the_minute_and_have_only_known_fields() {
    let mut minute = orange_program::resources::Minute {
        elapsed_ms: 1,
        observed_at_ms: 100,
        missing: 1,
        ..Default::default()
    };
    let mut status = serde_json::json!({"resources":minute});
    assert_eq!(process_reading(&status), Some(minute));
    status["resources"]["private"] = "untrusted".into();
    assert!(process_reading(&status).is_none());
    minute.minute = 100;
    assert!(process_reading(&serde_json::json!({"resources":minute})).is_none());
    assert!(process_reading(&serde_json::json!({})).is_none());
}

/// Called only inside the transaction that confirmed the current runner,
/// node and generation. A duplicate heartbeat cannot inflate the counters.
pub(crate) async fn record_resources(
    tx: &Transaction<'_>,
    schedule: i64,
    generation: i32,
    status: &Value,
) -> Result<(), tokio_postgres::Error> {
    if let Some(row) = process_reading(status) {
        tx.execute(
            "INSERT INTO os_process_minutes(schedule,generation,minute,elapsed_ms,stats)
            VALUES($1,$2,$3,$4,$5::text::jsonb)
            ON CONFLICT(schedule,generation,minute) DO UPDATE
            SET elapsed_ms=excluded.elapsed_ms,stats=excluded.stats
            WHERE excluded.elapsed_ms > os_process_minutes.elapsed_ms",
            &[
                &schedule,
                &generation,
                &(row.minute as i64),
                &(row.elapsed_ms as i64),
                &serde_json::json!(row).to_string(),
            ],
        )
        .await?;
    }
    Ok(())
}

pub async fn next(
    tx: &Transaction<'_>,
    id: i64,
    generation: i32,
    status: &Value,
    ack: Option<(i64, bool)>,
) -> Result<Option<Value>, tokio_postgres::Error> {
    if !status.is_null() {
        tx.execute("INSERT INTO os_control_status(schedule,generation,value,received_at) VALUES($1,$2,$3::text::jsonb,clock_timestamp()) ON CONFLICT(schedule) DO UPDATE SET generation=excluded.generation,value=excluded.value,received_at=excluded.received_at
            WHERE os_control_status.generation!=excluded.generation OR os_control_status.value!=excluded.value",&[&id,&generation,&status.to_string()]).await?;
    }
    if let Ok(scene) = serde_json::from_value::<SceneControl>(status["scene_control"].clone())
        && !scene.pending
        && let Some(sample) = scene.sample_48k
    {
        let output = if !scene.backup {
            "primary"
        } else if scene.custom_backup {
            "backup"
        } else {
            "slate"
        };
        tx.execute("UPDATE os_playout_runs SET scene_output=$3 WHERE schedule=$1 AND generation=$2 AND scene_output IS DISTINCT FROM $3 AND ended IS NULL",&[&id,&generation,&output]).await?;
        media_fade::observe_switch(tx, id, generation, status, scene, output, sample).await?;
    }
    media_fade::observe(tx, id, generation, status).await?;
    acknowledge(tx, id, generation, ack).await?;
    answers::observe(tx, id, generation, status).await?;
    tx.execute("UPDATE os_live_cues SET state='expired',payload=NULL WHERE schedule=$1 AND state='queued' AND expires<=clock_timestamp()",&[&id]).await?;
    tx.execute("UPDATE os_live_cues SET state='unconfirmed' WHERE schedule=$1 AND state='claimed' AND expires+interval '2 seconds'<=clock_timestamp()",&[&id]).await?;
    let pending=tx.query_opt(
        "SELECT q.id,q.payload::text,m.active AND m.role IN ('admin','operator'),
            EXISTS(SELECT 1 FROM os_chat_messages c WHERE c.schedule=q.schedule AND c.cue=q.id AND c.state='selected'),
            q.reply_author,q.review_turn,q.review_approved
         FROM os_live_cues q JOIN os_members m ON m.id=q.creator
        WHERE q.schedule=$1 AND q.generation=$2 AND q.state='queued' AND (q.kind IN ('interrupt','scene_switch') OR NOT EXISTS(
          SELECT 1 FROM os_live_cues p WHERE p.schedule=q.schedule AND p.generation=q.generation AND p.state='claimed'))
        ORDER BY q.id LIMIT 1 FOR UPDATE OF q FOR SHARE OF m",
        &[&id,&generation],
    ).await?;
    let Some(r) = pending else { return Ok(None) };
    let receipt: i64 = r.get(0);
    let mut active: bool = r.get(2);
    if r.get::<_, Option<bool>>(6) == Some(true)
        && let Some(turn) = r.get::<_, Option<i64>>(5)
        && answers::withdrawn(tx, id, generation, turn as u64).await?
    {
        tx.execute(
            "UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE id=$1",
            &[&receipt],
        )
        .await?;
        return Ok(None);
    }
    let writer: Option<i64> = r.get(4);
    if let Some(author) = writer {
        active=active && r.get::<_,bool>(3) && status["team_replies"]==true &&
            tx.query_opt("SELECT 1 FROM os_members m JOIN os_schedules s ON s.team=m.team
               WHERE s.id=$1 AND m.id=$2 AND m.active AND m.role IN ('admin','operator') FOR SHARE OF m",
               &[&id,&author]).await?.is_some();
    }
    // Never decode revoked payloads. Malformed or unsupported queued data
    // must not bring down a publisher or be forwarded to the worker.
    let cue = if active {
        r.get::<_, Option<&str>>(1)
            .and_then(|raw| serde_json::from_str::<LiveCue>(raw).ok())
    } else {
        None
    };
    let state = match &cue {
        None if !active => "revoked",
        None => "rejected",
        Some(LiveCue::RetryOutput { wait }) if !retry::current(status, id, generation, wait) => {
            "expired"
        }
        Some(_) => "claimed",
    };
    tx.execute(
        "UPDATE os_live_cues SET state=$2,payload=NULL WHERE id=$1",
        &[&receipt, &state],
    )
    .await?;
    let Some(cue) = cue.filter(|_| state == "claimed") else {
        return Ok(None);
    };
    let key = format!("team-{receipt}");
    let command = match cue {
        LiveCue::RetryOutput { wait } => {
            json!({"command":"retry_output","id":wait.destination,"expected":wait.ticket})
        }
        LiveCue::ReturnMedia { edit } => json!({"command":"team_return_media","edit":edit}),
        LiveCue::MediaFade { edit } => json!({"command":"team_media_fade","edit":edit}),
        LiveCue::Gesture { edit } => json!({"command":"presenter_gesture","edit":edit}),
        LiveCue::Programme {
            expected,
            scene_revision,
            operation,
        } => json!({"command":"team_programme",
            "expected":expected,"scene_revision":scene_revision,"operation":operation}),
        LiveCue::SwitchScene { expected, backup } => {
            json!({"command":"set_standby","expected":expected,"active":backup})
        }
        LiveCue::Ask { model, question } => {
            let mut cmd =
                json!({"command":"ask","model":model,"question":question,"request_id":key});
            // Resolve the selection in the claim transaction. Never pass the
            // platform, comment or author identity to the media worker.
            if r.get::<_, bool>(3) {
                cmd["audience"] = true.into();
            }
            cmd
        }
        LiveCue::Speak { text } if writer.is_some() => json!({"command":"team_reply","text":text}),
        LiveCue::Speak { text } => json!({"command":"speak","text":text,"request_id":key}),
        LiveCue::Interrupt => json!({"command":"interrupt"}),
        LiveCue::Review { turn, text } => json!({"command":"review","generation":turn,"text":text}),
    };
    Ok(Some(json!({"receipt":receipt,"operator_command":command})))
}
async fn acknowledge(
    tx: &Transaction<'_>,
    id: i64,
    generation: i32,
    ack: Option<(i64, bool)>,
) -> Result<(), tokio_postgres::Error> {
    if let Some((receipt, accepted)) = ack {
        let state = if accepted { "accepted" } else { "rejected" };
        tx.execute("UPDATE os_live_cues SET state=$4 WHERE schedule=$1 AND generation=$2 AND id=$3 AND state='claimed' AND (kind NOT IN ('media_fade','scene_switch') OR $4='rejected')",
            &[&id,&generation,&receipt,&state]).await?;
    }
    Ok(())
}
pub async fn close(
    tx: &Transaction<'_>,
    id: i64,
    generation: i32,
    ack: Option<(i64, bool)>,
) -> Result<(), tokio_postgres::Error> {
    acknowledge(tx, id, generation, ack).await?;
    tx.execute(
        "DELETE FROM os_chat_reply_drafts WHERE schedule=$1 AND generation=$2",
        &[&id, &generation],
    )
    .await?;
    tx.execute(
        "DELETE FROM os_control_status WHERE schedule=$1 AND generation=$2",
        &[&id, &generation],
    )
    .await?;
    tx.execute("UPDATE os_live_cues SET state=CASE WHEN state='queued' THEN 'cancelled' ELSE 'unconfirmed' END,payload=NULL
        WHERE schedule=$1 AND generation=$2 AND state IN ('queued','claimed')",&[&id,&generation]).await?;
    Ok(())
}
