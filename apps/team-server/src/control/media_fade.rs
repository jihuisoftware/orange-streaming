//! Only a current generation reporting an actual scene mix can offer
//! this operation. Reuse the existing live cue queue and team audit log.
use super::{Api, DB, Digest, LiveCue, Sha256, Transaction, Value};
use orange_program::team::media_fade::{Reading, Status};

pub(super) async fn read(
    tx: &Transaction<'_>,
    team: i64,
    id: i64,
    generation: i32,
) -> Api<Option<Status>> {
    let Some(row)=tx.query_opt(
        "SELECT (c.value->'media_fade')::text,
            coalesce(c.received_at BETWEEN clock_timestamp()-interval '3 seconds' AND clock_timestamp()
               AND os_publisher_live(s.heartbeat,s.granted_at)
               AND s.ends>extract(epoch FROM clock_timestamp()),false),
            EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=s.id AND q.generation=c.generation
                   AND q.kind='media_fade' AND q.state IN ('queued','claimed'))
         FROM os_schedules s JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
         JOIN os_playout_runs r ON r.schedule=s.id AND r.generation=c.generation
         WHERE s.team=$1 AND s.id=$2 AND s.attempts=$3 AND s.state='sending'
           AND s.scene_digest IS NOT NULL AND r.ended IS NULL AND r.scene_output IS NOT NULL",
        &[&team,&id,&generation]).await.map_err(|_|DB)? else{return Ok(None)};
    let Some(reading) = row
        .get::<_, Option<&str>>(0)
        .and_then(|v| serde_json::from_str::<Reading>(v).ok())
        .filter(|v| v.valid())
    else {
        return Ok(None);
    };
    Ok(Some(Status {
        reading,
        fresh: row.get(1),
        pending: row.get(2),
    }))
}

/// A repeated heartbeat must not insert a second event. Match the reported
/// edit to the immutable command hash before acknowledging the receipt.
pub(super) async fn observe(
    tx: &Transaction<'_>,
    id: i64,
    generation: i32,
    status: &Value,
) -> Result<(), tokio_postgres::Error> {
    let Some(receipt) = status
        .get("media_fade")
        .and_then(|raw| serde_json::from_value::<Reading>(raw.clone()).ok())
        .filter(|v| v.valid())
        .and_then(|v| v.last)
    else {
        return Ok(());
    };
    let cue = LiveCue::MediaFade { edit: receipt.edit };
    let Ok(bytes) = serde_json::to_vec(&cue) else {
        return Ok(());
    };
    let hash = Sha256::digest(bytes).to_vec();
    let state = if receipt.from.is_some() {
        "accepted"
    } else {
        "rejected"
    };
    let detail = format!(
        "g{generation} · #{} · {} · {}% · {} ms · {:.3} s",
        receipt.id,
        state,
        receipt.edit.target,
        receipt.edit.fade_ms,
        receipt.sample_48k as f64 / 48000.
    );
    tx.execute(
        "WITH confirmed AS (
            UPDATE os_live_cues SET state=$4
            WHERE schedule=$1 AND generation=$2 AND id=$3 AND kind='media_fade'
                AND hash=$5 AND state IN ('claimed','unconfirmed')
            RETURNING creator
         )
         INSERT INTO os_events(team,member,action,subject,detail)
            SELECT s.team,c.creator,'media_fade_result',s.id,$6 FROM confirmed c JOIN os_schedules s ON s.id=$1",
         &[&id,&generation,&receipt.id,&state,&hash,&detail]).await?;
    Ok(())
}
