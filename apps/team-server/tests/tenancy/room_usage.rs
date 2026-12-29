//! Real service, isolated PostgreSQL and deterministic per-generation
//! readings. The times and rates are fixtures, not actual costs.
use super::*;
use orange_program::usage::{Report, RoomOrder, RoomQuery};

fn scope(month: &str, room: Option<i64>) -> Value {
    json!({"operation":"usage","month":month,"room":room})
}

async fn read(c: &Client, url: &str, key: &str, q: Value) -> Report {
    let r = ok(c, url, key, q).await;
    assert!(!r.to_string().contains("private-room"));
    serde_json::from_value(r).unwrap()
}

async fn seed(db: &tokio_postgres::Client, room: i64, index: i32) {
    // In room 1 each 0.6 fen show rounds to 1 independently. Room 2 has
    // two generations of ONE show, including an unsealed second generation.
    let (attempts, state, count) = match index {
        2 => (2, "ended", 1),
        3 => (0, "cancelled", 1),
        4 => (0, "queued", 1),
        1 => (1, "ended", 101),
        _ => (1, "ended", 1),
    };
    db.execute("WITH route AS (
          INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
          SELECT team,id,'private-route','test',ARRAY['one','two'],4102444800 FROM os_rooms WHERE id=$1
          RETURNING id)
        INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts)
        SELECT r.team,r.id,route.id,r.created_by,'sample-'||r.id||'-'||n,4102444800+n*60,4102444800+n*60,
               4102444860+n*60,1,'{}',$2,$3
        FROM os_rooms r CROSS JOIN route CROSS JOIN generate_series(1,$4::integer) n WHERE r.id=$1",
        &[&room,&state,&attempts,&count]).await.unwrap();
    if index != 3 {
        db.execute(
            "INSERT INTO os_show_rates SELECT id,3600,1800,17,1,2 FROM os_schedules WHERE room=$1",
            &[&room],
        )
        .await
        .unwrap();
    }
    db.execute("INSERT INTO os_playout_runs(schedule,generation,runner,began,ended,usage_rejected,usage_issue)
        SELECT id,g,'fixture',starts,ends,
               CASE WHEN $2::integer IN (2,5) AND g=1 THEN 3 ELSE 0 END,
               CASE WHEN $2 IN (2,5) AND g=1 THEN 'invalid_count' END
        FROM os_schedules CROSS JOIN LATERAL generate_series(1,attempts) g WHERE room=$1",
        &[&room,&index]).await.unwrap();
    db.execute(r#"INSERT INTO os_usage_generations(schedule,generation,sequence,programme_frames,model_calls,outputs,gpu_engine_ms,gpu_sample_ms,sealed)
        SELECT r.schedule,r.generation,1,
               CASE WHEN $2::integer=2 THEN 25 ELSE 10 END,
               CASE WHEN $2=2 THEN 1 ELSE 0 END,
               CASE WHEN $2=2 THEN '{"one":{"frames":25,"bytes":1000,"retries":2},"two":{"frames":25,"bytes":1000,"retries":0}}'::jsonb
                    ELSE '{"one":{"frames":10,"bytes":100,"retries":0}}'::jsonb END,
               CASE $2 WHEN 2 THEN 500 WHEN 5 THEN 0 END,
               CASE $2 WHEN 2 THEN 1000 WHEN 5 THEN 400 ELSE 0 END,
               r.generation=1
        FROM os_playout_runs r JOIN os_schedules s ON s.id=r.schedule WHERE s.room=$1"#,
        &[&room,&index]).await.unwrap();
}

pub(super) async fn verify(dsn: &str) {
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let poll = tokio::spawn(conn);
    let owner = admin(dsn, "Usage A");
    let other = admin(dsn, "Usage B");
    let key = owner["token"].as_str().unwrap();
    let outsider = other["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let schema: i32 = db
        .query_one("SELECT max(version) FROM os_schema", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(schema as usize, orange_program::team::DATABASE_SCHEMA);
    let client = Client::builder().no_proxy().build().unwrap();
    let user = ok(
        &client,
        &url,
        key,
        json!({"operation":"invite","invite":{"name":"Review","role":"viewer"}}),
    )
    .await;
    let view = user["token"].as_str().unwrap();
    let mut ids = vec![];
    for index in 1..=23 {
        let auth = if index == 23 { outsider } else { key };
        let room = ok(
            &client,
            &url,
            auth,
            json!({"operation":"create_room","request_id":format!("{index:032x}"),
            "draft":{"title":format!("private-room-{index}"),"opening":"","rundown":{}}}),
        )
        .await["id"]
            .as_i64()
            .unwrap();
        seed(&db, room, index).await;
        ids.push(room);
    }
    let q = scope("2100-01", None);
    let all = read(&client, &url, view, q.clone()).await;
    assert_eq!(
        (all.spent_fen, all.committed_fen, all.scope_fen, all.unknown),
        (157, 294, 157, 2)
    );
    assert_eq!(
        (
            all.totals.programme_ms,
            all.totals.output_ms,
            all.totals.model_calls,
            all.totals.retries
        ),
        (49600, 51600, 2, 4)
    );
    assert_eq!(
        (
            all.totals.gpu_engine_ms,
            all.totals.gpu_sample_ms,
            all.totals.rejected
        ),
        (Some(1000), 2400, 6)
    );
    assert!(all.more && all.lines.len() == 100);
    let page = all.by_room.unwrap();
    assert_eq!(
        (page.count, page.flagged, page.shows, page.reserved_fen),
        (22, 3, 122, 137)
    );
    assert_eq!(page.items.len(), 20);
    assert!(page.more());
    assert_eq!(page.items[0].room, ids[3]);
    assert_eq!((page.items[1].cost_fen, page.items[1].shows), (101, 101));
    assert!(page.items[1].totals.gpu_engine_ms.is_none());
    let multi = &page.items[2];
    assert_eq!(
        (multi.room, multi.shows, multi.cost_fen, multi.partial),
        (ids[1], 1, 38, 1)
    );
    assert_eq!(multi.totals.media_bytes, 4000);
    assert_eq!(multi.totals.gpu_engine_ms, Some(1000));
    let mut more = q.clone();
    more["after"] = all.lines[99].show.into();
    more["comparison"] = json!({"page":1});
    let next = read(&client, &url, view, more).await;
    assert_eq!(next.lines.len(), 22);
    let tail = next.by_room.unwrap();
    assert_eq!(tail.items.len(), 2);
    assert!(!tail.more());
    let mut observed = page
        .items
        .iter()
        .chain(&tail.items)
        .map(|r| r.room)
        .collect::<Vec<_>>();
    observed.sort();
    assert_eq!(observed, ids[..22]);
    // The export is intentionally unchanged. A second read of this stable
    // fixture must reconcile by summing only show rows, never generations.
    let response = client
        .post(format!("{url}/usage.csv"))
        .bearer_auth(view)
        .json(&json!({"month":"2100-01","room":null}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let export = response.bytes().await.unwrap();
    let mut by_room = std::collections::BTreeMap::new();
    for row in csv::Reader::from_reader(export.as_ref())
        .deserialize::<std::collections::HashMap<String, String>>()
    {
        let row = row.unwrap();
        if row["row_kind"] == "show" {
            let (count, spent, unmetered) = by_room
                .entry(row["room"].parse::<i64>().unwrap())
                .or_insert((0_i64, 0_i64, 0_i64));
            *count += 1;
            if row["coverage"] == "unmetered" {
                assert!(row["cost_fen"].is_empty());
                *unmetered += 1;
            } else {
                *spent += row["cost_fen"].parse::<i64>().unwrap();
            }
        } else {
            assert!(row["cost_fen"].is_empty());
        }
    }
    assert_eq!(by_room.len(), 22);
    for r in page.items.iter().chain(&tail.items) {
        assert_eq!(by_room[&r.room], (r.shows, r.cost_fen, r.unmetered));
    }
    let mut review = q.clone();
    review["comparison"] = json!({"review_only":true,"order":"retries"});
    review["after"] = i64::MAX.into();
    let flagged = read(&client, &url, view, review).await;
    assert!(flagged.lines.is_empty());
    assert_eq!(flagged.scope_fen, 157);
    let issues = flagged.by_room.unwrap();
    assert_eq!(issues.matching(), 3);
    assert_eq!(
        issues.items.iter().map(|r| r.room).collect::<Vec<_>>(),
        [ids[1], ids[2], ids[4]]
    );
    assert_eq!(issues.items[1].unmetered, 1);
    assert_eq!(issues.items[2].totals.gpu_engine_ms, Some(0));
    let mut duration = q.clone();
    duration["comparison"] = json!(RoomQuery {
        order: RoomOrder::Programme,
        ..Default::default()
    });
    let sorted = read(&client, &url, view, duration).await;
    assert_eq!(sorted.by_room.unwrap().items[0].room, ids[0]);
    let only = read(&client, &url, view, scope("2100-01", Some(ids[3]))).await;
    assert_eq!(
        (only.scope_fen, only.spent_fen, only.committed_fen),
        (0, 157, 294)
    );
    let one = only.by_room.unwrap();
    assert_eq!((one.count, one.shows, one.reserved_fen), (1, 1, 137));
    let empty = read(&client, &url, view, scope("2100-02", None)).await;
    assert!(empty.by_room.unwrap().items.is_empty() && empty.lines.is_empty());
    let other = read(&client, &url, outsider, q.clone()).await;
    assert_eq!(other.by_room.unwrap().count, 1);
    assert_eq!(
        call(&client, &url, outsider, scope("2100-01", Some(ids[1])))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let mut invalid = scope("2100-01", Some(ids[0]));
    invalid["comparison"] = json!({"page":1});
    assert_eq!(
        call(&client, &url, view, invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    ok(&client,&url,key,json!({"operation":"change_member","id":user["id"],"change":{"role":"viewer","active":false}})).await;
    assert!(matches!(
        call(&client, &url, view, q).await.0,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    eprintln!(
        "Room usage evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"teams":2,"schema":schema,"csv_rooms_checked":by_room.len(),
        "rooms":page.count,"shows":page.shows,"flagged":page.flagged,"room_pages":[page.items.len(),tail.items.len()],
        "show_pages":[all.lines.len(),next.lines.len()],"spent_fen":all.spent_fen,"reserved_fen":page.reserved_fen,
        "totals":all.totals,"unknown":all.unknown,"generation_cost_fen":multi.cost_fen,
        "viewer_revoked":true,"other_team_refused":true,"missing_gpu_distinct":true,"empty_show_page_checked":true})
    );
    drop(db);
    poll.await.unwrap().unwrap();
}
