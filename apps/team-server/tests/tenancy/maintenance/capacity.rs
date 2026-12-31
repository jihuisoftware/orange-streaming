//! Race two teams for one slot without depending on OS process timing.
//! Bookings and transfer requests use HTTP. Inject only the supervisors'
//! observations, and hold the winning database transaction open.
use super::*;

struct Show {
    team: i64,
    id: i64,
    key: String,
    transfer: i64,
}

fn request(id: i64, target: i64, seq: u32) -> Value {
    json!({"operation":"transfer_show","request":{"show":id,"generation":1,
        "target":target,"request_id":format!("{seq:032x}")}})
}

async fn prepare(dsn: &str, db: &Db, c: &Client, url: &str, target: i64, name: &str) -> Show {
    let a = admin(dsn, name);
    let key = a["token"].as_str().unwrap();
    let team = ok(c, url, key, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let room = ok(
        c,
        url,
        key,
        json!({"operation":"create_room","request_id":format!("{:032x}",880),
        "draft":{"title":"private-slot","opening":"private-line","rundown":{}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let source = node(db, name).await;
    let r = route(db, team, room, &[source, target]).await;
    let id = ok(
        c,
        url,
        key,
        json!({"operation":"book","booking":{"room":room,"route":r,"revision":1,
        "start":0,"duration_secs":1800,"request_id":format!("{:032x}",881)}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    db.execute("UPDATE os_schedules SET attempts=1,state='sending',runner='private-runner',node=$1,
        heartbeat=floor(extract(epoch FROM clock_timestamp())),granted_at=clock_timestamp(),sent=true WHERE id=$2",
        &[&source,&id]).await.unwrap();
    db.execute(
        "INSERT INTO os_playout_runs(schedule,generation,runner,began,node,usage_rejected)
        SELECT id,attempts,runner,heartbeat,node,0 FROM os_schedules WHERE id=$1",
        &[&id],
    )
    .await
    .unwrap();
    let transfer = ok(c, url, key, request(id, target, 882)).await["id"]
        .as_i64()
        .unwrap();
    Show {
        team,
        id,
        key: key.to_owned(),
        transfer,
    }
}

async fn free(db: &Db, target: i64) -> bool {
    db.query_one(
        "SELECT slot_available FROM os_node_capacity WHERE id=$1",
        &[&target],
    )
    .await
    .unwrap()
    .get(0)
}

const APPROVE: &str =
    "UPDATE os_node_transfers SET phase='releasing' WHERE id=$1 AND phase='ready' RETURNING phase";

pub(super) async fn verify(dsn: &str, db: &mut Db, c: &Client, url: &str) {
    let (other, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let task = tokio::spawn(conn);
    other
        .batch_execute("SET lock_timeout='1500ms'")
        .await
        .unwrap();
    let target = node(db, "slot-shared").await;
    db.execute("UPDATE os_nodes SET slots=1 WHERE id=$1", &[&target])
        .await
        .unwrap();
    let a = prepare(dsn, db, c, url, target, "slot-one").await;
    let b = prepare(dsn, db, c, url, target, "slot-two").await;
    assert!(free(db, target).await);
    db.execute("UPDATE os_node_transfers SET phase='ready',ready_at=clock_timestamp(),receiver='private-runner'
        WHERE id IN ($1,$2)",&[&a.transfer,&b.transfer]).await.unwrap();
    assert!(free(db, target).await);
    let tx = db.transaction().await.unwrap();
    assert_eq!(
        tx.query_one(APPROVE, &[&a.transfer])
            .await
            .unwrap()
            .get::<_, &str>(0),
        "releasing"
    );
    assert_eq!(
        other
            .query_one(APPROVE, &[&b.transfer])
            .await
            .unwrap()
            .get::<_, &str>(0),
        "aborted"
    );
    tx.commit().await.unwrap();
    assert!(!free(db, target).await);
    // A second approval after the lock is released must still lose to the
    // committed hold, even if its earlier preflight had seen a free slot.
    let retry = db.transaction().await.unwrap();
    retry
        .execute(
            "UPDATE os_node_transfers SET phase='ready',ready_at=clock_timestamp() WHERE id=$1",
            &[&b.transfer],
        )
        .await
        .unwrap();
    assert_eq!(
        retry
            .query_one(APPROVE, &[&b.transfer])
            .await
            .unwrap()
            .get::<_, &str>(0),
        "aborted"
    );
    retry.rollback().await.unwrap();
    let check = |s: &Show| json!({"operation":"transfer_options","id":s.id,"generation":1});
    let options = ok(c, url, &b.key, check(&b)).await;
    assert_eq!(options["targets"], json!([]));
    assert!(!options.to_string().contains("slot-one"));
    assert_eq!(
        call(c, url, &b.key, request(b.id, target, 883)).await.0,
        StatusCode::PRECONDITION_FAILED
    );
    let candidate = "SELECT os_node_slot_available($1,$2,'private-runner'),
        os_node_slot_available($1,$2,'stranger'),os_node_slot_available($1,$3,'private-runner'),
        os_team_slot_available($4,$2,$1,'private-runner',1),
        os_team_slot_available($4,$2,$1,'stranger',1),
        os_team_slot_available($4,$3,$1,'private-runner',1)";
    let args: &[&(dyn tokio_postgres::types::ToSql + Sync)] = &[&target, &a.id, &b.id, &a.team];
    let flags = |row: tokio_postgres::Row| std::array::from_fn::<bool, 6, _>(|i| row.get(i));
    assert_eq!(
        flags(db.query_one(candidate, args).await.unwrap()),
        [false; 6]
    );
    db.execute("UPDATE os_nodes SET slots=NULL WHERE id=$1", &[&target])
        .await
        .unwrap();
    assert!(
        db.query_one(
            "SELECT slot_available FROM os_node_capacity WHERE id=$1",
            &[&target]
        )
        .await
        .unwrap()
        .get::<_, Option<bool>>(0)
        .is_none()
    );
    db.execute("UPDATE os_nodes SET slots=2 WHERE id=$1", &[&target])
        .await
        .unwrap();
    assert!(free(db, target).await);
    db.execute("UPDATE os_nodes SET slots=1 WHERE id=$1", &[&target])
        .await
        .unwrap();
    // Test independent ways a hold can disappear without a cleanup job.
    for sql in [
        "UPDATE os_schedules SET granted_at=clock_timestamp()-interval '10 seconds' WHERE id=$1",
        "UPDATE os_schedules SET starts=starts-3600,ends=ends-3600 WHERE id=$1",
        "UPDATE os_schedules SET attempts=2 WHERE id=$1",
        "UPDATE os_node_transfers SET phase='aborted' WHERE schedule=$1",
    ] {
        let tx = db.transaction().await.unwrap();
        tx.execute(sql, &[&a.id]).await.unwrap();
        assert!(
            tx.query_one(
                "SELECT slot_available FROM os_node_capacity WHERE id=$1",
                &[&target]
            )
            .await
            .unwrap()
            .get::<_, bool>(0)
        );
        tx.rollback().await.unwrap();
    }
    assert!(!free(db, target).await);
    let tx = db.transaction().await.unwrap();
    tx.execute(
        "UPDATE os_schedules SET state='queued',granted_at=NULL WHERE id=$1",
        &[&a.id],
    )
    .await
    .unwrap();
    tx.execute(
        "UPDATE os_node_transfers SET phase='released',released_at=clock_timestamp() WHERE id=$1",
        &[&a.transfer],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!free(db, target).await);
    assert_eq!(
        flags(db.query_one(candidate, args).await.unwrap()),
        [true, false, false, true, false, false]
    );
    db.execute("UPDATE os_node_transfers SET released_at=clock_timestamp()-interval '4 seconds' WHERE id=$1",&[&a.transfer]).await.unwrap();
    assert!(free(db, target).await);
    assert_eq!(
        flags(db.query_one(candidate, args).await.unwrap()),
        [true; 6]
    );
    assert_eq!(
        ok(c, url, &b.key, check(&b)).await["targets"][0]["node"],
        target
    );
    drop(other);
    task.await.unwrap().unwrap();
    println!(
        "Capacity hold evidence {}",
        json!({"teams":2,"slots":1,"concurrent_winners":1,
        "busy_aborted":true,"preflight_hidden":true,"exact_receiver":true,"team_limit":true,
        "committed_hold_blocks_retry":true,"unlimited_preserved":true,
        "freed_on":["abort","scheduled_end","expired_grant","changed_generation","expired_priority"]})
    );
}
