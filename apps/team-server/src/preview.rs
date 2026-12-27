use crate::store::Api;
use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use deadpool_postgres::Pool;
use orange_program::{
    canvas::Canvas,
    team::{PREVIEW_FRESH_MS, Preview},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;
use tokio_postgres::Transaction;

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
type Failure = Box<dyn std::error::Error + Send + Sync>;

pub async fn read(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: i32,
    canvas: Canvas,
    after: Option<i64>,
) -> Api<Preview> {
    if after.is_some_and(|s| s < 0) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let key = canvas.key();
    let state=tx.query_opt("SELECT s.attempts=$3 AND s.state='sending' AND s.ends>extract(epoch FROM clock_timestamp())
        AND os_publisher_live(s.heartbeat,s.granted_at)
        AND s.heartbeat>=extract(epoch FROM clock_timestamp())-6,r.canvases ? $4,
        s.scene_digest IS NOT NULL,(c.value->'scene_control')::text,
        EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=s.id AND q.generation=s.attempts
            AND q.kind='scene_switch' AND q.state IN ('queued','claimed'))
        FROM os_schedules s JOIN os_routes r ON r.id=s.route AND r.team=s.team AND r.room=s.room
        LEFT JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
        WHERE s.team=$1 AND s.id=$2 FOR SHARE OF s",
        &[&team,&show,&generation,&key]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    if state.get::<_, Option<bool>>(0) != Some(true) {
        return Err(StatusCode::CONFLICT);
    }
    if !state.get::<_, bool>(1) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let row=tx.query_one("INSERT INTO os_previews(schedule,generation,canvas,wanted_until)
        VALUES($1,$2,$3,clock_timestamp()+interval '4 seconds') ON CONFLICT(schedule,generation,canvas) DO UPDATE
        SET wanted_until=excluded.wanted_until
        RETURNING sample,greatest(0,extract(epoch FROM clock_timestamp()-captured)*1000)::bigint,
        CASE WHEN sample IS DISTINCT FROM $4 AND captured>clock_timestamp()-($5::bigint*interval '1 millisecond') THEN jpeg END",
        &[&show,&generation,&key,&after,&(PREVIEW_FRESH_MS as i64)]).await.map_err(|_|DB)?;
    // The same generation can switch to a private standby slate and
    // back. A previously fresh JPEG is no longer valid across a switch.
    let minimum = if state.get::<_, bool>(2) {
        state
            .get::<_, Option<&str>>(3)
            .and_then(|v| serde_json::from_str::<orange_program::team::SceneControl>(v).ok())
            .filter(|s| !s.pending && !state.get::<_, bool>(4))
            .and_then(|s| s.sample_48k)
    } else {
        Some(0)
    };
    let age: i64 = row.get(1);
    let sample = row.get::<_, Option<i64>>(0).filter(|v| {
        *v >= 0
            && minimum.is_some_and(|floor| (*v as u64) >= floor)
            && age < PREVIEW_FRESH_MS as i64
    });
    Ok(Preview {
        show,
        generation,
        canvas,
        sample_48k: sample,
        age_ms: sample.map(|_| age),
        jpeg: sample
            .and_then(|_| row.get::<_, Option<&[u8]>>(2))
            .map(|v| STANDARD.encode(v)),
    })
}

pub async fn expire(pool: &Pool) -> Result<(), Failure> {
    pool.get()
        .await?
        .execute(
            "DELETE FROM os_previews WHERE wanted_until<=clock_timestamp()",
            &[],
        )
        .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Capture {
    pub canvas: Canvas,
    pub sample_48k: i64,
    pub captured_ms: u64,
    pub jpeg: String,
}
pub type Pictures = BTreeMap<Canvas, Arc<Capture>>;
pub type Demand = Option<(Instant, Vec<Canvas>)>;

pub async fn relay(
    pool: Pool,
    show: i64,
    generation: i32,
    frames: watch::Receiver<Pictures>,
    demand: watch::Sender<Demand>,
) {
    loop {
        if demand.is_closed() {
            return;
        }
        let current = frames.borrow().clone();
        // Preview DB work never holds up a lease renewal, a cue or the encoder.
        let active = tokio::time::timeout(
            Duration::from_secs(2),
            transfer(&pool, show, generation, &current),
        )
        .await;
        let request = match active {
            Ok(Ok(canvases)) if !canvases.is_empty() => Some((Instant::now(), canvases)),
            _ => None,
        };
        demand.send_replace(request);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
async fn transfer(
    pool: &Pool,
    show: i64,
    generation: i32,
    pictures: &Pictures,
) -> Result<Vec<Canvas>, Failure> {
    let db = pool.get().await?;
    let rows = db
        .query(
            "SELECT p.canvas,p.sample,floor(extract(epoch FROM clock_timestamp())*1000)::bigint
             FROM os_previews p JOIN os_schedules s ON s.id=p.schedule
        WHERE p.schedule=$1 AND p.generation=$2 AND s.attempts=$2 AND s.state='sending'
        AND p.wanted_until>clock_timestamp()",
            &[&show, &generation],
        )
        .await?;
    let mut demand = Vec::new();
    for row in rows {
        let canvas = match row.get::<_, &str>(0) {
            "landscape" => Canvas::Landscape,
            "portrait" => Canvas::Portrait,
            _ => continue,
        };
        demand.push(canvas);
        let Some(frame) = pictures.get(&canvas) else {
            continue;
        };
        if row
            .get::<_, Option<i64>>(1)
            .is_some_and(|last| last >= frame.sample_48k)
        {
            continue;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        let Some(age) = now
            .checked_sub(frame.captured_ms)
            .filter(|age| *age < PREVIEW_FRESH_MS)
        else {
            continue;
        };
        if frame.jpeg.len() > 65536 || frame.sample_48k < 0 {
            continue;
        }
        let bytes = STANDARD.decode(&frame.jpeg)?;
        if bytes.len() > 49152 || !bytes.starts_with(&[0xff, 0xd8]) {
            continue;
        }
        // Anchor capture time to the database clock from the demand read. A delayed
        // UPDATE must not give an old picture a new timestamp.
        let captured = row.get::<_, i64>(2) - age as i64;
        db.execute(
            "UPDATE os_previews SET sample=$4,jpeg=$5,captured=to_timestamp($6::bigint/1000.0)
            WHERE schedule=$1 AND generation=$2 AND canvas=$3 AND wanted_until>clock_timestamp()
            AND (sample IS NULL OR sample<$4)",
            &[
                &show,
                &generation,
                &canvas.key(),
                &frame.sample_48k,
                &bytes,
                &captured,
            ],
        )
        .await?;
    }
    Ok(demand)
}
