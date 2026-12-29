//! Exercise the HTTP service, real transactions and month-by-month reservations.
use super::*;
use orange_program::team::{preflight::Issue, series::Report};

async fn counts(db: &tokio_postgres::Client, team: i64) -> [i64; 3] {
    let row=db.query_one("SELECT (SELECT count(*) FROM os_schedules WHERE team=$1),
        (SELECT count(*) FROM os_show_rates r JOIN os_schedules s ON s.id=r.schedule WHERE s.team=$1),
        (SELECT count(*) FROM os_events WHERE team=$1 AND action='show_booked')",&[&team]).await.unwrap();
    [row.get(0), row.get(1), row.get(2)]
}

async fn create(
    db: &tokio_postgres::Client,
    c: &Client,
    url: &str,
    key: &str,
    team: i64,
) -> (i64, i64) {
    let room = ok(
        c,
        url,
        key,
        json!({"operation":"create_room","request_id":format!("{team:032x}"),
        "draft":{"title":"private-room","opening":"private-opening","rundown":{}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let route: i64 = db
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at,actor_digest)
        VALUES($1,$2,'private-route','private-print',ARRAY['hidden-endpoint'],0,$3) RETURNING id",
            &[&team, &room, &"a".repeat(64)],
        )
        .await
        .unwrap()
        .get(0);
    (room, route)
}

async fn inspect(c: &Client, url: &str, key: &str, op: &Value) -> Report {
    let reply = ok(c, url, key, op.clone()).await;
    let raw = reply.to_string();
    assert!(!raw.contains("private-") && !raw.contains("hidden-endpoint"));
    serde_json::from_value(reply).unwrap()
}

pub(super) async fn verify(dsn: &str) {
    let owner = admin(dsn, "Series A");
    let other = admin(dsn, "Series B");
    let admin = owner["token"].as_str().unwrap();
    let outsider = other["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let url = url.as_str();
    let c = &Client::builder().no_proxy().build().unwrap();
    let team = ok(c, url, admin, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let other_team = ok(c, url, outsider, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let op = ok(
        c,
        url,
        admin,
        json!({"operation":"invite","invite":{"name":"producer","role":"operator"}}),
    )
    .await;
    let read = ok(
        c,
        url,
        admin,
        json!({"operation":"invite","invite":{"name":"viewer","role":"viewer"}}),
    )
    .await;
    let key = op["token"].as_str().unwrap();
    let viewer = read["token"].as_str().unwrap();
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let poll = tokio::spawn(conn);
    let (room, route) = create(&db, c, url, key, team).await;
    let (remote, remote_route) = create(&db, c, url, outsider, other_team).await;
    let boundary:i64=db.query_one("SELECT extract(epoch FROM date_trunc('month',now() AT TIME ZONE 'UTC')+interval '2 months')::bigint",&[]).await.unwrap().get(0);
    let times = [-2, -1, 0, 1].map(|day| boundary + day * 86400i64);
    let plan = json!({"first":{"room":room,"route":route,"revision":1,"start":times[0],"duration_secs":3600,"model":"demo:3b"},
        "following":&times[1..],"prefer_model":true});
    let check = json!({"operation":"check_series","plan":plan});
    let book = json!({"operation":"book_series","request_id":"f".repeat(32),"plan":plan});
    for request in [&check, &book] {
        assert_eq!(
            call(c, url, viewer, request.clone()).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(c, url, outsider, request.clone()).await.0,
            StatusCode::NOT_FOUND
        );
        let mut stale = request.clone();
        stale["plan"]["first"]["revision"] = json!(9);
        assert_eq!(call(c, url, key, stale).await.0, StatusCode::CONFLICT);
        for times in [
            json!([]),
            json!([0]),
            json!([times[0] + 3599]),
            json!([boundary + 367 * 86400]),
            json!(vec![boundary; 31]),
        ] {
            let mut invalid = request.clone();
            invalid["plan"]["following"] = times;
            assert_eq!(
                call(c, url, key, invalid).await.0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
    }
    let policy = |revision, deny| {
        json!({"operation":"set_usage_policy","revision":revision,"policy":{
        "budget_fen":15,"deny_over_budget":deny,"programme_fen_hour":8,"output_fen_hour":1,
        "model_fen_call":1,"calls_per_show":1}})
    };
    ok(c, url, admin, policy(1, true)).await;
    let report = inspect(c, url, key, &check).await;
    assert_eq!(report.first.estimate.additional_fen, 10);
    assert_eq!(report.first.estimate.committed_fen, 0);
    assert!(report.first.issues.is_empty());
    assert_eq!(report.later.len(), 3);
    assert_eq!(
        report
            .later
            .iter()
            .map(|s| s.estimate.committed_fen)
            .collect::<Vec<_>>(),
        [10, 0, 10]
    );
    assert_ne!(report.first.estimate.month, report.later[1].estimate.month);
    assert_eq!(report.later[0].issues, [Issue::Budget]);
    assert!(report.later[1].issues.is_empty());
    assert_eq!(report.later[2].issues, [Issue::Budget]);
    assert!(!report.clear());
    assert_eq!(counts(&db, team).await, [0; 3]);
    assert_eq!(
        call(c, url, key, book.clone()).await.0,
        StatusCode::PAYMENT_REQUIRED
    );
    assert_eq!(counts(&db, team).await, [0; 3]);

    ok(c, url, admin, policy(2, false)).await;
    let clear = inspect(c, url, key, &check).await;
    assert!(clear.clear() && clear.later[2].estimate.over());
    // A reservation in another team arrives after the operator's check.
    let blocker = ok(
        c,
        url,
        outsider,
        json!({"operation":"book","booking":{"room":remote,"route":remote_route,"revision":1,
        "start":times[3],"duration_secs":90,"request_id":"f".repeat(32)}}),
    )
    .await;
    assert_eq!(
        call(c, url, key, book.clone()).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(counts(&db, team).await, [0; 3]);
    let conflict = inspect(c, url, key, &check).await;
    assert_eq!(conflict.later[2].issues, [Issue::TargetConflict]);
    ok(
        c,
        url,
        outsider,
        json!({"operation":"stop_booking","id":blocker["id"]}),
    )
    .await;
    // Simultaneous retransmission must return one ordered set of IDs.
    let (left, right) = tokio::join!(ok(c, url, key, book.clone()), ok(c, url, key, book.clone()));
    assert_eq!(left["ids"], right["ids"]);
    assert_ne!(left["replayed"], right["replayed"]);
    let receipt = if left["replayed"] == false {
        &left
    } else {
        &right
    };
    let ids = receipt["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 4);
    assert_eq!(receipt["budget_warnings"], json!([ids[1], ids[3]]));
    assert_eq!(counts(&db, team).await, [4; 3]);
    let rows=db.query("SELECT id,starts,ends,revision,preferred_model,draft->>'opening' FROM os_schedules WHERE team=$1 ORDER BY starts",&[&team]).await.unwrap();
    for ((row, start), id) in rows.iter().zip(times).zip(ids) {
        assert_eq!(*id, row.get::<_, i64>(0));
        assert_eq!(start, row.get::<_, i64>(1));
        assert_eq!(start + 3600, row.get::<_, i64>(2));
        assert_eq!(row.get::<_, i64>(3), 1);
        assert_eq!(row.get::<_, &str>(4), "demo:3b");
        assert_eq!(row.get::<_, &str>(5), "private-opening");
    }
    let mut changed = book.clone();
    changed["plan"]["following"] = json!(&times[1..3]);
    assert_eq!(call(c, url, key, changed).await.0, StatusCode::CONFLICT);
    changed = book.clone();
    changed["plan"]["prefer_model"] = json!(false);
    assert_eq!(call(c, url, key, changed).await.0, StatusCode::CONFLICT);
    let mut another = book.clone();
    another["request_id"] = json!("c".repeat(32));
    assert_eq!(call(c, url, key, another).await.0, StatusCode::CONFLICT);
    ok(c, url, key, json!({"operation":"stop_booking","id":ids[1]})).await;
    ok(
        c,
        url,
        admin,
        json!({"operation":"set_capacity","limit":1,"room":room}),
    )
    .await;
    let occupied = inspect(c, url, key, &check).await;
    assert!(occupied.first.issues.contains(&Issue::Capacity));
    assert!(occupied.first.issues.contains(&Issue::RoomConflict));
    assert!(occupied.later[0].issues.is_empty());

    // A lost response can outlive the service process and the room revision.
    ok(
        c,
        url,
        key,
        json!({"operation":"update_room","id":room,"change":{"revision":1,
        "draft":{"title":"New version","opening":"changed","rundown":{}}}}),
    )
    .await;
    drop(_service);
    let (_restarted, endpoint) = start(dsn);
    let url = endpoint.as_str();
    let replay = ok(c, url, key, book.clone()).await;
    assert_eq!(replay["ids"], receipt["ids"]);
    assert_eq!(replay["replayed"], true);
    let calendar = ok(c, url, key, json!({"operation":"calendar","room":room})).await;
    let shows = calendar["shows"].as_array().unwrap();
    assert_eq!(shows.len(), 4);
    assert_eq!(shows.iter().filter(|s| s["state"] == "queued").count(), 3);
    assert!(
        shows
            .iter()
            .any(|s| s["id"] == ids[1] && s["state"] == "cancelled")
    );
    assert_eq!(counts(&db, team).await, [4; 3]);
    // Exercise the upper bound, including two-digit ordinals. Every day
    // uses the same saved revision, with a new sequence of show IDs.
    let mut full = book.clone();
    full["request_id"] = json!("b".repeat(32));
    full["plan"]["first"]["start"] = json!(boundary + 10 * 86400);
    full["plan"]["first"]["revision"] = json!(2);
    full["plan"]["following"] = json!(
        (11..=40)
            .map(|day| boundary + day * 86400i64)
            .collect::<Vec<_>>()
    );
    let max_report = inspect(
        c,
        url,
        key,
        &json!({"operation":"check_series","plan":full["plan"]}),
    )
    .await;
    assert!(max_report.clear() && max_report.later.len() == 30);
    let began = std::time::Instant::now();
    let max_batch = ok(c, url, key, full.clone()).await;
    let elapsed = began.elapsed().as_millis();
    let many = max_batch["ids"].as_array().unwrap();
    assert_eq!(many.len(), 31);
    assert!(
        many.windows(2)
            .all(|ids| ids[0].as_i64().unwrap() < ids[1].as_i64().unwrap())
    );
    assert_eq!(ok(c, url, key, full).await["ids"], max_batch["ids"]);
    assert_eq!(counts(&db, team).await, [35; 3]);
    let frozen:i64=db.query_one("SELECT count(*) FROM os_schedules WHERE team=$1 AND revision=1 AND draft->>'opening'='private-opening'",&[&team]).await.unwrap().get(0);
    assert_eq!(frozen, 4);
    eprintln!(
        "Series evidence {}",
        json!({"shows":4,"rate_rows":4,"audit_entries":4,"retries":2,
        "queued_after_cancel":3,"monthly_prior_fen":[0,10,0,10],"warning_count":2,
        "rolled_back":["budget","last_target_conflict"],"viewer_denied":true,"cross_team_hidden":true,
        "capacity_detected":true,"restarted":true,"frozen":frozen,"max_batch":many.len(),"max_batch_ms":elapsed,"final_rows":35})
    );
    drop(db);
    poll.await.unwrap().unwrap();
}
