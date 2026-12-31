//! Reconcile one replacement YouTube page under the collector's schedule
//! and source locks. All changes commit together with the cursor.
use tokio_postgres::{Error, Transaction};

pub(super) async fn invalidate(tx: &Transaction<'_>, show: i64) -> Result<(), Error> {
    // Leaving pending clears any saved reply through the existing trigger.
    // Keep opaque replay and account markers, never the old message text.
    tx.execute(
        "UPDATE os_chat_messages SET state='recheck',shortlist_rank=NULL,author=NULL,body=NULL
        WHERE schedule=$1 AND state='pending'",
        &[&show],
    )
    .await?;
    tx.execute(
        "UPDATE os_chat_sources SET shortlist_revision=shortlist_revision+1 WHERE schedule=$1",
        &[&show],
    )
    .await?;
    // The existing removal trigger fences approvals and informs supervisors
    // even when the node already accepted the answer. Preserve finished history.
    tx.execute(
        "WITH stopped AS (
        UPDATE os_chat_messages m SET state='removed',author=NULL,body=NULL
        FROM os_live_cues q WHERE m.schedule=$1 AND m.state='selected'
          AND q.schedule=m.schedule AND q.id=m.cue AND NOT q.reply_finished
          AND q.state IN ('queued','claimed','accepted','unconfirmed')
          AND coalesce(q.answer_progress->>'stage','') NOT IN
              ('finished','expired','failed','cancelled','rejected')
        RETURNING m.cue)
        UPDATE os_live_cues SET state='cancelled',payload=NULL
        WHERE schedule=$1 AND state='queued' AND id IN (SELECT cue FROM stopped)",
        &[&show],
    )
    .await?;
    Ok(())
}

pub(super) async fn pending(tx: &Transaction<'_>, show: i64) -> Result<bool, Error> {
    Ok(tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM os_chat_messages WHERE schedule=$1 AND state='recheck')",
            &[&show],
        )
        .await?
        .get(0))
}

pub(super) async fn restore(
    tx: &Transaction<'_>,
    show: i64,
    message: &[u8],
    account: &[u8],
    author: &str,
    text: &str,
    posted: i64,
) -> Result<bool, Error> {
    // Assign a new row number so a confirmation or dismissal from a stale
    // console cannot act on the replacement. Never extend the original age.
    Ok(tx.execute("UPDATE os_chat_messages m SET id=DEFAULT,state='pending',author=$4,body=$5
       WHERE m.schedule=$1 AND m.external_hash=$2 AND m.author_hash=$3
         AND m.state='recheck' AND m.cue IS NULL
         AND m.posted>=clock_timestamp()-interval '10 minutes'
         AND to_timestamp($6::bigint) BETWEEN clock_timestamp()-interval '10 minutes' AND clock_timestamp()+interval '1 minute'
         AND NOT EXISTS(SELECT 1 FROM os_chat_bans b WHERE b.schedule=m.schedule
             AND b.author_hash=m.author_hash AND least(m.posted,to_timestamp($6::bigint))<=b.until_time)",
       &[&show,&message,&account,&author,&text,&posted]).await?==1)
}

pub(super) async fn finish(tx: &Transaction<'_>, show: i64) -> Result<i64, Error> {
    Ok(tx
        .execute(
            "UPDATE os_chat_messages SET state='expired' WHERE schedule=$1 AND state='recheck'",
            &[&show],
        )
        .await? as i64)
}
