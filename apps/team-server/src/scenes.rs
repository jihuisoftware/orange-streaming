//! Versioned portable scene packages. Validate the complete package in private
//! staging. The database publishes its metadata and all chunks atomically.
mod ranges;
pub(crate) mod transfer;
use crate::{
    assets::{token, valid},
    store::{Api, audit, authorize},
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use deadpool_postgres::Pool;
use futures_util::StreamExt;
use orange_program::{
    scene::{ImageStore, Scene},
    team::{Reply, Role, SCENE_MIME, SCENE_TRANSFER_LIMIT, SceneVersion},
};
use sha2::{Digest, Sha256};
use std::{io, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    sync::Semaphore,
    time::timeout,
};
use tokio_postgres::Transaction;

const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const CHUNK: usize = orange_program::team::SCENE_PART;
static TRANSFERS: Semaphore = Semaphore::const_new(4);
type Failure = Box<dyn std::error::Error + Send + Sync>;

pub async fn list(tx: &Transaction<'_>, team: i64, after: &str) -> Api<Reply> {
    if !after.is_empty() && !valid(after) {
        return Err(BAD);
    }
    let rows=tx.query("SELECT row_to_json(p)::text FROM os_scenes p WHERE team=$1 AND digest>$2 ORDER BY digest LIMIT 101",&[&team,&after]).await.map_err(|_|DB)?;
    let versions = rows
        .iter()
        .take(100)
        .map(|r| serde_json::from_str(r.get(0)).map_err(|_| DB))
        .collect::<Api<Vec<SceneVersion>>>()?;
    Ok(Reply::Scenes {
        versions,
        more: rows.len() > 100,
    })
}
pub async fn choose(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    id: i64,
    revision: i64,
    scene: Option<&str>,
    backup: Option<&str>,
) -> Api<()> {
    let room = crate::store::read_room(tx, team, id).await?;
    if room.revision != revision {
        return Err(StatusCode::CONFLICT);
    }
    if backup.is_some() && (scene.is_none() || backup == scene) {
        return Err(BAD);
    }
    for (digest, secondary) in [(scene, false), (backup, true)] {
        let Some(key) = digest else { continue };
        if !valid(key) {
            return Err(BAD);
        }
        let row = tx
            .query_opt(
                "SELECT needs_capture,host IS NOT NULL FROM os_scenes WHERE team=$1 AND digest=$2",
                &[&team, &key],
            )
            .await
            .map_err(|_| DB)?
            .ok_or(StatusCode::NOT_FOUND)?;
        if row.get::<_, bool>(0) {
            if secondary {
                return Err(BAD);
            }
            let bound:bool=tx.query_one("SELECT EXISTS(SELECT 1 FROM os_capture_workers WHERE team=$1 AND room=$2 AND bound_scene=$3)",&[&team,&id,&key]).await.map_err(|_|DB)?.get(0);
            if !bound {
                return Err(BAD);
            }
        }
        if secondary && row.get::<_, bool>(1) {
            return Err(BAD);
        }
    }
    if room.scene.as_ref().map(|p| p.digest.as_str()) != scene
        || room.backup.as_ref().map(|p| p.digest.as_str()) != backup
    {
        tx.execute("UPDATE os_rooms SET revision=revision+1,scene_digest=$3,backup_digest=$4 WHERE team=$1 AND id=$2",&[&team,&id,&scene,&backup]).await.map_err(|_|DB)?;
        audit(
            tx,
            team,
            user,
            "room_scene_selected",
            id,
            &format!(
                "{} / {}",
                scene.unwrap_or("actor"),
                backup.unwrap_or("none")
            ),
        )
        .await?;
    }
    Ok(())
}

async fn member(pool: &Pool, key: &str, writing: bool) -> Api<(i64, i64)> {
    let mut db = pool.get().await.map_err(|_| DB)?;
    let tx = db.transaction().await.map_err(|_| DB)?;
    let (team, _, m) = authorize(&tx, key, false).await?;
    if writing && m.role == Role::Viewer {
        return Err(StatusCode::FORBIDDEN);
    }
    tx.commit().await.map_err(|_| DB)?;
    Ok((team, m.id))
}

async fn receive(body: Body, digest: String) -> Api<(std::fs::File, SceneVersion)> {
    let mut stream = body.into_data_stream();
    let mut f = tokio::fs::File::from_std(tempfile::tempfile().map_err(|_| DB)?);
    let mut hash = Sha256::new();
    let mut len = 0u64;
    while let Some(piece) = stream.next().await {
        let data = piece.map_err(|_| StatusCode::BAD_REQUEST)?;
        len += data.len() as u64;
        if len > SCENE_TRANSFER_LIMIT {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        hash.update(&data);
        f.write_all(&data).await.map_err(|_| DB)?;
    }
    f.flush().await.map_err(|_| DB)?;
    let temp = f.into_std().await;
    if format!("{:x}", hash.finalize()) != digest {
        return Err(BAD);
    }
    validate(temp, digest, len).await
}

async fn validate(
    mut temp: std::fs::File,
    digest: String,
    len: u64,
) -> Api<(std::fs::File, SceneVersion)> {
    tokio::task::spawn_blocking(move || {
        std::io::Seek::rewind(&mut temp).map_err(|_| DB)?;
        let dir = tempfile::tempdir().map_err(|_| DB)?;
        let scene = ImageStore::new(dir.path())
            .import_scene_from(io::BufReader::new(&temp))
            .map_err(|_| BAD)?;
        let meta = SceneVersion {
            digest,
            name: scene.name.clone(),
            bytes: len as i64,
            layers: scene.layers.len() as i32,
            media_files: scene.media_files().len() as i32,
            host: scene.host().map(str::to_owned),
            needs_capture: scene.layers.iter().any(|l| l.needs_capture()),
        };
        Ok((temp, meta))
    })
    .await
    .map_err(|_| DB)?
}
pub async fn upload(
    State(pool): State<Pool>,
    Path(digest): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Api<Json<SceneVersion>> {
    let key = token(&headers)?;
    if !valid(&digest) {
        return Err(BAD);
    }
    let (team, creator) = match member(&pool, key, true).await {
        Err(StatusCode::FORBIDDEN) => {
            crate::discard_viewer_upload(&headers, body).await;
            return Err(StatusCode::FORBIDDEN);
        }
        other => other?,
    };
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some(SCENE_MIME)
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let _slot = TRANSFERS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let (file, v) = timeout(Duration::from_secs(1800), receive(body, digest))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)??;
    publish(&pool, key, team, creator, file, v).await
}

async fn publish(
    pool: &Pool,
    key: &str,
    team: i64,
    creator: i64,
    file: std::fs::File,
    v: SceneVersion,
) -> Api<Json<SceneVersion>> {
    let mut db = pool.get().await.map_err(|_| DB)?;
    let tx = db.transaction().await.map_err(|_| DB)?;
    let inserted=tx.execute("INSERT INTO os_scenes(team,digest,name,bytes,layers,media_files,host,needs_capture,creator)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",&[&team,&v.digest,&v.name,&v.bytes,&v.layers,&v.media_files,&v.host,&v.needs_capture,&creator]).await.map_err(|_|DB)?;
    if inserted == 1 {
        let mut source = tokio::fs::File::from_std(file);
        source.rewind().await.map_err(|_| DB)?;
        let mut buffer = vec![0; CHUNK];
        let mut remaining = v.bytes as usize;
        let mut part = 0i32;
        let mut hash = Sha256::new();
        while remaining > 0 {
            let n = remaining.min(CHUNK);
            source.read_exact(&mut buffer[..n]).await.map_err(|_| DB)?;
            hash.update(&buffer[..n]);
            tx.execute(
                "INSERT INTO os_scene_chunks(team,digest,part,payload) VALUES($1,$2,$3,$4)",
                &[&team, &v.digest, &part, &&buffer[..n]],
            )
            .await
            .map_err(|_| DB)?;
            remaining -= n;
            part += 1;
        }
        if format!("{:x}", hash.finalize()) != v.digest {
            return Err(BAD);
        }
    }
    // Recheck the member under the team lock after upload and validation.
    let (current, _, m) = authorize(&tx, key, false).await?;
    if current != team || m.id != creator || m.role == Role::Viewer {
        return Err(StatusCode::FORBIDDEN);
    }
    if inserted == 1 {
        audit(&tx, team, creator, "scene_published", team, &v.digest).await?;
    }
    tx.commit().await.map_err(|_| DB)?;
    Ok(Json(v))
}
async fn chunk(
    pool: &Pool,
    team: i64,
    key: Option<&str>,
    digest: &str,
    part: i32,
    remaining: u64,
) -> Result<Bytes, Failure> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    if let Some(token) = key {
        let (current, _, _) = authorize(&tx, token, false)
            .await
            .map_err(|_| "no membership")?;
        if current != team {
            return Err("wrong team".into());
        }
    }
    let data: Vec<u8> = tx
        .query_one(
            "SELECT payload FROM os_scene_chunks WHERE team=$1 AND digest=$2 AND part=$3",
            &[&team, &digest, &part],
        )
        .await?
        .get(0);
    tx.commit().await?;
    if data.len() as u64 != remaining.min(CHUNK as u64) {
        return Err("incomplete scene package".into());
    }
    Ok(data.into())
}
pub async fn download(
    State(pool): State<Pool>,
    Path(digest): Path<String>,
    headers: HeaderMap,
) -> Api<Response> {
    let key = token(&headers)?.to_owned();
    if !valid(&digest) {
        return Err(BAD);
    }
    let (team, _) = member(&pool, &key, false).await?;
    let slot = TRANSFERS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let n: i64 = pool
        .get()
        .await
        .map_err(|_| DB)?
        .query_opt(
            "SELECT bytes FROM os_scenes WHERE team=$1 AND digest=$2",
            &[&team, &digest],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?
        .get(0);
    if n <= 0 || n as u64 > SCENE_TRANSFER_LIMIT {
        return Err(DB);
    }
    let total = n as u64;
    let tag = format!("\"{digest}\"");
    let span = match ranges::requested(&headers, total, &tag) {
        Ok(span) => span,
        Err(()) => {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [
                    (header::CONTENT_RANGE, format!("bytes */{total}")),
                    (header::CACHE_CONTROL, "no-store".to_owned()),
                ],
            )
                .into_response());
        }
    };
    let (start, end) = span.unwrap_or((0, total));
    let body = futures_util::stream::try_unfold(
        (pool, key, digest, slot, start),
        move |(pool, key, digest, slot, at)| async move {
            if at == end {
                return Ok::<_, io::Error>(None);
            }
            let part = at / CHUNK as u64;
            let base = part * CHUNK as u64;
            // Validate the stored part against the original package length,
            // even for a small slice that crosses a database chunk boundary.
            let bytes = chunk(&pool, team, Some(&key), &digest, part as i32, total - base)
                .await
                .map_err(|_| io::Error::other("scene download stopped"))?;
            let next = end.min(base + bytes.len() as u64);
            let piece = bytes.slice((at - base) as usize..(next - base) as usize);
            Ok(Some((piece, (pool, key, digest, slot, next))))
        },
    );
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, SCENE_MIME)
        .header(header::CONTENT_LENGTH, end - start)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "private, no-store");
    if span.is_some() {
        response = response.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{total}", end - 1),
        );
    }
    response.body(Body::from_stream(body)).map_err(|_| DB)
}

pub struct Installed {
    pub root: std::sync::Arc<tempfile::TempDir>,
    pub scene: Scene,
}
/// A private profile per execution prevents one node job from resolving a
/// missing reference from another room or from the local operator's library.
pub async fn install(
    pool: &Pool,
    team: i64,
    digest: &str,
    root: std::sync::Arc<tempfile::TempDir>,
) -> Result<Installed, Failure> {
    let n: i64 = pool
        .get()
        .await?
        .query_one(
            "SELECT bytes FROM os_scenes WHERE team=$1 AND digest=$2",
            &[&team, &digest],
        )
        .await?
        .get(0);
    if n <= 0 || n as u64 > SCENE_TRANSFER_LIMIT {
        return Err("invalid scene length".into());
    }
    if !valid(digest) {
        return Err("invalid scene digest".into());
    }
    let path = root.path().join(format!("{digest}.orange-scene"));
    let mut output = tokio::fs::File::create_new(&path).await?;
    let mut hash = Sha256::new();
    let mut left = n as u64;
    let mut i = 0;
    while left > 0 {
        let bytes = chunk(pool, team, None, digest, i, left).await?;
        hash.update(&bytes);
        output.write_all(&bytes).await?;
        left -= bytes.len() as u64;
        i += 1;
    }
    output.flush().await?;
    drop(output);
    if format!("{:x}", hash.finalize()) != digest {
        return Err("scene verification failed".into());
    }
    tokio::task::spawn_blocking(move || {
        let library = if cfg!(target_os = "macos") {
            "Library/Application Support/Orange Streaming"
        } else {
            "Orange Streaming"
        };
        let store = ImageStore::new(&root.path().join(library));
        let scene = store.import_scene(&path)?;
        Ok(Installed { root, scene })
    })
    .await?
}
