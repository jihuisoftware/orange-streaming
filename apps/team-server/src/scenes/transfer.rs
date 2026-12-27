//! Process-local upload staging. Files are anonymous and never become
//! library entries until the ordinary validation and transaction succeed.
use super::*;
use axum::Extension;
use orange_program::team::{SceneReceipt, UPLOAD_ID, UPLOAD_OPERATION, UPLOAD_SIZE};
use std::{
    collections::HashMap,
    fs::File,
    io::{Seek, SeekFrom, Write},
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::{Mutex as Job, OwnedMutexGuard};

const IDLE: Duration = Duration::from_secs(600);
const BUSY: StatusCode = StatusCode::TOO_MANY_REQUESTS;
const CONFLICT: StatusCode = StatusCode::CONFLICT;

#[derive(Clone, Hash, PartialEq, Eq)]
struct Owner {
    team: i64,
    member: i64,
    digest: String,
    id: String,
}

struct Stage {
    file: Option<File>,
    size: u64,
    next: u64,
    hash: Sha256,
    last: Instant,
}

impl Stage {
    fn append(&mut self, at: u64, data: &[u8]) -> Api<u64> {
        if self.next != at
            || at >= self.size
            || data.len() as u64 != (self.size - at).min(CHUNK as u64)
        {
            return Err(CONFLICT);
        }
        if self.file.is_none() {
            self.file = Some(tempfile::tempfile().map_err(|_| DB)?);
        }
        let file = self.file.as_mut().ok_or(DB)?;
        // An interrupted disk write must be retried at the last acknowledged byte.
        file.seek(SeekFrom::Start(at))
            .and_then(|_| file.write_all(data))
            .map_err(|_| DB)?;
        self.hash.update(data);
        self.next += data.len() as u64;
        self.last = Instant::now();
        Ok(self.next)
    }
}

#[derive(Default)]
pub(crate) struct Registry(Mutex<HashMap<Owner, Arc<Job<Stage>>>>);

impl Registry {
    pub(crate) fn start() -> Arc<Self> {
        let registry = Arc::new(Self::default());
        let weak = Arc::downgrade(&registry);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(registry) = weak.upgrade() else {
                    break;
                };
                registry.expire();
            }
        });
        registry
    }
    fn expire(&self) {
        if let Ok(mut map) = self.0.lock() {
            map.retain(|_, v| match v.try_lock() {
                Ok(s) => s.last.elapsed() < IDLE,
                Err(_) => true,
            });
        }
    }
    fn stage(&self, owner: &Owner, size: u64, create: bool) -> Api<OwnedMutexGuard<Stage>> {
        let mut jobs = self.0.lock().map_err(|_| DB)?;
        if !jobs.contains_key(owner) {
            if !create {
                return Err(CONFLICT);
            }
            if jobs.len() >= 4
                || jobs
                    .keys()
                    .filter(|k| k.team == owner.team && k.member == owner.member)
                    .count()
                    >= 2
            {
                return Err(BUSY);
            }
            jobs.insert(
                owner.clone(),
                Arc::new(Job::new(Stage {
                    file: None,
                    size,
                    next: 0,
                    hash: Sha256::new(),
                    last: Instant::now(),
                })),
            );
        }
        let mut staged = jobs
            .get(owner)
            .ok_or(DB)?
            .clone()
            .try_lock_owned()
            .map_err(|_| BUSY)?;
        if staged.size != size {
            return Err(CONFLICT);
        }
        staged.last = Instant::now();
        Ok(staged)
    }
    fn remove(&self, owner: &Owner) -> Api<()> {
        self.0.lock().map_err(|_| DB)?.remove(owner);
        Ok(())
    }
}

fn field<'a>(h: &'a HeaderMap, name: &str) -> Api<&'a str> {
    let mut values = h.get_all(name).iter();
    let value = values.next().ok_or(BAD)?.to_str().map_err(|_| BAD)?;
    if values.next().is_some() {
        return Err(BAD);
    }
    Ok(value)
}

async fn existing(pool: &Pool, owner: &Owner) -> Api<Option<SceneVersion>> {
    let row = pool
        .get()
        .await
        .map_err(|_| DB)?
        .query_opt(
            "SELECT row_to_json(p)::text FROM os_scenes p WHERE team=$1 AND digest=$2",
            &[&owner.team, &owner.digest],
        )
        .await
        .map_err(|_| DB)?;
    row.map(|r| serde_json::from_str(r.get(0)).map_err(|_| DB))
        .transpose()
}

pub(crate) async fn handle(
    State(pool): State<Pool>,
    Extension(registry): Extension<Arc<Registry>>,
    Path(digest): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Api<Response> {
    let key = token(&headers)?;
    if !valid(&digest) {
        return Err(BAD);
    }
    let (team, user) = match member(&pool, key, true).await {
        Err(StatusCode::FORBIDDEN) => {
            crate::discard_viewer_upload(&headers, body).await;
            return Err(StatusCode::FORBIDDEN);
        }
        result => result?,
    };
    let id = field(&headers, UPLOAD_ID)?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let total = field(&headers, UPLOAD_SIZE)?
        .parse::<u64>()
        .map_err(|_| BAD)?;
    if total == 0 || total > SCENE_TRANSFER_LIMIT {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let op = field(&headers, UPLOAD_OPERATION)?;
    let owner = Owner {
        team,
        member: user,
        digest,
        id: id.into(),
    };
    let reply = |offset, published| -> Api<Response> {
        Ok((
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(SceneReceipt {
                id: id.into(),
                total,
                offset,
                published,
            }),
        )
            .into_response())
    };
    if op != "part" {
        if !matches!(op, "open" | "finish" | "discard") {
            return Err(BAD);
        }
        timeout(Duration::from_secs(5), axum::body::to_bytes(body, 0))
            .await
            .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
            .map_err(|_| BAD)?;
        if op == "discard" {
            // Never detach a job while its file is being changed or committed.
            match registry.stage(&owner, total, false) {
                Ok(_guard) => registry.remove(&owner)?,
                Err(CONFLICT) => (),
                Err(status) => return Err(status),
            }
            return reply(0, None);
        }
        if let Some(meta) = existing(&pool, &owner).await? {
            if meta.bytes != total as i64 {
                return Err(CONFLICT);
            }
            if let Ok(_guard) = registry.stage(&owner, total, false) {
                registry.remove(&owner)?;
            }
            return reply(total, Some(meta));
        }
        if op == "open" {
            registry.expire();
            let offset = match registry.stage(&owner, total, false) {
                Ok(stage) => stage.next,
                Err(CONFLICT) => 0,
                Err(error) => return Err(error),
            };
            return reply(offset, None);
        }
        let slot = TRANSFERS.try_acquire().map_err(|_| BUSY)?;
        let stage = registry.stage(&owner, total, false)?;
        if stage.next != total {
            return Err(CONFLICT);
        }
        if format!("{:x}", stage.hash.clone().finalize()) != owner.digest {
            registry.remove(&owner)?;
            return Err(BAD);
        }
        let file = stage
            .file
            .as_ref()
            .ok_or(CONFLICT)?
            .try_clone()
            .map_err(|_| DB)?;
        let secret = key.to_owned();
        // A lost final HTTP response must not race a second validator over
        // a shared file cursor. A new open can recover the committed receipt.
        let result = tokio::spawn(async move {
            let _slot = slot;
            let _guard = stage;
            let result = match validate(file, owner.digest.clone(), total).await {
                Ok((file, meta)) => publish(&pool, &secret, team, user, file, meta).await,
                Err(status) => Err(status),
            };
            if !matches!(result, Err(DB)) {
                registry.remove(&owner)?;
            }
            result
        })
        .await
        .map_err(|_| DB)??;
        return reply(total, Some(result.0));
    }

    if field(&headers, "content-type")? != SCENE_MIME {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let content = field(&headers, "content-range")?;
    let start = content
        .strip_prefix("bytes ")
        .and_then(|v| v.split_once('-'))
        .and_then(|(n, _)| n.parse::<u64>().ok())
        .ok_or(BAD)?;
    if start >= total || !start.is_multiple_of(CHUNK as u64) {
        return Err(BAD);
    }
    let length = (total - start).min(CHUNK as u64);
    if content != format!("bytes {start}-{}/{total}", start + length - 1) {
        return Err(BAD);
    }
    let _slot = TRANSFERS.try_acquire().map_err(|_| BUSY)?;
    let data = timeout(
        Duration::from_secs(120),
        axum::body::to_bytes(body, length as usize),
    )
    .await
    .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    .map_err(|_| BAD)?;
    if data.len() as u64 != length {
        return Err(BAD);
    }
    let mut stage = registry.stage(&owner, total, start == 0)?;
    let offset = tokio::task::spawn_blocking(move || stage.append(start, &data))
        .await
        .map_err(|_| DB)??;
    reply(offset, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn owner(member: i64, n: u32) -> Owner {
        Owner {
            team: 1,
            member,
            digest: "a".repeat(64),
            id: format!("{n:032x}"),
        }
    }

    #[test]
    fn incomplete_parts_never_move_the_cursor_or_expire_during_a_write() {
        let registry = Registry::default();
        let id = owner(2, 1);
        let mut file = registry.stage(&id, 11, true).unwrap();
        assert!(registry.stage(&id, 11, false).is_err());
        assert_eq!(file.append(0, b"short"), Err(CONFLICT));
        assert_eq!(file.append(1, b"not aligned"), Err(CONFLICT));
        assert_eq!(file.next, 0);
        assert_eq!(file.append(0, b"hello world"), Ok(11));
        assert_eq!(file.append(0, b"hello world"), Err(CONFLICT));
        file.last = Instant::now() - IDLE;
        registry.expire();
        drop(file);
        assert!(registry.stage(&id, 10, false).is_err());
        registry.expire();
        assert!(registry.stage(&id, 11, false).is_err());
    }

    #[test]
    fn ownership_and_slot_limits_are_independent_of_open_http_connections() {
        let registry = Registry::default();
        for member in [1, 2] {
            for part in [1, 2] {
                drop(registry.stage(&owner(member, part), 3, true).unwrap());
            }
            assert!(registry.stage(&owner(member, 3), 3, true).is_err());
        }
        assert!(registry.stage(&owner(3, 1), 3, false).is_err());
        assert!(registry.stage(&owner(3, 1), 3, true).is_err());
    }
}
