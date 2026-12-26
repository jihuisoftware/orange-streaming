use crate::store::{Api, audit, authorize};
use axum::{
    Json,
    body::{Body, Bytes, to_bytes},
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use deadpool_postgres::Pool;
use orange_avatar::{Asset, BUNDLE_LIMIT, Pack};
use orange_program::team::{AssetVersion, Reply, Role};
use std::{error::Error, path::PathBuf, time::Duration};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio_postgres::{Row, Transaction};

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const MIME: &str = "application/vnd.orange-streaming.character-pack.v1";
static TRANSFERS: Semaphore = Semaphore::const_new(4);
static VALIDATORS: Semaphore = Semaphore::const_new(2);
type Failure = Box<dyn Error + Send + Sync>;
pub(crate) fn valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
pub(crate) fn token(headers: &HeaderMap) -> Api<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(StatusCode::UNAUTHORIZED)
}
pub fn version(r: &Row) -> AssetVersion {
    AssetVersion {
        digest: r.get("digest"),
        asset_id: r.get("asset_id"),
        version: r.get("version"),
        name: r.get("name"),
        attribution: r.get("attribution"),
        format: r.get("format"),
        bytes: r.get("bytes"),
    }
}
pub async fn list(tx: &Transaction<'_>, team: i64, after: &str) -> Api<Reply> {
    if !after.is_empty() && !valid(after) {
        return Err(BAD);
    }
    let rows = tx
        .query(
            "SELECT digest,asset_id,version,name,attribution,format,bytes FROM os_assets
        WHERE team=$1 AND digest>$2 ORDER BY digest LIMIT 101",
            &[&team, &after],
        )
        .await
        .map_err(|_| DB)?;
    Ok(Reply::Assets {
        more: rows.len() > 100,
        versions: rows.iter().take(100).map(version).collect(),
    })
}
pub async fn choose(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    room: i64,
    revision: i64,
    digest: Option<&str>,
) -> Api<()> {
    let row = tx
        .query_opt(
            "SELECT revision,asset_digest FROM os_rooms WHERE team=$1 AND id=$2",
            &[&team, &room],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if row.get::<_, i64>(0) != revision {
        return Err(StatusCode::CONFLICT);
    }
    if let Some(key) = digest {
        if !valid(key) {
            return Err(BAD);
        }
        if tx
            .query_opt(
                "SELECT 1 FROM os_assets WHERE team=$1 AND digest=$2",
                &[&team, &key],
            )
            .await
            .map_err(|_| DB)?
            .is_none()
        {
            return Err(StatusCode::NOT_FOUND);
        }
    }
    if row.get::<_, Option<&str>>(1) != digest {
        tx.execute(
            "UPDATE os_rooms SET asset_digest=$3,revision=revision+1 WHERE team=$1 AND id=$2",
            &[&team, &room, &digest],
        )
        .await
        .map_err(|_| DB)?;
        audit(
            tx,
            team,
            user,
            "room_asset_selected",
            room,
            digest.unwrap_or("route_default"),
        )
        .await?;
    }
    Ok(())
}
pub async fn upload(
    State(pool): State<Pool>,
    Path(digest): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Api<Json<AssetVersion>> {
    if !valid(&digest) {
        return Err(BAD);
    }
    let key = token(&headers)?;
    let role = {
        let mut db = pool.get().await.map_err(|_| DB)?;
        let tx = db.transaction().await.map_err(|_| DB)?;
        let (_, _, member) = authorize(&tx, key, false).await?;
        tx.commit().await.map_err(|_| DB)?;
        member.role
    };
    if role == Role::Viewer {
        crate::discard_viewer_upload(&headers, body).await;
        return Err(StatusCode::FORBIDDEN);
    }
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some(MIME)
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let _transfer = TRANSFERS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let raw = tokio::time::timeout(Duration::from_secs(120), to_bytes(body, BUNDLE_LIMIT))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    let expected = digest.clone();
    let gate = VALIDATORS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let (raw, item) = tokio::task::spawn_blocking(move || -> Api<_> {
        let _gate = gate;
        let pack = Pack::from_bundle(&raw).map_err(|_| BAD)?;
        if pack.digest() != expected {
            return Err(BAD);
        }
        let actor = pack.load().map_err(|_| BAD)?;
        // Exercise the normal renderer before making the immutable version selectable.
        actor.render(Default::default(), 160, 90).map_err(|_| BAD)?;
        let m = actor.manifest;
        let format = m.format().to_owned();
        let item = AssetVersion {
            digest: expected,
            asset_id: m.id,
            version: m.version,
            name: m.name,
            attribution: m.attribution,
            format,
            bytes: raw.len() as i32,
        };
        Ok((raw, item))
    })
    .await
    .map_err(|_| DB)??;
    // Recheck membership after the potentially slow body read and rendering check.
    let mut db = pool.get().await.map_err(|_| DB)?;
    let tx = db.transaction().await.map_err(|_| DB)?;
    let (team, _, member) = authorize(&tx, key, true).await?;
    if member.role == Role::Viewer {
        return Err(StatusCode::FORBIDDEN);
    }
    let previous = tx
        .query_opt(
            "SELECT digest FROM os_assets WHERE team=$1 AND asset_id=$2 AND version=$3",
            &[&team, &item.asset_id, &item.version],
        )
        .await
        .map_err(|_| DB)?;
    if let Some(row) = previous {
        if row.get::<_, &str>(0) != item.digest {
            return Err(StatusCode::CONFLICT);
        }
    } else {
        tx.execute("INSERT INTO os_assets(team,digest,asset_id,version,name,attribution,format,bytes,payload,creator)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",&[&team,&digest,&item.asset_id,&item.version,&item.name,&item.attribution,&item.format,&item.bytes,&raw.as_ref(),&member.id]).await.map_err(|_|DB)?;
        audit(&tx, team, member.id, "asset_published", team, &digest).await?;
    }
    tx.commit().await.map_err(|_| DB)?;
    Ok(Json(item))
}
struct Download {
    bytes: Vec<u8>,
    _permit: SemaphorePermit<'static>,
}
impl AsRef<[u8]> for Download {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
pub async fn download(
    State(pool): State<Pool>,
    Path(digest): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let result: Api<_> = async {
        if !valid(&digest) {
            return Err(BAD);
        }
        let key = token(&headers)?;
        let mut db = pool.get().await.map_err(|_| DB)?;
        let tx = db.transaction().await.map_err(|_| DB)?;
        let (team, _, _) = authorize(&tx, key, false).await?;
        let permit = TRANSFERS
            .try_acquire()
            .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        let bytes = tx
            .query_opt(
                "SELECT payload FROM os_assets WHERE team=$1 AND digest=$2",
                &[&team, &digest],
            )
            .await
            .map_err(|_| DB)?
            .ok_or(StatusCode::NOT_FOUND)?
            .get(0);
        tx.commit().await.map_err(|_| DB)?;
        Ok(Bytes::from_owner(Download {
            bytes,
            _permit: permit,
        }))
    }
    .await;
    match result {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, MIME),
                (header::CACHE_CONTROL, "no-store"),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(status) => status.into_response(),
    }
}

pub struct Cached {
    pub asset: Asset,
    _recovery: Option<tempfile::TempDir>,
}
pub async fn resolve(pool: &Pool, team: i64, digest: &str) -> Result<Option<Cached>, Failure> {
    if !valid(digest) {
        return Ok(None);
    }
    let root = std::env::var_os("ORANGE_ASSET_CACHE")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("Orange Streaming/node-assets"))
        })
        .ok_or("set ORANGE_ASSET_CACHE on this playout host")?;
    let root = std::path::absolute(root)?.join(team.to_string());
    let key = digest.to_owned();
    let path = root.join(&key);
    let existing = Asset::Directory {
        path: path.clone(),
        digest: key.clone(),
    };
    if tokio::task::spawn_blocking({
        let a = existing.clone();
        move || a.read().is_ok()
    })
    .await?
    {
        return Ok(Some(Cached {
            asset: existing,
            _recovery: None,
        }));
    }
    let Some(row) = pool
        .get()
        .await?
        .query_opt(
            "SELECT payload FROM os_assets WHERE team=$1 AND digest=$2",
            &[&team, &digest],
        )
        .await?
    else {
        return Ok(None);
    };
    let raw: Vec<u8> = row.get(0);
    tokio::task::spawn_blocking(move || -> Result<_, Failure> {
        let pack = match Pack::from_bundle(&raw) {
            Ok(p) if p.digest() == key => p,
            _ => return Ok(None),
        };
        // A corrupt cache entry may still be open in another process. Use a private
        // verified copy for this run without changing a live renderer's directory.
        std::fs::create_dir_all(&root)?;
        let recovery = if path.exists() {
            Some(
                tempfile::Builder::new()
                    .prefix("recovery-")
                    .tempdir_in(&root)?,
            )
        } else {
            None
        };
        let library = recovery.as_ref().map_or(root.as_path(), |t| t.path());
        let saved = pack.install(library)?;
        Ok(Some(Cached {
            asset: Asset::Directory {
                path: library.join(saved),
                digest: key,
            },
            _recovery: recovery,
        }))
    })
    .await?
}
