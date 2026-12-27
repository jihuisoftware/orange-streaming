//! The service owns the exact text under review. Approval carries only
//! the immutable proposal ID and the internal pending comment ID.
use super::{Api, CONFLICT, DB, Transaction, audit, control};
use axum::http::StatusCode;
use orange_program::team::{
    AudienceOp, LiveCue,
    replies::{self, Desk, Draft},
};
use rand::{RngCore, rngs::OsRng};

pub(super) async fn read(tx: &Transaction<'_>, show: i64) -> Api<Option<Desk>> {
    let row = tx
        .query_opt(
            "SELECT d.id,d.comment,d.author,d.body,
            ceil(extract(epoch FROM d.expires-clock_timestamp()))::bigint,c.can_approve
        FROM os_chat_reply_channels c LEFT JOIN os_reviewable_chat_replies d USING(schedule)
        WHERE c.schedule=$1",
            &[&show],
        )
        .await
        .map_err(|_| DB)?;
    Ok(row.map(|r| Desk {
        can_approve: r.get(5),
        draft: r.get::<_, Option<i64>>(0).map(|id| Draft {
            id,
            comment: r.get(1),
            author: r.get(2),
            text: r.get(3),
            remaining_seconds: r.get::<_, i64>(4).max(0),
        }),
    }))
}

pub(super) async fn purge(
    tx: &Transaction<'_>,
    show: Option<i64>,
) -> Result<(), tokio_postgres::Error> {
    tx.execute(
        "DELETE FROM os_chat_reply_drafts d
        WHERE ($1::bigint IS NULL OR d.schedule=$1)
        AND NOT EXISTS(SELECT 1 FROM os_reviewable_chat_replies v WHERE v.id=d.id)",
        &[&show],
    )
    .await?;
    Ok(())
}

pub(super) async fn operate(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    show: i64,
    generation: i32,
    op: AudienceOp,
) -> Api<()> {
    // Both the schedule and source were locked by audience::operate.
    purge(tx, Some(show)).await.map_err(|_| DB)?;
    let decision = match op {
        AudienceOp::DraftReply {
            comment,
            replaces,
            text,
        } => {
            let text = text.trim();
            if !replies::valid(text) {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            let current = tx
                .query_opt(
                    "SELECT id,comment FROM os_chat_reply_drafts WHERE schedule=$1 FOR UPDATE",
                    &[&show],
                )
                .await
                .map_err(|_| DB)?;
            if current.map(|r| (r.get::<_, i64>(0), r.get::<_, i64>(1)))
                != replaces.map(|id| (id, comment))
            {
                return Err(CONFLICT);
            }
            if let Some(id) = replaces {
                tx.execute(
                    "DELETE FROM os_chat_reply_drafts WHERE schedule=$1 AND id=$2",
                    &[&show, &id],
                )
                .await
                .map_err(|_| DB)?;
            }
            let row=tx.query_opt("INSERT INTO os_chat_reply_drafts(schedule,generation,comment,author,body,scene_revision,expires)
                SELECT c.schedule,c.generation,m.id,$4,$5,c.scene_revision,
                       least(m.posted+interval '10 minutes',clock_timestamp()+$6::bigint*interval '1 second')
                FROM os_chat_reply_channels c JOIN os_chat_messages m ON m.schedule=c.schedule
                WHERE c.schedule=$1 AND c.generation=$2 AND m.id=$3 AND m.state='pending'
                 AND m.posted>=clock_timestamp()-interval '10 minutes' RETURNING id",
                &[&show,&generation,&comment,&user,&text,&replies::LIFETIME]).await.map_err(|_|DB)?.ok_or(CONFLICT)?;
            let draft: i64 = row.get(0);
            (
                "reply_drafted",
                format!("g{generation} #{comment} v{draft}"),
            )
        }
        AudienceOp::ReviewReply {
            comment,
            draft,
            approve,
        } => {
            if approve && tx.query_opt("SELECT 1 FROM os_chat_messages m JOIN os_live_cues q ON q.id=m.cue
                WHERE q.schedule=$1 AND q.generation=$2 AND m.id=$3 AND q.reply_draft=$4 AND q.creator=$5",
                &[&show,&generation,&comment,&draft,&user]).await.map_err(|_|DB)?.is_some(){return Ok(());}
            let row=tx.query_opt("SELECT d.author,d.body FROM os_reviewable_chat_replies d
                JOIN os_members w ON w.id=d.author AND w.active AND w.role IN ('operator','admin')
                WHERE d.schedule=$1 AND d.generation=$2 AND d.comment=$3 AND d.id=$4 FOR SHARE OF w",
                &[&show,&generation,&comment,&draft]).await.map_err(|_|DB)?.ok_or(CONFLICT)?;
            let author: i64 = row.get(0);
            if approve {
                if tx
                    .query_opt(
                        "SELECT 1 FROM os_chat_reply_channels WHERE schedule=$1 AND can_approve",
                        &[&show],
                    )
                    .await
                    .map_err(|_| DB)?
                    .is_none()
                {
                    return Err(CONFLICT);
                }
                let mut key = [0; 16];
                OsRng.try_fill_bytes(&mut key).map_err(|_| DB)?;
                let key = format!("{:032x}", u128::from_be_bytes(key));
                let cue = control::enqueue(
                    tx,
                    team,
                    user,
                    show,
                    generation,
                    &key,
                    &LiveCue::Speak { text: row.get(1) },
                )
                .await?;
                let changed=tx.execute("UPDATE os_live_cues SET kind='comment_reply',reply_author=$2,reply_draft=$3
                    WHERE id=$1 AND state='queued' AND kind='speak'",&[&cue,&author,&draft]).await.map_err(|_|DB)?;
                if changed != 1 {
                    return Err(CONFLICT);
                }
                let applied=tx.execute("UPDATE os_chat_messages SET state='selected',body=NULL,author=NULL,shortlist_rank=NULL,cue=$3
                    WHERE schedule=$1 AND id=$2 AND state='pending'
                    AND EXISTS(SELECT 1 FROM os_reviewable_chat_replies WHERE id=$4)",&[&show,&comment,&cue,&draft]).await.map_err(|_|DB)?;
                if applied != 1 {
                    return Err(CONFLICT);
                }
                (
                    "reply_approved",
                    format!("g{generation} #{comment} v{draft} → {cue}"),
                )
            } else {
                tx.execute(
                    "DELETE FROM os_chat_reply_drafts WHERE schedule=$1 AND id=$2",
                    &[&show, &draft],
                )
                .await
                .map_err(|_| DB)?;
                (
                    "reply_rejected",
                    format!("g{generation} #{comment} v{draft}"),
                )
            }
        }
        _ => return Err(CONFLICT),
    };
    audit(tx, team, user, decision.0, show, &decision.1).await
}
