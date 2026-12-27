//! Only a current generation reporting an actual scene mix can offer
//! this operation. Reuse the existing live cue queue and team audit log.
use super::{Api, DB, Digest, LiveCue, Sha256, Transaction, Value};
use orange_program::team::{
    SceneControl,
    media_fade::{Reading, Receipt, Status},
};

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

fn cue_hash(cue: &LiveCue) -> Vec<u8> {
    Sha256::digest(serde_json::to_vec(cue).expect("serializable live cue")).to_vec()
}

fn return_receipt(scene: SceneControl, reading: Reading) -> Option<Receipt> {
    let r = reading.last?;
    (!scene.backup
        && !scene.pending
        && scene.receipt == Some(r.id)
        && r.from == Some(0)
        && r.edit.valid_return()
        && reading.valid()
        && scene.revision == reading.scene_revision
        && r.edit.scene_revision.checked_add(1) == Some(scene.revision)
        && r.edit.revision.checked_add(1) == Some(reading.revision)
        && scene
            .sample_48k
            .is_some_and(|at| r.sample_48k <= at && at < reading.through_48k))
    .then_some(r)
}

/// A plain switch needs only its picture receipt. A return with a new
/// gain also needs a matching audio block. Compare the original cue hash
/// to prevent a partial heartbeat from confirming just the picture.
pub(super) async fn observe_switch(
    tx: &Transaction<'_>,
    id: i64,
    generation: i32,
    status: &Value,
    scene: SceneControl,
    output: &str,
    sample: u64,
) -> Result<(), tokio_postgres::Error> {
    let (Some(receipt), Some(elapsed), Some(expected)) = (
        scene.receipt,
        scene.elapsed_ms,
        scene.revision.checked_sub(1),
    ) else {
        return Ok(());
    };
    let plain = cue_hash(&LiveCue::SwitchScene {
        expected,
        backup: scene.backup,
    });
    let audio = serde_json::from_value::<Reading>(status["media_fade"].clone())
        .ok()
        .and_then(|r| return_receipt(scene, r));
    let combined = audio.map(|r| cue_hash(&LiveCue::ReturnMedia { edit: r.edit }));
    let detail = audio.map(|r| {
        format!(
            "g{generation} · #{receipt} · 0% → {}% · {} ms · {:.3} s",
            r.edit.target,
            r.edit.fade_ms,
            r.sample_48k as f64 / 48000.
        )
    });
    tx.execute(
        "WITH accepted AS (
            UPDATE os_live_cues SET state='accepted'
             WHERE schedule=$1 AND generation=$2 AND id=$3 AND kind='scene_switch'
               AND state IN ('claimed','unconfirmed') AND (hash=$8 OR hash=$9)
             RETURNING id,creator,hash
         ), recorded AS (
            INSERT INTO os_scene_changes(schedule,generation,receipt,output,revision,sample_48k,elapsed_ms)
            SELECT $1,$2,id,$4,$5,$6,$7 FROM accepted ON CONFLICT DO NOTHING RETURNING receipt
         )
         INSERT INTO os_events(team,member,action,subject,detail)
            SELECT s.team,a.creator,'media_return_result',s.id,$10 FROM accepted a
            JOIN recorded r ON r.receipt=a.id JOIN os_schedules s ON s.id=$1
            WHERE a.hash=$9",
        &[&id,&generation,&receipt,&output,&(scene.revision as i64),&(sample as i64),&(elapsed as i64),&plain,&combined,&detail]).await?;
    Ok(())
}

#[test]
fn team_media_return_cannot_use_an_old_gain_or_an_unrelated_picture() {
    use orange_program::team::media_fade::Edit;
    let scene = SceneControl {
        backup: false,
        custom_backup: false,
        pending: false,
        revision: 2,
        blocked_by: None,
        receipt: Some(32),
        sample_48k: Some(1920),
        elapsed_ms: Some(25),
    };
    let edit = Edit {
        scene_revision: 1,
        revision: 0,
        target: 25,
        fade_ms: 1000,
    };
    let receipt = Receipt {
        id: 32,
        from: Some(0),
        sample_48k: 1920,
        edit,
    };
    let r = Reading {
        scene_revision: 2,
        revision: 1,
        current: 10000,
        target: 250000,
        remaining_ms: 960,
        through_48k: 3840,
        pending: false,
        last: Some(receipt),
    };
    assert_eq!(return_receipt(scene, r), Some(receipt));
    assert_ne!(
        cue_hash(&LiveCue::ReturnMedia { edit }),
        cue_hash(&LiveCue::SwitchScene {
            expected: 1,
            backup: false
        })
    );
    for s in [
        SceneControl {
            backup: true,
            ..scene
        },
        SceneControl {
            receipt: Some(31),
            ..scene
        },
        SceneControl {
            pending: true,
            ..scene
        },
        SceneControl {
            revision: 3,
            ..scene
        },
        SceneControl {
            sample_48k: Some(0),
            ..scene
        },
    ] {
        assert!(return_receipt(s, r).is_none());
    }
    for m in [
        Reading { revision: 2, ..r },
        Reading { last: None, ..r },
        Reading {
            last: Some(Receipt {
                from: Some(1000000),
                ..receipt
            }),
            ..r
        },
    ] {
        assert!(return_receipt(scene, m).is_none());
    }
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
    let hash = cue_hash(&cue);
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
