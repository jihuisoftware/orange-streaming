//! Read the stored bytes without retaining assets on disk, granting a
//! worker lease, or holding the membership lock for the length of a scan.
use crate::{
    assets,
    store::{Api, authorize, read_room},
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use deadpool_postgres::Pool;
use orange_program::team::{
    Role, SCENE_PART, SCENE_TRANSFER_LIMIT,
    package_check::{BookingKey, Outcome, Readiness, Report, Selection, TIMEOUT_SECS},
};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{sync::Semaphore, time::timeout};
use tokio_postgres::Transaction;

const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const STALE: StatusCode = StatusCode::CONFLICT;
static SCANS: Semaphore = Semaphore::const_new(2);

pub async fn handle(
    State(pool): State<Pool>,
    headers: HeaderMap,
    Json(request): Json<Selection>,
) -> Response {
    let result = async {
        let token = assets::token(&headers)?;
        if request.room <= 0 || request.revision <= 0 || request.team <= 0 {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        timeout(
            Duration::from_secs(TIMEOUT_SECS),
            verify(&pool, token, request),
        )
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    }
    .await;
    let response = match result {
        Ok(report) => Json(report).into_response(),
        Err(status) => status.into_response(),
    };
    ([(header::CACHE_CONTROL, "no-store")], response).into_response()
}

// A new transaction is required here. A membership change committed
// during the scan would be invisible to the package snapshot.
async fn access(pool: &Pool, token: &str, r: Selection, finish: bool) -> Api<Option<Readiness>> {
    let mut db = pool.get().await.map_err(|_| DB)?;
    let tx = db.transaction().await.map_err(|_| DB)?;
    let (team, _, member) = authorize(&tx, token, false).await?;
    if member.role == Role::Viewer {
        return Err(StatusCode::FORBIDDEN);
    }
    if team != r.team {
        return Err(StatusCode::NOT_FOUND);
    }
    let result = if let Some(key) = r.booking {
        booked(&tx, r, key).await?;
        if finish {
            let report =
                crate::schedule::preflight::booked_readiness(&tx, team, r.room, key.id).await?;
            // A worker may claim the show while we check capabilities.
            booked(&tx, r, key).await?;
            Some(report)
        } else {
            None
        }
    } else {
        let row = tx
            .query_opt(
                "SELECT revision FROM os_rooms WHERE team=$1 AND id=$2",
                &[&team, &r.room],
            )
            .await
            .map_err(|_| DB)?
            .ok_or(StatusCode::NOT_FOUND)?;
        if row.get::<_, i64>(0) != r.revision {
            return Err(STALE);
        }
        None
    };
    tx.commit().await.map_err(|_| DB)?;
    Ok(result)
}

type Package = (String, i64);
struct Packages {
    primary: Option<Package>,
    backup: Option<Package>,
    actor: Option<Package>,
}

async fn booked(tx: &Transaction<'_>, r: Selection, key: BookingKey) -> Api<Packages> {
    // The mutable room may now refer to a completely different programme.
    // Do not substitute its current assets, even if a frozen package is missing.
    let row=tx.query_opt(
        "SELECT s.route,s.revision,s.time_revision,s.starts,s.ends,
         s.state='queued' AND s.attempts=0 AND s.ends>floor(extract(epoch FROM clock_timestamp())) AS waiting,
         s.scene_digest,p.bytes AS primary_size,s.backup_digest,b.bytes AS backup_size,
         s.asset_digest,a.bytes::bigint AS actor_size
         FROM os_schedules s
         LEFT JOIN os_scenes p ON p.team=s.team AND p.digest=s.scene_digest
         LEFT JOIN os_scenes b ON b.team=s.team AND b.digest=s.backup_digest
         LEFT JOIN os_assets a ON a.team=s.team AND a.digest=s.asset_digest
         WHERE s.team=$1 AND s.room=$2 AND s.id=$3",
        &[&r.team,&r.room,&key.id]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
    if !row.get::<_, bool>("waiting")
        || row.get::<_, i64>("revision") != r.revision
        || key.route != row.get::<_, i64>("route")
        || key.time_revision != row.get::<_, i64>("time_revision")
        || key.starts != row.get::<_, i64>("starts")
        || key.ends != row.get::<_, i64>("ends")
    {
        return Err(STALE);
    }
    let package = |digest: &str, size: &str| {
        row.get::<_, Option<String>>(digest)
            .map(|d| (d, row.get::<_, Option<i64>>(size).unwrap_or(0)))
    };
    Ok(Packages {
        primary: package("scene_digest", "primary_size"),
        backup: package("backup_digest", "backup_size"),
        actor: package("asset_digest", "actor_size"),
    })
}

struct Scan<'a> {
    pool: &'a Pool,
    token: &'a str,
    request: Selection,
}

impl Scan<'_> {
    async fn scene(&self, tx: &Transaction<'_>, v: Option<&Package>) -> Api<Option<Outcome>> {
        let Some((digest, bytes)) = v else {
            return Ok(None);
        };
        if !assets::valid(digest) || !(1..=SCENE_TRANSFER_LIMIT).contains(&(*bytes as u64)) {
            return Ok(Some(Outcome::InvalidMetadata));
        }
        let mut hash = Sha256::new();
        let mut left = *bytes as u64;
        let mut part = 0i32;
        loop {
            // Four one-MiB chunks per page, including the short last part.
            // The extra row check also rejects trailing chunks.
            if part > 0 && part % 32 == 0 {
                access(self.pool, self.token, self.request, false).await?;
            }
            let rows = tx
                .query(
                    "SELECT part,payload FROM os_scene_chunks
                WHERE team=$1 AND digest=$2 AND part >= $3 ORDER BY part LIMIT 4",
                    &[&self.request.team, digest, &part],
                )
                .await
                .map_err(|_| DB)?;
            let last = rows.len() < 4;
            for row in &rows {
                let len = row.get::<_, &[u8]>(1).len() as u64;
                if left == 0 || row.get::<_, i32>(0) != part || len != left.min(SCENE_PART as u64) {
                    return Ok(Some(Outcome::Incomplete));
                }
                left -= len;
                part += 1;
            }
            if last && left != 0 {
                return Ok(Some(Outcome::Incomplete));
            }
            // Decouple hashing from the async lease and heartbeat tasks.
            hash = tokio::task::spawn_blocking(move || {
                for row in rows {
                    hash.update(row.get::<_, &[u8]>(1));
                }
                hash
            })
            .await
            .map_err(|_| DB)?;
            if last {
                break;
            }
        }
        Ok(Some(if format!("{:x}", hash.finalize()) == *digest {
            Outcome::Verified
        } else {
            Outcome::Mismatch
        }))
    }

    async fn actor(&self, tx: &Transaction<'_>, v: Option<&Package>) -> Api<Option<Outcome>> {
        let Some((digest, bytes)) = v else {
            return Ok(None);
        };
        if !assets::valid(digest) || !(1..=orange_avatar::BUNDLE_LIMIT).contains(&(*bytes as usize))
        {
            return Ok(Some(Outcome::InvalidMetadata));
        }
        // Pack::digest hashes the canonical bundle bytes as stored. The
        // single bytea never needs to traverse the database connection.
        let row = tx
            .query_opt(
                "SELECT octet_length(payload),encode(sha256(payload),'hex')
            FROM os_assets WHERE team=$1 AND digest=$2",
                &[&self.request.team, digest],
            )
            .await
            .map_err(|_| DB)?;
        Ok(Some(match row {
            Some(row) if row.get::<_, i32>(0) as i64 == *bytes => {
                if row.get::<_, &str>(1) == *digest {
                    Outcome::Verified
                } else {
                    Outcome::Mismatch
                }
            }
            _ => Outcome::Incomplete,
        }))
    }
}

async fn verify(pool: &Pool, token: &str, request: Selection) -> Api<Report> {
    access(pool, token, request, false).await?;
    let _slot = SCANS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let scan = Scan {
        pool,
        token,
        request,
    };
    let mut db = pool.get().await.map_err(|_| DB)?;
    let tx = db.transaction().await.map_err(|_| DB)?;
    tx.batch_execute("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .await
        .map_err(|_| DB)?;
    let packages = if let Some(key) = request.booking {
        booked(&tx, request, key).await?
    } else {
        let room = read_room(&tx, request.team, request.room).await?;
        if room.revision != request.revision {
            return Err(STALE);
        }
        if room.scene.is_none() && room.backup.is_none() && room.asset.is_none() {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        Packages {
            primary: room.scene.map(|s| (s.digest, s.bytes)),
            backup: room.backup.map(|s| (s.digest, s.bytes)),
            actor: room.asset.map(|a| (a.digest, i64::from(a.bytes))),
        }
    };
    let checked_at = tx
        .query_one(
            "SELECT floor(extract(epoch FROM transaction_timestamp()))::bigint",
            &[],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    let primary = scan.scene(&tx, packages.primary.as_ref()).await?;
    let backup = scan.scene(&tx, packages.backup.as_ref()).await?;
    let actor = scan.actor(&tx, packages.actor.as_ref()).await?;
    tx.commit().await.map_err(|_| DB)?;
    drop(db);
    let readiness = access(pool, token, request, true).await?;
    Ok(Report {
        selection: request,
        readiness,
        checked_at,
        primary,
        backup,
        actor,
    })
}
