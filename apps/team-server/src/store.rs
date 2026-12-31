use axum::http::StatusCode;
use deadpool_postgres::{Manager, Pool};
use orange_program::team::*;
use postgres_native_tls::MakeTlsConnector;
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use std::{error::Error, fmt::Write, time::Duration};
use tokio_postgres::{
    Config, Row, Transaction,
    config::{Host, SslMode},
};

type Failure = Box<dyn Error + Send + Sync>;
pub type Api<T> = Result<T, StatusCode>;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

pub mod database;

fn pool(dsn: &str) -> Result<Pool, Failure> {
    let mut cfg: Config = dsn.parse().map_err(|_| "invalid ORANGE_DATABASE_URL")?;
    let local = !cfg.get_hosts().is_empty()
        && cfg.get_hosts().iter().all(|host| match host {
            Host::Tcp(name) => {
                name == "localhost"
                    || name
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            }
            #[cfg(unix)]
            Host::Unix(_) => false,
        });
    if !local && cfg.get_ssl_mode() != SslMode::Require {
        return Err("remote PostgreSQL requires sslmode=require and a trusted certificate".into());
    }
    cfg.connect_timeout(Duration::from_secs(5));
    cfg.options("-c statement_timeout=8000 -c lock_timeout=4000 -c idle_in_transaction_session_timeout=10000");
    let tls = MakeTlsConnector::new(native_tls::TlsConnector::new()?);
    Ok(Pool::builder(Manager::new(cfg, tls)).max_size(12).build()?)
}

const MIGRATIONS: [&str; orange_program::team::DATABASE_SCHEMA] = [
    include_str!("schema.sql"),
    include_str!("schedules.sql"),
    include_str!("usage.sql"),
    include_str!("audience.sql"),
    include_str!("viewing.sql"),
    include_str!("assets.sql"),
    include_str!("nodes.sql"),
    include_str!("presenters.sql"),
    include_str!("preview.sql"),
    include_str!("scenes.sql"),
    include_str!("scene_switch.sql"),
    include_str!("capture.sql"),
    include_str!("publishing_lease.sql"),
    include_str!("usage_integrity.sql"),
    include_str!("process_minutes.sql"),
    include_str!("output_minutes.sql"),
    include_str!("model_checks.sql"),
    include_str!("model_dispatch.sql"),
    include_str!("node_transfers.sql"),
    include_str!("recovery.sql"),
    include_str!("shortlist.sql"),
    include_str!("replies.sql"),
    include_str!("answers.sql"),
    include_str!("answer_silence.sql"),
    include_str!("alerts.sql"),
    include_str!("schedule_time.sql"),
    include_str!("audio_alerts.sql"),
    include_str!("transfer_capacity.sql"),
];

pub async fn open(dsn: &str) -> Result<Pool, Failure> {
    let pool = pool(dsn)?;
    database::upgrade(&pool, None).await?;
    Ok(pool)
}
pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 120 && !name.chars().any(char::is_control)
}
async fn issue(tx: &Transaction<'_>, team: i64, name: &str, role: Role) -> Api<Issued> {
    if !valid_name(name) {
        return Err(BAD);
    }
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes).map_err(|_| DB)?;
    let mut token = String::with_capacity(64);
    for b in bytes {
        write!(&mut token, "{b:02x}").unwrap();
    }
    let digest = Sha256::digest(token.as_bytes()).to_vec();
    let row = tx
        .query_one(
            "INSERT INTO os_members(team,name,role,token_hash) VALUES($1,$2,$3,$4) RETURNING id",
            &[&team, &name.trim(), &role.key(), &digest],
        )
        .await
        .map_err(|e| {
            if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
                StatusCode::CONFLICT
            } else {
                DB
            }
        })?;
    Ok(Issued {
        id: row.get(0),
        token,
    })
}
pub async fn create_team(pool: &Pool, name: &str, admin: &str) -> Result<Issued, Failure> {
    if !valid_name(name) || !valid_name(admin) {
        return Err("invalid team or administrator name".into());
    }
    let mut conn = pool.get().await?;
    let tx = conn.transaction().await?;
    let team: i64 = tx
        .query_one(
            "INSERT INTO os_teams(name) VALUES($1) RETURNING id",
            &[&name.trim()],
        )
        .await?
        .get(0);
    let member = issue(&tx, team, admin, Role::Admin)
        .await
        .map_err(|_| "cannot create administrator")?;
    audit(&tx, team, member.id, "team_created", team, "")
        .await
        .map_err(|_| "cannot record team creation")?;
    tx.commit().await?;
    Ok(member)
}
pub(crate) async fn audit(
    tx: &Transaction<'_>,
    team: i64,
    member: i64,
    action: &str,
    subject: i64,
    detail: &str,
) -> Api<()> {
    tx.execute(
        "INSERT INTO os_events(team,member,action,subject,detail) VALUES($1,$2,$3,$4,$5)",
        &[&team, &member, &action, &subject, &detail],
    )
    .await
    .map_err(|_| DB)?;
    Ok(())
}
fn member(r: &Row) -> Api<Member> {
    let role = match r.get::<_, &str>("role") {
        "admin" => Role::Admin,
        "operator" => Role::Operator,
        "viewer" => Role::Viewer,
        _ => return Err(DB),
    };
    Ok(Member {
        id: r.get("id"),
        name: r.get("name"),
        active: r.get("active"),
        role,
    })
}
fn room(r: Row) -> Api<Room> {
    let meta = |column: &str| -> Api<Option<SceneVersion>> {
        r.get::<_, Option<&str>>(column)
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| DB)
    };
    Ok(Room {
        scene: meta("scene_info")?,
        backup: meta("backup_info")?,
        asset: if r.get::<_, Option<String>>("digest").is_some() {
            Some(crate::assets::version(&r))
        } else {
            None
        },
        id: r.get("id"),
        revision: r.get("revision"),
        draft: Draft {
            title: r.get("title"),
            opening: r.get("opening"),
            rundown: serde_json::from_str(r.get("sheet")).map_err(|_| DB)?,
        },
    })
}
pub(crate) async fn read_room(tx: &Transaction<'_>, team: i64, id: i64) -> Api<Room> {
    let row = tx
        .query_opt(
            "SELECT r.id,r.revision,r.title,r.opening,r.rundown::text AS sheet,a.digest,a.asset_id,a.version,a.name,a.attribution,a.format,a.bytes,row_to_json(p)::text AS scene_info,row_to_json(b)::text AS backup_info
             FROM os_rooms r LEFT JOIN os_scenes p ON p.team=r.team AND p.digest=r.scene_digest
             LEFT JOIN os_scenes b ON b.team=r.team AND b.digest=r.backup_digest LEFT JOIN os_assets a ON a.team=r.team AND a.digest=r.asset_digest WHERE r.team=$1 AND r.id=$2",
            &[&team, &id],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    room(row)
}
pub(crate) async fn authorize(
    tx: &Transaction<'_>,
    token: &str,
    writes: bool,
) -> Api<(i64, String, Member)> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let digest = Sha256::digest(token.as_bytes()).to_vec();
    let team: i64 = tx
        .query_opt(
            "SELECT team FROM os_members WHERE token_hash=$1 AND active",
            &[&digest],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::UNAUTHORIZED)?
        .get(0);
    // Re-read the membership after taking the team lock. A concurrent revocation is then
    // ordered before or after this entire operation, including its event and response data.
    let lock = if writes {
        "SELECT name FROM os_teams WHERE id=$1 FOR UPDATE"
    } else {
        "SELECT name FROM os_teams WHERE id=$1 FOR SHARE"
    };
    let name: String = tx.query_one(lock, &[&team]).await.map_err(|_| DB)?.get(0);
    let user = member(
        &tx.query_opt(
            "SELECT id,name,role,active FROM os_members WHERE team=$1 AND token_hash=$2 AND active",
            &[&team, &digest],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::UNAUTHORIZED)?,
    )?;
    Ok((team, name, user))
}
pub async fn execute(pool: &Pool, token: &str, op: Action) -> Api<Reply> {
    let mut conn = pool.get().await.map_err(|_| DB)?;
    let tx = conn.transaction().await.map_err(|_| DB)?;
    // A maintenance preview compares several routes. Observe registrations,
    // bookings and policy in the same snapshot without changing claim isolation.
    if matches!(&op, Action::NodeImpact { .. }) {
        tx.batch_execute("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .await
            .map_err(|_| DB)?;
    }
    let (team, name, user) = authorize(&tx, token, op.changes_data()).await?;
    let allowed = match op.permission() {
        Role::Viewer => true,
        Role::Operator => user.role != Role::Viewer,
        Role::Admin => user.role == Role::Admin,
    };
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    if matches!(&op, Action::NodeImpact { .. }) {
        // A revocation can commit while authorize waits for the team lock.
        // Under repeatable read a plain second SELECT would still see the
        // old role. A locking read rejects a concurrently replaced row.
        tx.query_opt(
            "SELECT id FROM os_members WHERE team=$1 AND id=$2 AND active AND role='admin' FOR SHARE",
            &[&team,&user.id],
        ).await.map_err(|e| if e.code()==Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE){
            StatusCode::FORBIDDEN
        } else {DB})?.ok_or(StatusCode::FORBIDDEN)?;
    }
    let reply = match op {
        Action::Alerts { filter, before } => {
            Reply::Alerts(crate::alerts::read(&tx, team, &user, filter, before).await?)
        }
        Action::AcknowledgeAlert { id } => {
            crate::alerts::acknowledge(&tx, team, user.id, id).await?;
            Reply::AlertAcknowledged { id }
        }
        Action::Multiview { after, cursors } => Reply::Multiview(
            crate::control::multiview::read(&tx, team, &user, after, &cursors).await?,
        ),
        Action::Preview {
            id,
            generation,
            canvas,
            after,
        } => Reply::Preview(crate::preview::read(&tx, team, id, generation, canvas, after).await?),
        Action::Scenes { after } => crate::scenes::list(&tx, team, &after).await?,
        Action::ChooseScenes {
            id,
            revision,
            scene,
            backup,
        } => {
            crate::scenes::choose(
                &tx,
                team,
                user.id,
                id,
                revision,
                scene.as_deref(),
                backup.as_deref(),
            )
            .await?;
            Reply::ScenesChosen(read_room(&tx, team, id).await?)
        }
        Action::Assets { after } => crate::assets::list(&tx, team, &after).await?,
        Action::ChooseAsset {
            id,
            revision,
            digest,
        } => {
            crate::assets::choose(&tx, team, user.id, id, revision, digest.as_deref()).await?;
            Reply::AssetChosen(read_room(&tx, team, id).await?)
        }
        Action::ViewerCheck {
            id,
            generation,
            check,
            recognition,
        } => {
            crate::viewing::save(&tx, team, user.id, id, generation, &check, recognition).await?;
            Reply::Console(crate::control::console(&tx, team, id).await?)
        }
        Action::Audience {
            show,
            generation,
            operation,
        } => {
            crate::audience::operate(&tx, team, user.id, show, generation, operation).await?;
            Reply::Console(crate::control::console(&tx, team, show).await?)
        }
        Action::Console { id } => Reply::Console(crate::control::console(&tx, team, id).await?),
        Action::LiveCue {
            id,
            generation,
            request_id,
            cue,
        } => {
            crate::control::enqueue(&tx, team, user.id, id, generation, &request_id, &cue).await?;
            Reply::CueQueued(crate::control::console(&tx, team, id).await?)
        }
        Action::Usage {
            month,
            room,
            after,
            comparison,
        } => Reply::Usage(crate::billing::report(&tx, team, month, room, after, comparison).await?),
        Action::UsageDetail { id } => Reply::UsageDetail {
            id,
            generations: crate::billing::detail(&tx, team, id).await?,
        },
        Action::SetUsagePolicy { revision, policy } => {
            crate::billing::set_policy(&tx, team, user.id, revision, &policy).await?;
            Reply::UsagePolicySaved
        }
        Action::AnswerHistory {
            id,
            generation,
            before,
        } => Reply::AnswerHistory(
            crate::control::answers::page(&tx, team, id, generation, before).await?,
        ),
        Action::Runs { id } => crate::schedule::runs(&tx, team, id).await?,
        Action::SetCapacity { limit, room } => {
            crate::schedule::capacity(&tx, team, user.id, limit).await?;
            Reply::Calendar(crate::schedule::calendar(&tx, team, room).await?)
        }
        Action::NodeImpact {
            room,
            node,
            revision,
        } => Reply::NodeImpact(
            crate::schedule::maintenance::inspect(&tx, team, room, node, revision).await?,
        ),
        Action::SetNodeDrain {
            room,
            node,
            revision,
            drain,
        } => {
            crate::nodes::drain(&tx, team, user.id, room, node, revision, drain).await?;
            Reply::Calendar(crate::schedule::calendar(&tx, team, room).await?)
        }
        Action::BrowseCalendar { room, page } => {
            Reply::Calendar(crate::schedule::browse(&tx, team, room, page).await?)
        }
        Action::Reschedule {
            id,
            expected,
            start,
        } => Reply::Booking(
            crate::schedule::retime::apply(&tx, team, user.id, id, expected, start).await?,
        ),
        Action::Calendar { room } => {
            Reply::Calendar(crate::schedule::calendar(&tx, team, room).await?)
        }
        Action::CheckBooking { check } => {
            Reply::BookingCheck(crate::schedule::preflight::inspect(&tx, team, check).await?)
        }
        Action::TransferOptions { id, generation } => Reply::TransferOptions(
            crate::schedule::transfer::options(&tx, team, id, generation).await?,
        ),
        Action::TransferShow { request } => Reply::TransferStatus(
            crate::schedule::transfer::request(&tx, team, user.id, request).await?,
        ),
        Action::CancelTransfer {
            id,
            generation,
            transfer,
        } => Reply::TransferStatus(
            crate::schedule::transfer::cancel(&tx, team, user.id, id, generation, transfer).await?,
        ),
        Action::CheckSeries { plan } => {
            Reply::SeriesCheck(crate::schedule::series::inspect(&tx, team, plan).await?)
        }
        Action::BookSeries { plan, request_id } => Reply::SeriesBooked(
            crate::schedule::series::book(&tx, team, user.id, plan, &request_id).await?,
        ),
        Action::Book { booking } => {
            Reply::Booking(crate::schedule::book(&tx, team, user.id, booking).await?)
        }
        Action::StopBooking { id, expected } => {
            Reply::Booking(crate::schedule::stop(&tx, team, user.id, id, expected).await?)
        }
        Action::Workspace => {
            let rooms = tx
                .query(
                    "SELECT id,title,revision FROM os_rooms WHERE team=$1 ORDER BY id",
                    &[&team],
                )
                .await
                .map_err(|_| DB)?
                .iter()
                .map(|r| RoomSummary {
                    id: r.get(0),
                    title: r.get(1),
                    revision: r.get(2),
                })
                .collect();
            Reply::Workspace(Workspace {
                id: team,
                name,
                member: user,
                rooms,
            })
        }
        Action::ProgrammeVersions { room, before } => Reply::ProgrammeVersions(
            crate::schedule::versions::list(&tx, team, room, before).await?,
        ),
        Action::ProgrammeVersion { room, show } => {
            Reply::ProgrammeVersion(crate::schedule::versions::get(&tx, team, room, show).await?)
        }
        Action::Room { id } => Reply::Room(read_room(&tx, team, id).await?),
        Action::CreateRoom { request_id, draft } => {
            if !draft.validate()
                || request_id.len() != 32
                || !request_id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(BAD);
            }
            let hash = Sha256::digest(serde_json::to_vec(&draft).map_err(|_| BAD)?).to_vec();
            let previous=tx.query_opt(
                "SELECT id,request_hash FROM os_rooms WHERE team=$1 AND created_by=$2 AND request_id=$3",
                &[&team,&user.id,&request_id],
            ).await.map_err(|_|DB)?;
            let id = if let Some(row) = previous {
                if row.get::<_, Vec<u8>>(1) != hash {
                    return Err(StatusCode::CONFLICT);
                }
                row.get(0)
            } else {
                let sheet = serde_json::to_string(&draft.rundown).map_err(|_| BAD)?;
                let row=tx.query_one(
                    "INSERT INTO os_rooms(team,title,opening,rundown,created_by,request_id,request_hash)
                     VALUES($1,$2,$3,$4::text::jsonb,$5,$6,$7) RETURNING id",
                    &[&team,&draft.title.trim(),&draft.opening,&sheet,&user.id,&request_id,&hash],
                ).await.map_err(|_|DB)?;
                let id = row.get(0);
                audit(&tx, team, user.id, "room_created", id, "1").await?;
                id
            };
            Reply::Room(read_room(&tx, team, id).await?)
        }
        Action::UpdateRoom { id, change } => {
            let draft = change.draft;
            if !draft.validate() {
                return Err(BAD);
            }
            let current = read_room(&tx, team, id).await?;
            if current.revision != change.revision {
                return Err(StatusCode::CONFLICT);
            }
            let sheet = serde_json::to_string(&draft.rundown).map_err(|_| BAD)?;
            tx.execute(
                "UPDATE os_rooms SET title=$3,opening=$4,rundown=$5::text::jsonb,revision=revision+1
                 WHERE team=$1 AND id=$2",
                &[&team,&id,&draft.title.trim(),&draft.opening,&sheet],
            ).await.map_err(|_|DB)?;
            audit(
                &tx,
                team,
                user.id,
                "room_updated",
                id,
                &(current.revision + 1).to_string(),
            )
            .await?;
            Reply::Room(read_room(&tx, team, id).await?)
        }
        Action::Members => {
            let rows = tx
                .query(
                    "SELECT id,name,role,active FROM os_members WHERE team=$1 ORDER BY id",
                    &[&team],
                )
                .await
                .map_err(|_| DB)?;
            Reply::Members(rows.iter().map(member).collect::<Api<_>>()?)
        }
        Action::Invite { invite } => {
            let new = issue(&tx, team, &invite.name, invite.role).await?;
            audit(
                &tx,
                team,
                user.id,
                "member_invited",
                new.id,
                invite.role.key(),
            )
            .await?;
            Reply::Issued(new)
        }
        Action::ChangeMember { id, change } => {
            let target = member(
                &tx.query_opt(
                    "SELECT id,name,role,active FROM os_members WHERE team=$1 AND id=$2",
                    &[&team, &id],
                )
                .await
                .map_err(|_| DB)?
                .ok_or(StatusCode::NOT_FOUND)?,
            )?;
            if !target.active {
                return Err(StatusCode::CONFLICT);
            }
            if target.role == Role::Admin && (!change.active || change.role != Role::Admin) {
                let admins: i64 = tx
                    .query_one(
                        "SELECT count(*) FROM os_members WHERE team=$1 AND role='admin' AND active",
                        &[&team],
                    )
                    .await
                    .map_err(|_| DB)?
                    .get(0);
                if admins == 1 {
                    return Err(StatusCode::CONFLICT);
                }
            }
            tx.execute(
                "UPDATE os_members SET role=$3,active=$4,token_hash=CASE WHEN $4 THEN token_hash ELSE NULL END
                 WHERE team=$1 AND id=$2",
                &[&team,&id,&change.role.key(),&change.active],
            ).await.map_err(|_|DB)?;
            // A later promotion cannot revive a draft written before
            // the author lost permission to operate the show.
            if !change.active || change.role == Role::Viewer {
                tx.execute("DELETE FROM os_chat_reply_drafts WHERE author=$1", &[&id])
                    .await
                    .map_err(|_| DB)?;
            }
            audit(
                &tx,
                team,
                user.id,
                if change.active {
                    "role_changed"
                } else {
                    "member_revoked"
                },
                id,
                &format!(
                    "{} → {}",
                    target.role.key(),
                    if change.active {
                        change.role.key()
                    } else {
                        "revoked"
                    }
                ),
            )
            .await?;
            Reply::Updated
        }
        Action::Events { after } => {
            if after < 0 {
                return Err(BAD);
            }
            let rows=tx.query(
                "SELECT sequence,to_char(at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                        member,action,subject,detail FROM os_events
                 WHERE team=$1 AND sequence>$2 ORDER BY sequence LIMIT 200",
                &[&team,&after],
            ).await.map_err(|_|DB)?;
            Reply::Events(
                rows.iter()
                    .map(|r| Event {
                        sequence: r.get(0),
                        at: r.get(1),
                        member: r.get(2),
                        action: r.get(3),
                        subject: r.get(4),
                        detail: r.get(5),
                    })
                    .collect(),
            )
        }
    };
    tx.commit().await.map_err(|_| DB)?;
    Ok(reply)
}
