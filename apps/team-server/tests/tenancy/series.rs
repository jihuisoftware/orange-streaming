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
    let previous = std::env::var_os("ORANGE_TEST_PRIOR_SERIES");
    let initial = || previous.as_ref().map(Command::new).unwrap_or_else(server);
    let owner = bootstrap(dsn, "Series A", initial());
    let other = bootstrap(dsn, "Series B", initial());
    let admin = owner["token"].as_str().unwrap();
    let outsider = other["token"].as_str().unwrap();
    let (_service, url) = start_with(dsn, initial());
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
    let schema = || async {
        db.query_one("SELECT max(version) FROM os_schema", &[])
            .await
            .unwrap()
            .get::<_, i32>(0)
    };
    let prior = schema().await;
    if previous.is_some() {
        assert_eq!(prior, 25);
    }
    drop(_service);
    let (_restarted, endpoint) = start(dsn);
    let url = endpoint.as_str();
    assert_eq!(
        schema().await as usize,
        orange_program::team::DATABASE_SCHEMA
    );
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
    let page = |kind: &str, id: &Value| json!({"operation":"browse_calendar","room":room,"page":{"kind":kind,"id":id}});
    let change = |n: usize, expected: i64, start: i64| json!({"operation":"reschedule","id":ids[n],"expected":expected,"start":start});
    let original = times[0];
    let proposed = original + 900;
    let first = change(0, 0, proposed);
    assert_eq!(
        call(c, url, viewer, first.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, outsider, first.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, outsider, page("exact", &ids[0])).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, outsider, page("series", &ids[0])).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, key, change(1, 0, proposed)).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, key, change(0, 0, times[2])).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, key, change(0, 0, 0)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let target = boundary + 4 * 86400;
    ok(c, url, admin, policy(3, true)).await;
    assert_eq!(
        call(c, url, key, change(0, 0, target)).await.0,
        StatusCode::PAYMENT_REQUIRED
    );
    let inspect_time = || async {
        let row=db.query_one("SELECT s.starts,s.ends,s.requested_start,s.time_revision,w.starts,r.programme_fen_hour
            FROM os_schedules s JOIN os_alert_watch w ON w.schedule=s.id JOIN os_show_rates r ON r.schedule=s.id WHERE s.id=$1",
            &[&ids[0].as_i64().unwrap()]).await.unwrap();
        [
            row.get::<_, i64>(0),
            row.get(1),
            row.get(2),
            row.get(3),
            row.get(4),
            row.get(5),
        ]
    };
    assert_eq!(
        inspect_time().await,
        [original, original + 3600, original, 0, original, 8]
    );
    // Two edits to the same revision compete. The new window overlaps its
    // own original reservation, with team capacity restricted to one.
    let (a, b) = tokio::join!(
        call(c, url, key, first.clone()),
        call(c, url, admin, change(0, 0, original + 1800))
    );
    assert!(matches!(
        (a.0, b.0),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    let (winner, retry) = if a.0 == StatusCode::OK {
        (proposed, first.clone())
    } else {
        (original + 1800, change(0, 0, original + 1800))
    };
    assert_eq!(ok(c, url, key, retry).await["time_revision"], 1);
    assert_eq!(
        inspect_time().await,
        [winner, winner + 3600, original, 1, winner, 8]
    );
    ok(c, url, key, change(0, 1, original)).await;
    assert_eq!(call(c, url, key, first).await.0, StatusCode::CONFLICT);
    ok(c, url, admin, policy(4, false)).await;
    let moved = ok(c, url, key, change(0, 2, target)).await;
    assert_eq!(moved["time_revision"], 3);
    assert_eq!(moved["series_number"], 1);
    assert_eq!(moved["revision"], 1);
    assert_eq!(moved["preferred_model"], "demo:3b");
    assert!(moved["budget_warning"].is_string());
    assert_eq!(
        inspect_time().await,
        [target, target + 3600, original, 3, target, 8]
    );
    for request in [
        json!({"operation":"stop_booking","id":ids[0]}),
        json!({"operation":"stop_booking","id":ids[0],"expected":0}),
    ] {
        assert_eq!(call(c, url, key, request).await.0, StatusCode::CONFLICT);
    }
    assert_eq!(ok(c, url, key, book).await["ids"], receipt["ids"]);
    let related = ok(c, url, viewer, page("series", &ids[1])).await;
    assert!(!related.to_string().contains("series-ffff"));
    let siblings = related["shows"].as_array().unwrap();
    assert_eq!(
        siblings.iter().map(|s| s["id"].clone()).collect::<Vec<_>>(),
        *ids
    );
    assert_eq!(siblings[0]["starts"], target);
    assert_eq!(siblings[1]["state"], "cancelled");
    assert_eq!(siblings[2]["starts"], times[2]);
    let moves: i64 = db
        .query_one(
            "SELECT count(*) FROM os_events WHERE team=$1 AND action='show_rescheduled'",
            &[&team],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(moves, 3);
    assert_eq!(counts(&db, team).await, [35; 3]);
    ok(
        c,
        url,
        key,
        json!({"operation":"stop_booking","id":ids[0],"expected":3}),
    )
    .await;
    db.execute("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state)
        SELECT team,id,$2,created_by,'old-'||n,1,1,2,revision,jsonb_build_object('title',title),'cancelled'
        FROM os_rooms CROSS JOIN generate_series(1,205)n WHERE id=$1",&[&room,&route]).await.unwrap();
    let home = ok(c, url, viewer, json!({"operation":"calendar","room":room})).await;
    assert_eq!(home["shows"].as_array().unwrap().len(), 200);
    let mut before = Value::Null;
    let mut seen = vec![];
    let mut pages = vec![];
    loop {
        let result=ok(c,url,viewer,json!({"operation":"browse_calendar","room":room,"page":{"kind":"recent","before":before}})).await;
        let list = result["shows"].as_array().unwrap();
        pages.push(list.len());
        seen.extend(list.iter().map(|s| s["id"].as_i64().unwrap()));
        if result["more"] == false {
            break;
        }
        before = list.last().unwrap()["id"].clone();
    }
    assert_eq!(pages, [50, 50, 50, 50, 40]);
    assert!(seen.windows(2).all(|w| w[0] > w[1]));
    let exact = ok(c, url, viewer, page("exact", &json!(seen[202]))).await;
    assert_eq!(exact["shows"].as_array().unwrap().len(), 1);
    assert_eq!(exact["shows"][0]["id"], seen[202]);
    eprintln!(
        "Retime evidence {}",
        json!({"prior":prior,"schema":schema().await,"pages":pages,"total":seen.len(),
        "moves":moves,"same_id":true,"frozen_rate":8,"preserved_request":true,"conflict_rollback":true,
        "budget_rollback":true,"watch_aligned":true,"stale_cancel_rejected":true,"concurrent_winners":1,"related":siblings.len()})
    );
    drop(db);
    poll.await.unwrap().unwrap();
}
