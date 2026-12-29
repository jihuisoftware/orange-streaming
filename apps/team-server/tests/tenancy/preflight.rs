//! Synthetic worker rows on one physical node deliberately split the voice
//! and capture capabilities. The HTTP service must not pool those grants.
use super::*;
use orange_program::team::preflight::{Issue, ModelState, Obstacle, Report};

async fn check(c: &Client, url: &str, key: &str, op: &Value) -> Report {
    let v = ok(c, url, key, op.clone()).await;
    let serialized = v.to_string();
    for private in [
        "hidden-endpoint",
        "secret-script",
        "fixture-voice",
        "other-private-tag",
        "worker-private",
        "private-fingerprint",
    ] {
        assert!(!serialized.contains(private));
    }
    serde_json::from_value(v).unwrap()
}

async fn counts(db: &tokio_postgres::Client, team: i64) -> (i64, i64, i64) {
    let row=db.query_one("SELECT (SELECT count(*) FROM os_schedules WHERE team=$1),
        (SELECT count(*) FROM os_events WHERE team=$1),
        (SELECT count(*) FROM os_show_rates r JOIN os_schedules s ON s.id=r.schedule WHERE s.team=$1)",&[&team]).await.unwrap();
    (row.get(0), row.get(1), row.get(2))
}

pub(super) async fn verify(dsn: &str, c: &Client, url: &str, outsider: &str) {
    let admin = admin(dsn, "排期条件检查");
    let owner = admin["token"].as_str().unwrap();
    let team = ok(c, url, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let operator = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"desk","role":"operator"}}),
    )
    .await;
    let viewer = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"watch","role":"viewer"}}),
    )
    .await;
    let key = operator["token"].as_str().unwrap();
    let actor = "a".repeat(64);
    let scene = "b".repeat(64);
    let backup = "c".repeat(64);
    let room=ok(c,url,key,json!({"operation":"create_room","request_id":format!("{:032x}",811),
        "draft":{"title":"fixture","opening":"secret-script","rundown":{"presenters":{(actor.clone()):{"voice":{"id":"fixture-voice"}}}}}})).await["id"].as_i64().unwrap();
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let conn = tokio::spawn(conn);
    let version: i32 = db
        .query_one("SELECT max(version) FROM os_schema", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(version as usize, orange_program::team::DATABASE_SCHEMA);
    let route:i64=db.query_one("INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at,actor_digest)
        VALUES($1,$2,'route','private-fingerprint',ARRAY['hidden-endpoint','another-endpoint'],0,$3) RETURNING id",
        &[&team,&room,&actor]).await.unwrap().get(0);
    let start: i64 = db
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint+3600",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let op = json!({"operation":"check_booking","check":{"room":room,"revision":1,"route":route,
        "start":start,"duration_secs":61,"model":"demo:3b"}});
    let book = json!({"operation":"book","booking":{"room":room,"revision":1,"route":route,
        "start":start,"duration_secs":61,"request_id":format!("{:032x}",815)}});
    assert_eq!(
        call(c, url, viewer["token"].as_str().unwrap(), op.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, outsider, op.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let mut old = op.clone();
    old["check"]["revision"] = 9.into();
    assert_eq!(call(c, url, key, old).await.0, StatusCode::CONFLICT);
    let mut invalid = op.clone();
    invalid["check"]["duration_secs"] = 0.into();
    assert_eq!(
        call(c, url, key, invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let no_nodes = check(c, url, key, &op).await;
    assert!(no_nodes.workers.is_empty() && no_nodes.issues.is_empty());
    ok(
        c,
        url,
        owner,
        json!({"operation":"set_capacity","limit":1,"room":room}),
    )
    .await;
    ok(c,url,owner,json!({"operation":"set_usage_policy","revision":1,"policy":{
        "budget_fen":200,"deny_over_budget":true,"programme_fen_hour":3601,"output_fen_hour":1800,
        "model_fen_call":3,"calls_per_show":4
    }})).await;
    db.execute("INSERT INTO os_scenes(team,digest,name,bytes,layers,media_files,host,needs_capture,creator)
        SELECT team,$2,'primary',6,1,0,$3,true,created_by FROM os_rooms WHERE id=$1
        UNION ALL SELECT team,$4,'backup',6,1,0,NULL,false,created_by FROM os_rooms WHERE id=$1",
        &[&room,&scene,&actor,&backup]).await.unwrap();
    db.execute(
        "UPDATE os_rooms SET scene_digest=$2,backup_digest=$3 WHERE id=$1",
        &[&room, &scene, &backup],
    )
    .await
    .unwrap();
    let unavailable = check(c, url, key, &op).await;
    assert!(
        unavailable.issues.contains(&Issue::NoCaptureGrant)
            && unavailable.issues.contains(&Issue::NoSceneWorker)
    );
    assert!(unavailable.incomplete_storage());
    let node:i64=db.query_one("INSERT INTO os_nodes(name,slots,hardware) VALUES('simulated-check',1,'{\"arch\":\"test\"}') RETURNING id",&[]).await.unwrap().get(0);
    db.execute(
        "INSERT INTO os_team_nodes(team,node) VALUES($1,$2)",
        &[&team, &node],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_routes(team,room,route,node) VALUES($1,$2,$3,$4)",
        &[&team, &room, &route, &node],
    )
    .await
    .unwrap();
    db.execute("INSERT INTO os_node_workers(route,node,runner,seen_at,voices,scene_protocol,bound_scene)
        VALUES($1,$2,'worker-private-a',$3,'[]',2,$4),
              ($1,$2,'worker-private-b',$3,'[{\"id\":\"fixture-voice\",\"name\":\"Mandarin\",\"language\":\"zh-CN\"}]',2,NULL)",
        &[&route,&node,&(start-3600),&scene]).await.unwrap();
    db.execute(
        "UPDATE os_node_workers SET actor_digest=$2 WHERE route=$1",
        &[&route, &actor],
    )
    .await
    .unwrap();
    let split = check(c, url, key, &op).await;
    assert_eq!(split.issues, [Issue::NoCaptureGrant]);
    assert_eq!(split.ready_workers(), 0);
    assert_eq!(split.workers[0].obstacles, [Obstacle::Voice]);
    assert_eq!(split.workers[1].obstacles, [Obstacle::Capture]);
    assert_eq!(
        call(c, url, key, book.clone()).await.0,
        StatusCode::PRECONDITION_FAILED
    );
    db.execute(
        "UPDATE os_node_workers SET bound_scene=$2 WHERE route=$1 AND runner='worker-private-b'",
        &[&route, &scene],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_scene_chunks(team,digest,part,payload)
        VALUES ($1,$2,0,'abc'),($1,$2,2,'def'),($1,$3,0,'abcdef')",
        &[&team, &scene, &backup],
    )
    .await
    .unwrap();
    let gap = check(c, url, key, &op).await;
    assert!(gap.issues.is_empty());
    assert_eq!(gap.primary_complete, Some(false));
    assert_eq!(gap.backup_complete, Some(true));
    assert_eq!(gap.workers[1].model, Some(ModelState::NotAdvertised));
    db.execute(
        "UPDATE os_scene_chunks SET part=1 WHERE team=$1 AND digest=$2 AND part=2",
        &[&team, &scene],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        VALUES ($1,$2,'worker-private-a',$3,ARRAY['demo:3b'],ARRAY['demo:3b']),
               ($1,$2,'worker-private-b',$3,ARRAY['demo:3b','other-private-tag'],NULL)",
        &[&route, &node, &(start - 3600)],
    )
    .await
    .unwrap();
    let offline = check(c, url, key, &op).await;
    assert_eq!(offline.workers[1].model, Some(ModelState::Unavailable));
    assert_eq!(offline.with_model(), 0);
    db.execute("UPDATE os_node_model_checks SET installed=ARRAY[]::text[] WHERE route=$1 AND runner='worker-private-b'",&[&route]).await.unwrap();
    assert_eq!(
        check(c, url, key, &op).await.workers[1].model,
        Some(ModelState::Missing)
    );
    db.execute("UPDATE os_node_model_checks SET installed=requested, checked_at=0 WHERE route=$1 AND runner='worker-private-b'",&[&route]).await.unwrap();
    assert_eq!(
        check(c, url, key, &op).await.workers[1].model,
        Some(ModelState::Stale)
    );
    db.execute(
        "UPDATE os_node_model_checks SET checked_at=$2 WHERE route=$1",
        &[&route, &(start - 3600)],
    )
    .await
    .unwrap();
    let before = counts(&db, team).await;
    let ready = check(c, url, key, &op).await;
    assert!(ready.issues.is_empty() && !ready.incomplete_storage());
    assert_eq!(ready.ready_workers(), 1);
    assert_eq!(ready.with_model(), 1);
    // A route name alone does not prove that this process has the frozen
    // version of the built-in presenter.
    db.execute(
        "UPDATE os_node_workers SET actor_digest=NULL WHERE route=$1 AND runner='worker-private-b'",
        &[&route],
    )
    .await
    .unwrap();
    let stale_actor = check(c, url, key, &op).await;
    assert_eq!(stale_actor.with_model(), 0);
    assert_eq!(stale_actor.workers[1].obstacles, [Obstacle::ActorVersion]);
    db.execute(
        "UPDATE os_node_workers SET actor_digest=$2 WHERE route=$1 AND runner='worker-private-b'",
        &[&route, &actor],
    )
    .await
    .unwrap();
    assert_eq!(ready.estimate.additional_fen, 135);
    assert_eq!(ready.estimate.committed_fen, 0);
    assert_eq!(counts(&db, team).await, before);

    // Changing a live prerequisite after the check must still block booking.
    db.execute(
        "UPDATE os_team_nodes SET draining=true WHERE team=$1 AND node=$2",
        &[&team, &node],
    )
    .await
    .unwrap();
    let draining = check(c, url, key, &op).await;
    assert_eq!(draining.ready_workers(), 0);
    assert_eq!(
        call(c, url, key, book.clone()).await.0,
        StatusCode::PRECONDITION_FAILED
    );
    db.execute(
        "UPDATE os_team_nodes SET draining=false WHERE team=$1 AND node=$2",
        &[&team, &node],
    )
    .await
    .unwrap();
    let show = ok(c, url, key, book.clone()).await;
    assert_eq!(ok(c, url, key, book.clone()).await["id"], show["id"]);
    let conflicts = check(c, url, key, &op).await;
    for reason in [
        Issue::RoomConflict,
        Issue::TargetConflict,
        Issue::Capacity,
        Issue::Budget,
    ] {
        assert!(conflicts.issues.contains(&reason));
    }
    assert_eq!(
        conflicts.estimate.committed_fen,
        ready.estimate.additional_fen
    );
    assert_eq!(conflicts.peak, 1);
    db.execute(
        "UPDATE os_schedules SET state='starting',node=$1,runner='worker-private-b',
        heartbeat=floor(extract(epoch FROM clock_timestamp())) WHERE id=$2",
        &[&node, &show["id"].as_i64().unwrap()],
    )
    .await
    .unwrap();
    let busy = check(c, url, key, &op).await;
    assert_eq!(busy.ready_workers(), 0);
    assert!(busy.workers[1].obstacles.contains(&Obstacle::Occupied));
    assert!(
        busy.workers
            .iter()
            .all(|w| w.obstacles.contains(&Obstacle::Full))
    );
    db.execute(
        "UPDATE os_schedules SET state='queued',runner='',node=NULL,heartbeat=NULL WHERE id=$1",
        &[&show["id"].as_i64().unwrap()],
    )
    .await
    .unwrap();
    let mut adjacent = op.clone();
    adjacent["check"]["start"] = (start + 61).into();
    let edge = check(c, url, key, &adjacent).await;
    assert_eq!(edge.peak, 0);
    assert!(
        !edge.issues.contains(&Issue::RoomConflict)
            && !edge.issues.contains(&Issue::TargetConflict)
    );
    if edge.estimate.month == ready.estimate.month {
        assert_eq!(edge.issues, [Issue::Budget]);
        let mut over = book.clone();
        over["booking"]["start"] = (start + 61).into();
        over["booking"]["request_id"] = format!("{:032x}", 821).into();
        assert_eq!(
            call(c, url, key, over).await.0,
            StatusCode::PAYMENT_REQUIRED
        );
    }
    assert_eq!(
        counts(&db, team).await,
        (before.0 + 1, before.1 + 1, before.2 + 1)
    );
    ok(
        c,
        url,
        key,
        json!({"operation":"stop_booking","id":show["id"]}),
    )
    .await;
    let released = check(c, url, key, &op).await;
    assert_eq!(released.estimate.committed_fen, 0);
    assert!(released.issues.is_empty());
    // A fresh pair of real, idle playout supervisors share the same route.
    // Neither receives a booking, so their loopback output is never opened.
    let profile_dir = tempfile::tempdir().unwrap();
    let file = profile_dir.path().join("preflight.json");
    let room2 = ok(
        c,
        url,
        key,
        json!({"operation":"create_room","request_id":format!("{:032x}",910),
        "draft":{"title":"No presenter","opening":"","rundown":{}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let server_url = format!("rtmp://{}/live", listener.local_addr().unwrap());
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({"team":team,"room":room2,"name":"preflight",
        "destinations":[{"id":"demo","server":server_url,"key_env":"ORANGE_OUTPUT_TEST"}]}))
        .unwrap(),
    )
    .unwrap();
    let start_worker = |name: &str| {
        let mut cmd = server();
        cmd.env("ORANGE_NODE_ID", name)
            .env("ORANGE_NODE_SLOTS", "1");
        scheduling::playout_with(dsn, &file, cmd)
    };
    let (first, real_route) = start_worker("inspection-one");
    let (second, other_route) = start_worker("inspection-two");
    assert_eq!(real_route, other_route);
    let mut live = json!({"operation":"check_booking","check":{"room":room2,"route":real_route,"revision":1,
        "start":0,"duration_secs":20,"model":"demo:3b"}});
    let missing = check(c, url, key, &live).await;
    assert!(missing.issues.contains(&Issue::MissingSource));
    db.execute(
        "UPDATE os_rooms SET scene_digest=$2,revision=revision+1 WHERE id=$1",
        &[&room2, &backup],
    )
    .await
    .unwrap();
    live["check"]["revision"] = 2.into();
    let live_ready = check(c, url, key, &live).await;
    assert_eq!(live_ready.ready_nodes(), 2);
    assert!(live_ready.issues.is_empty() && !live_ready.presenter);
    assert!(live_ready.workers.iter().all(|w| w.model.is_none()));
    let invalid_model_booking = json!({"operation":"book","booking":{"room":room2,"route":real_route,"revision":2,
        "start":0,"duration_secs":60,"request_id":format!("{:032x}",927),"preferred_model":"demo:3b"}});
    assert_eq!(
        call(c, url, key, invalid_model_booking).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let chosen = live_ready.workers[0].node;
    ok(
        c,
        url,
        owner,
        json!({"operation":"set_node_drain","room":room2,"node":chosen,"revision":1,"drain":true}),
    )
    .await;
    let after_drain = check(c, url, key, &live).await;
    assert_eq!(after_drain.ready_nodes(), 1);
    assert_eq!(
        db.query_one(
            "SELECT count(*) FROM os_node_model_checks WHERE route=$1",
            &[&real_route]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        0
    );
    drop((first, second));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let real_nodes = live_ready.ready_nodes();
    let evidence = json!({"idle_supervisors":real_nodes,"after_node_drain":after_drain.ready_nodes(),"preflight_opened_output":false,
        "no_model_probe_by_default":true,"unknown_actor_version_excluded":true,"schema":version,"version":env!("CARGO_PKG_VERSION"),"workers":ready.workers.len(),
        "split_eligible":split.ready_workers(),"same_worker_eligible":ready.ready_workers(),"with_model":ready.with_model(),
        "estimated_fen":ready.estimate.additional_fen,"reserved_fen":conflicts.estimate.committed_fen,
        "after_cancellation_fen":released.estimate.committed_fen,"conflicts":conflicts.issues,"adjacent_peak":edge.peak,
        "viewer_refused":true,"other_team_refused":true,"stale_draft_refused":true,"drain_rechecked":true,
        "check_writes":0,"idempotent_booking":true,"missing_chunk_detected":true,
        "model_reports_checked":["not_advertised","unavailable","missing","stale","present"]});
    println!("Preflight evidence {evidence}");
    drop(db);
    conn.await.unwrap().unwrap();
}
