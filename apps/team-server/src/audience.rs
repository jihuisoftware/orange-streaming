use crate::{
    control,
    store::{Api, audit},
};
use axum::http::StatusCode;
use deadpool_postgres::Pool;
use orange_program::team::{
    AudienceFeed, AudienceOp, Comment, LiveCue, Selection,
    shortlist::{Change, LIMIT, Order, topics},
};
pub use orange_youtube::{Event, Failure, Lease, Page};
use sha2::{Digest, Sha256};
use tokio_postgres::Transaction;
pub type Error = Box<dyn std::error::Error + Send + Sync>;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
mod recovery;
mod replies;
#[cfg(test)]
mod shortlist_fixture;
const UTC_FMT: &str = "YYYY-MM-DD HH24:MI:SS";

pub async fn feed(tx: &Transaction<'_>, id: i64) -> Api<Option<AudienceFeed>> {
    let source=tx.query_opt(
        "SELECT video,c.state,c.reason,to_char(last_page AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
        coalesce(last_contact>clock_timestamp()-interval '35 seconds',false),received,discarded,gaps,shortlist_revision,s.state
        FROM os_chat_sources c JOIN os_schedules s ON s.id=c.schedule WHERE c.schedule=$1
        AND c.state!='forgotten' AND s.ends>floor(extract(epoch FROM clock_timestamp()))
        AND s.state IN ('queued','starting','sending','stopping')",
        &[&id],
    ).await.map_err(|_|DB)?;
    let Some(r) = source else { return Ok(None) };
    let rows = tx
        .query(
            "SELECT id,author,body,to_char(posted AT TIME ZONE 'UTC',$2),shortlist_rank,author_hash FROM os_chat_messages
         WHERE schedule=$1 AND state='pending' AND posted>=clock_timestamp()-interval '10 minutes'
         ORDER BY shortlist_rank NULLS LAST,id LIMIT 80",
            &[&id, &UTC_FMT],
        )
        .await
        .map_err(|_| DB)?;
    let pending: Vec<Comment> = rows
        .iter()
        .map(|r| Comment {
            id: r.get(0),
            author: r.get(1),
            body: r.get(2),
            posted_utc: r.get(3),
        })
        .collect();
    // Derive both views from exactly the pending rows returned in this
    // response. Legacy rows without account markers stay in the normal queue.
    let collect = |shortlist: bool| {
        topics::group(rows.iter().zip(&pending).filter_map(|(row, comment)| {
            if shortlist && row.get::<_, Option<i16>>(4).is_none() {
                return None;
            }
            let hash = row.get::<_, Option<&[u8]>>(5).filter(|h| h.len() == 32)?;
            Some((comment.id, hash, comment.body.as_str()))
        }))
    };
    let topics = Some(topics::Index {
        pending: collect(false),
        shortlisted: collect(true),
    });
    let selected = tx
        .query(
            "SELECT m.id,q.id,q.state,q.reply_draft,q.reply_author,q.creator,q.reply_finished,
            q.answer_withdrawn,q.answer_silence::text,w.receipt IS NOT NULL
        FROM os_chat_messages m JOIN os_live_cues q ON q.id=m.cue
        LEFT JOIN os_withdrawable_answers w ON w.receipt=q.id AND w.comment=m.id
        WHERE m.schedule=$1 ORDER BY q.id DESC LIMIT 8",
            &[&id],
        )
        .await
        .map_err(|_| DB)?
        .iter()
        .map(|r| Selection {
            withdrawn: r.get(7),
            can_withdraw: r.get(9),
            silence: r
                .get::<_, Option<&str>>(8)
                .and_then(|s| serde_json::from_str(s).ok()),
            operator_reply: r.get::<_, Option<i64>>(3).map(|draft| {
                orange_program::team::replies::Receipt {
                    draft,
                    author: r.get(4),
                    reviewer: r.get(5),
                    finished: r.get(6),
                }
            }),
            comment: r.get(0),
            cue: r.get(1),
            state: r.get(2),
        })
        .collect();
    Ok(Some(AudienceFeed {
        topics,
        replies: replies::read(tx, id).await?,
        shortlist: can_edit(r.get(9), r.get(1)).then(|| Order {
            revision: r.get(8),
            ids: rows
                .iter()
                .filter(|row| row.get::<_, Option<i16>>(4).is_some())
                .map(|row| row.get(0))
                .collect(),
        }),
        video: r.get(0),
        state: r.get(1),
        reason: r.get(2),
        last_page_utc: r.get(3),
        online: r.get(4),
        received: r.get(5),
        discarded: r.get(6),
        gaps: r.get(7),
        pending,
        selected,
    }))
}
fn can_edit(schedule: &str, source: &str) -> bool {
    schedule == "sending" && matches!(source, "live" | "waiting" | "retry" | "paused")
}

// The caller holds the schedule and source locks in collector order.
// Compare the complete visible list as well as the revision. A removal
// or expiry can invalidate the order without an explicit operator edit.
async fn reorder(
    tx: &Transaction<'_>,
    show: i64,
    comment: i64,
    change: Change,
    expected: Order,
    revision: i64,
) -> Api<()> {
    if expected.ids.len() > LIMIT || expected.revision != revision || comment <= 0 {
        return Err(CONFLICT);
    }
    let rows=tx.query("SELECT id,shortlist_rank FROM os_chat_messages
        WHERE schedule=$1 AND state='pending' AND posted>=statement_timestamp()-interval '10 minutes'
        AND (shortlist_rank IS NOT NULL OR id=$2) ORDER BY shortlist_rank NULLS LAST,id FOR UPDATE",
        &[&show,&comment]).await.map_err(|_|DB)?;
    if !rows.iter().any(|r| r.get::<_, i64>(0) == comment) {
        return Err(CONFLICT);
    }
    let mut ids: Vec<i64> = rows
        .iter()
        .filter(|r| r.get::<_, Option<i16>>(1).is_some())
        .map(|r| r.get(0))
        .collect();
    if ids != expected.ids || !change.apply(&mut ids, comment) {
        return Err(CONFLICT);
    }
    tx.execute(
        "UPDATE os_chat_messages SET shortlist_rank=array_position($2::bigint[],id)::smallint
        WHERE schedule=$1 AND state='pending' AND (shortlist_rank IS NOT NULL OR id=$3)",
        &[&show, &ids, &comment],
    )
    .await
    .map_err(|_| DB)?;
    tx.execute(
        "UPDATE os_chat_sources SET shortlist_revision=shortlist_revision+1 WHERE schedule=$1",
        &[&show],
    )
    .await
    .map_err(|_| DB)?;
    Ok(())
}

pub async fn operate(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    show: i64,
    generation: i32,
    op: AudienceOp,
) -> Api<()> {
    let s = tx
        .query_opt(
            "SELECT attempts,state,ends>floor(extract(epoch FROM clock_timestamp())) FROM os_schedules WHERE team=$1 AND id=$2 FOR UPDATE",
            &[&team, &show],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if s.get::<_, i32>(0) != generation {
        return Err(CONFLICT);
    }
    let source = tx
        .query_opt(
            "SELECT state,shortlist_revision FROM os_chat_sources WHERE schedule=$1 FOR UPDATE",
            &[&show],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let state: String = source.get(0);
    let (kind, detail) = match op {
        AudienceOp::WithdrawAnswer { comment, receipt } => {
            // The schedule and source locks serialize this request with
            // both the collector and the supervisor's claim transaction.
            let changed = tx
                .execute(
                    "UPDATE os_chat_messages SET state='removed',body=NULL,author=NULL
                WHERE schedule=$1 AND id=$2 AND cue=$3 AND EXISTS (
                  SELECT 1 FROM os_withdrawable_answers WHERE schedule=$1
                    AND comment=$2 AND receipt=$3 AND generation=$4)",
                    &[&show, &comment, &receipt, &generation],
                )
                .await
                .map_err(|_| DB)?;
            if changed != 1 {
                return Err(CONFLICT);
            }
            tx.execute(
                "UPDATE os_live_cues SET state='cancelled',payload=NULL
                WHERE id=$1 AND schedule=$2 AND generation=$3 AND state='queued'",
                &[&receipt, &show, &generation],
            )
            .await
            .map_err(|_| DB)?;
            (
                "answer_withdrawn",
                format!("g{generation} #{comment} → {receipt}"),
            )
        }
        AudienceOp::DraftReply { .. } | AudienceOp::ReviewReply { .. } => {
            return replies::operate(tx, team, user, show, generation, op).await;
        }
        AudienceOp::Shortlist {
            comment,
            change,
            expected,
        } => {
            if !s.get::<_, bool>(2) || !can_edit(s.get(1), &state) {
                return Err(CONFLICT);
            }
            let revision: i64 = source.get(1);
            reorder(tx, show, comment, change, expected, revision).await?;
            (
                "comment_shortlist",
                format!("{} {} v{}", change.key(), comment, revision + 1),
            )
        }
        AudienceOp::Answer { comment, model } => {
            if tx
                .query_opt(
                    "SELECT 1 FROM os_reviewable_chat_replies WHERE schedule=$1 AND comment=$2",
                    &[&show, &comment],
                )
                .await
                .map_err(|_| DB)?
                .is_some()
            {
                return Err(CONFLICT);
            }
            let row=tx.query_opt("SELECT body,cue,state,posted>=clock_timestamp()-interval '10 minutes' FROM os_chat_messages
                WHERE schedule=$1 AND id=$2 FOR UPDATE",&[&show,&comment]).await.map_err(|_|DB)?.ok_or(StatusCode::NOT_FOUND)?;
            if row.get::<_, Option<i64>>(1).is_some() {
                return Ok(());
            }
            if row.get::<_, &str>(2) != "pending" || !row.get::<_, bool>(3) {
                return Err(CONFLICT);
            }
            // A message can create only one model ticket, even if two operators select it.
            let key = format!(
                "{:032x}",
                u128::from_be_bytes(
                    Sha256::digest(format!("youtube-question-{comment}"))[..16]
                        .try_into()
                        .unwrap()
                )
            );
            let cue = control::enqueue(
                tx,
                team,
                user,
                show,
                generation,
                &key,
                &LiveCue::Ask {
                    model,
                    question: row.get(0),
                },
            )
            .await?;
            tx.execute("UPDATE os_chat_messages SET shortlist_rank=NULL,state='selected',body=NULL,author=NULL,cue=$2 WHERE id=$1",&[&comment,&cue]).await.map_err(|_|DB)?;
            ("comment_selected", format!("{comment} → {cue}"))
        }
        AudienceOp::Dismiss { comment } => {
            let changed=tx.execute("UPDATE os_chat_messages SET shortlist_rank=NULL,state='dismissed',body=NULL,author=NULL WHERE schedule=$1 AND id=$2 AND state='pending'",&[&show,&comment]).await.map_err(|_|DB)?;
            if changed == 0 {
                return Err(CONFLICT);
            }
            tx.execute(
                "UPDATE os_chat_sources SET discarded=discarded+1 WHERE schedule=$1",
                &[&show],
            )
            .await
            .map_err(|_| DB)?;
            ("comment_dismissed", comment.to_string())
        }
        AudienceOp::Pause | AudienceOp::Resume => {
            if state == "forgotten" || state == "closed" || state == "ended" {
                return Err(CONFLICT);
            }
            let pause = matches!(op, AudienceOp::Pause);
            if !pause && !matches!(state.as_str(), "paused" | "denied" | "error") {
                return Ok(());
            }
            tx.execute("UPDATE os_chat_sources SET state=$2,epoch=epoch+1,lease_until=NULL,reason='',failures=0 WHERE schedule=$1",
                &[&show,&if pause{"paused"}else{"waiting"}]).await.map_err(|_|DB)?;
            (
                if pause { "chat_paused" } else { "chat_resumed" },
                String::new(),
            )
        }
        AudienceOp::Forget => {
            control::answers::disconnect(tx, show)
                .await
                .map_err(|_| DB)?;
            tx.execute("UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE state='queued' AND id IN(SELECT cue FROM os_chat_messages WHERE schedule=$1)",&[&show]).await.map_err(|_|DB)?;
            tx.execute("DELETE FROM os_chat_messages WHERE schedule=$1", &[&show])
                .await
                .map_err(|_| DB)?;
            tx.execute("DELETE FROM os_chat_bans WHERE schedule=$1", &[&show])
                .await
                .map_err(|_| DB)?;
            tx.execute("UPDATE os_chat_sources SET state='forgotten',video='',chat=NULL,page=NULL,channel=NULL,epoch=epoch+1,lease_until=NULL,reason='' WHERE schedule=$1",&[&show]).await.map_err(|_|DB)?;
            ("chat_disconnected", String::new())
        }
    };
    audit(tx, team, user, kind, show, &detail).await
}

pub struct Source {
    pub team: i64,
    pub show: i64,
    pub video: String,
}
pub enum Poll {
    Ready(Lease),
    Wait,
    Done,
}
pub async fn bind(pool: &Pool, source: &Source) -> Result<(), Error> {
    if !orange_youtube::valid_video(&source.video) {
        return Err("expected a YouTube video ID".into());
    }
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let row=tx.query_opt("SELECT state,ends>floor(extract(epoch FROM clock_timestamp())) FROM os_schedules WHERE team=$1 AND id=$2 FOR UPDATE",
        &[&source.team,&source.show]).await?.ok_or("team show not found")?;
    if !matches!(row.get::<_, &str>(0), "queued" | "starting" | "sending") || !row.get::<_, bool>(1)
    {
        return Err("show has ended".into());
    }
    tx.execute("INSERT INTO os_chat_sources(schedule,video) VALUES($1,$2) ON CONFLICT(schedule) DO NOTHING",&[&source.show,&source.video]).await?;
    let current = tx
        .query_one(
            "SELECT video,state FROM os_chat_sources WHERE schedule=$1 FOR UPDATE",
            &[&source.show],
        )
        .await?;
    if current.get::<_, &str>(1) == "forgotten" {
        tx.execute("UPDATE os_chat_sources SET video=$2,state='waiting',epoch=epoch+1,due=clock_timestamp(),last_page=NULL,last_contact=NULL,received=0,discarded=0,gaps=0,failures=0 WHERE schedule=$1",&[&source.show,&source.video]).await?;
    } else if current.get::<_, &str>(0) != source.video {
        return Err("show already has a different YouTube source".into());
    }
    tx.commit().await?;
    Ok(())
}
pub async fn lease(pool: &Pool, s: &Source) -> Result<Poll, Error> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let show=tx.query_one("SELECT state,starts,ends>floor(extract(epoch FROM clock_timestamp())) FROM os_schedules WHERE id=$1 AND team=$2 FOR SHARE",&[&s.show,&s.team]).await?;
    let now_live = show.get::<_, bool>(2);
    let state = show.get::<_, &str>(0);
    if !now_live || !matches!(state, "queued" | "starting" | "sending") {
        return Ok(Poll::Done);
    }
    let row = tx
        .query_one(
            "SELECT state,video FROM os_chat_sources WHERE schedule=$1",
            &[&s.show],
        )
        .await?;
    if row.get::<_, &str>(1) != s.video
        || matches!(row.get::<_, &str>(0), "ended" | "closed" | "forgotten")
    {
        return Ok(Poll::Done);
    }
    tx.execute("UPDATE os_chat_sources SET last_contact=clock_timestamp() WHERE schedule=$1 AND video=$2 AND (last_contact IS NULL OR last_contact<clock_timestamp()-interval '10 seconds')",&[&s.show,&s.video]).await?;
    let row = if state == "sending" {
        tx.query_opt("UPDATE os_chat_sources SET epoch=epoch+1,lease_until=clock_timestamp()+interval '70 seconds'
        WHERE schedule=$1 AND video=$2 AND state IN ('waiting','live','retry') AND due<=clock_timestamp() AND (lease_until IS NULL OR lease_until<=clock_timestamp())
        RETURNING epoch,chat,page,channel,failures",&[&s.show,&s.video]).await?
    } else {
        None
    };
    tx.commit().await?;
    Ok(row.map_or(Poll::Wait, |r| {
        Poll::Ready(Lease {
            epoch: r.get(0),
            chat: r.get(1),
            page: r.get(2),
            channel: r.get(3),
            failures: r.get(4),
            start: show.get(1),
        })
    }))
}
fn hash(s: &str) -> Vec<u8> {
    Sha256::digest(s).to_vec()
}
async fn remove(tx: &Transaction<'_>, show: i64, key: &[u8]) -> Result<(), tokio_postgres::Error> {
    tx.execute("WITH removed AS (INSERT INTO os_chat_messages(schedule,external_hash,posted,state)
        VALUES($1,$2,clock_timestamp(),'removed') ON CONFLICT(schedule,external_hash)
        DO UPDATE SET shortlist_rank=NULL,body=NULL,author=NULL,state='removed' RETURNING cue)
        UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE state='queued' AND id IN(SELECT cue FROM removed)",&[&show,&key]).await?;
    Ok(())
}
pub async fn commit(
    pool: &Pool,
    s: &Source,
    l: &Lease,
    result: Result<Page, Failure>,
) -> Result<(), Error> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    let show=tx.query_one("SELECT state,ends>floor(extract(epoch FROM clock_timestamp())) FROM os_schedules WHERE id=$1 AND team=$2 FOR SHARE",&[&s.show,&s.team]).await?;
    if show.get::<_, &str>(0) != "sending" || !show.get::<_, bool>(1) {
        return Ok(());
    }
    let owned=tx.query_opt("SELECT 1 FROM os_chat_sources WHERE schedule=$1 AND epoch=$2 AND video=$3 AND lease_until>clock_timestamp() FOR UPDATE",&[&s.show,&l.epoch,&s.video]).await?;
    if owned.is_none() {
        return Ok(());
    }
    match result {
        Err(e) => {
            if e.reset {
                recovery::invalidate(&tx, s.show).await?;
            }
            if matches!(
                e.reason,
                "authorization_required"
                    | "channel_changed"
                    | "not_owned_video"
                    | "no_owned_channel"
            ) {
                control::answers::disconnect(&tx, s.show).await?;
                tx.execute("UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE state='queued' AND id IN
                    (SELECT cue FROM os_chat_messages WHERE schedule=$1)",&[&s.show]).await?;
                tx.execute("DELETE FROM os_chat_messages WHERE schedule=$1", &[&s.show])
                    .await?;
                tx.execute("DELETE FROM os_chat_bans WHERE schedule=$1", &[&s.show])
                    .await?;
            }
            tx.execute("UPDATE os_chat_sources SET state=$2,reason=$3,lease_until=NULL,failures=least(failures+1,20),
                due=clock_timestamp()+$4::bigint*interval '1 millisecond',page=CASE WHEN $5 THEN NULL ELSE page END,gaps=gaps+CASE WHEN $5 THEN 1 ELSE 0 END WHERE schedule=$1",
                &[&s.show,&e.state,&e.reason,&e.wait_ms,&e.reset]).await?;
        }
        Ok(page) => {
            let mut accepted = 0i64;
            let recovering = l.page.is_none() && recovery::pending(&tx, s.show).await?;
            for event in page.events {
                match event {
                    Event::Text {
                        id,
                        author_id,
                        author,
                        text,
                        at,
                    } => {
                        let message = hash(&id);
                        let account = hash(&author_id);
                        if recovering
                            && recovery::restore(
                                &tx,
                                s.show,
                                &message,
                                &account,
                                &author,
                                &text,
                                at.timestamp(),
                            )
                            .await?
                        {
                            continue;
                        }
                        let n=tx.execute("INSERT INTO os_chat_messages(schedule,external_hash,author_hash,author,body,posted,state)
                            SELECT $1,$2,$3,$4,$5,to_timestamp($6::bigint),'pending' WHERE $6>=$7 AND
                            to_timestamp($6::bigint) BETWEEN clock_timestamp()-interval '10 minutes' AND clock_timestamp()+interval '1 minute'
                            AND NOT EXISTS(SELECT 1 FROM os_chat_bans WHERE schedule=$1 AND author_hash=$3 AND to_timestamp($6::bigint)<=until_time)
                            ON CONFLICT(schedule,external_hash) DO NOTHING",&[&s.show,&message,&account,&author,&text,&at.timestamp(),&l.start]).await?;
                        accepted += n as i64;
                    }
                    Event::Remove(id) => remove(&tx, s.show, &hash(&id)).await?,
                    Event::Ban {
                        author_id,
                        at,
                        seconds,
                    } => {
                        let key = hash(&author_id);
                        tx.execute("INSERT INTO os_chat_bans VALUES($1,$2,to_timestamp($3::bigint),
                            coalesce(to_timestamp($4::bigint),'infinity'::timestamptz)) ON CONFLICT(schedule,author_hash)
                            DO UPDATE SET since=excluded.since,until_time=greatest(os_chat_bans.until_time,excluded.until_time)",
                            &[&s.show,&key,&at.timestamp(),&seconds.map(|d|at.timestamp()+i64::from(d))]).await?;
                        tx.execute("WITH redacted AS (UPDATE os_chat_messages SET shortlist_rank=NULL,state='removed',body=NULL,author=NULL
                            WHERE schedule=$1 AND author_hash=$2 AND posted<=coalesce(to_timestamp($3::bigint),'infinity'::timestamptz) RETURNING cue)
                            UPDATE os_live_cues SET state='cancelled',payload=NULL WHERE state='queued' AND id IN(SELECT cue FROM redacted)",
                            &[&s.show,&key,&seconds.map(|d|at.timestamp()+i64::from(d))]).await?;
                    }
                }
            }
            let missing = if recovering {
                recovery::finish(&tx, s.show).await?
            } else {
                0
            };
            let dropped=missing+tx.execute("UPDATE os_chat_messages SET shortlist_rank=NULL,state='expired',author=NULL,body=NULL WHERE schedule=$1 AND state='pending'
                AND (posted<clock_timestamp()-interval '10 minutes' OR id IN(SELECT id FROM os_chat_messages WHERE schedule=$1 AND state='pending'
                AND posted>=statement_timestamp()-interval '10 minutes' ORDER BY shortlist_rank NULLS LAST,id DESC OFFSET 80))",&[&s.show]).await? as i64;
            tx.execute("UPDATE os_chat_sources SET chat=$2,page=$3,channel=$4,state=$5,due=clock_timestamp()+$6::bigint*interval '1 millisecond',
                last_page=clock_timestamp(),lease_until=NULL,reason='',failures=0,received=received+$7,discarded=discarded+$8 WHERE schedule=$1",
                &[&s.show,&page.chat,&page.next,&page.channel,&if page.ended{"ended"}else{"live"},&page.wait_ms,&accepted,&dropped]).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
pub async fn maintain(pool: &Pool) -> Result<(), Error> {
    let mut db = pool.get().await?;
    let tx = db.transaction().await?;
    replies::purge(&tx, None).await?;
    tx.execute("WITH closed AS (UPDATE os_chat_sources c SET state='closed',video='',chat=NULL,page=NULL,channel=NULL,epoch=epoch+1,lease_until=NULL
        FROM os_schedules s WHERE s.id=c.schedule AND c.state NOT IN ('closed','forgotten') AND (s.ends<=floor(extract(epoch FROM clock_timestamp())) OR s.state NOT IN ('queued','starting','sending','stopping')) RETURNING c.schedule)
        DELETE FROM os_chat_messages WHERE schedule IN(SELECT schedule FROM closed)",&[]).await?;
    tx.execute("DELETE FROM os_chat_bans b USING os_chat_sources c WHERE c.schedule=b.schedule AND (c.state='closed' OR b.until_time<clock_timestamp()-interval '10 minutes')",&[]).await?;
    tx.execute("WITH locked AS MATERIALIZED (SELECT schedule FROM os_chat_sources
        WHERE state NOT IN ('closed','forgotten') ORDER BY schedule FOR UPDATE SKIP LOCKED),
        expired AS (UPDATE os_chat_messages m SET shortlist_rank=NULL,state='expired',body=NULL,author=NULL FROM locked
        WHERE m.schedule=locked.schedule AND m.state='pending' AND m.posted<clock_timestamp()-interval '10 minutes' RETURNING m.schedule),
        counts AS (SELECT schedule,count(*) AS n FROM expired GROUP BY schedule)
        UPDATE os_chat_sources s SET discarded=discarded+counts.n FROM counts WHERE counts.schedule=s.schedule",&[]).await?;
    tx.execute(
        "DELETE FROM os_chat_messages WHERE (cue IS NULL AND posted<clock_timestamp()-interval '15 minutes') OR posted<clock_timestamp()-interval '24 hours'",
        &[],
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
