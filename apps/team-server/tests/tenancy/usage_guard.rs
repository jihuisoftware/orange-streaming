//! Exercise the real checkpoint statements against an isolated database.
//! The two fixture generations do not start a worker or publish to a platform.
use super::*;
use orange_program::usage::{Detail, Report, Sample};

async fn checkpoint(db: &tokio_postgres::Client, show: i64, generation: i32, s: &Sample) -> u64 {
    let outputs = serde_json::to_string(&s.outputs).unwrap();
    db.execute(
        include_str!("../../src/usage_checkpoint.sql"),
        &[
            &show,
            &generation,
            &s.sequence,
            &s.programme_frames,
            &s.model_calls,
            &outputs,
            &s.sealed,
            &s.gpu_engine_ms,
            &s.gpu_sample_ms,
        ],
    )
    .await
    .unwrap()
}
async fn warning(
    db: &tokio_postgres::Client,
    show: i64,
    generation: i32,
    count: i64,
    issue: &str,
) -> u64 {
    db.execute(
        include_str!("../../src/usage_warning.sql"),
        &[&show, &generation, &count, &issue],
    )
    .await
    .unwrap()
}

async fn claim(
    db: &tokio_postgres::Client,
    show: i64,
    generation: i32,
    runner: &str,
    began: i64,
) -> i64 {
    let node: i64 = db
        .query_one(
            "INSERT INTO os_nodes(name,slots,hardware) VALUES($1,1,'{}') RETURNING id",
            &[&format!("meter-{runner}")],
        )
        .await
        .unwrap()
        .get(0);
    db.execute(
        "INSERT INTO os_team_nodes(team,node) SELECT team,$2 FROM os_schedules WHERE id=$1",
        &[&show, &node],
    )
    .await
    .unwrap();
    db.execute("INSERT INTO os_node_routes(team,room,route,node) SELECT team,room,route,$2 FROM os_schedules WHERE id=$1",&[&show,&node]).await.unwrap();
    db.execute("INSERT INTO os_node_workers(route,node,runner,seen_at) SELECT route,$2,$3,$4 FROM os_schedules WHERE id=$1",&[&show,&node,&runner,&began]).await.unwrap();
    db.execute(
        "UPDATE os_schedules SET attempts=$2,node=$3,runner=$4 WHERE id=$1",
        &[&show, &generation, &node, &runner],
    )
    .await
    .unwrap();
    db.execute("INSERT INTO os_playout_runs(schedule,generation,runner,began,node,usage_rejected) VALUES($1,$2,$3,$4,$5,0)",&[&show,&generation,&runner,&began,&node]).await.unwrap();
    node
}

pub(super) async fn verify(dsn: &str, client: &Client, url: &str, outsider: &str) {
    let owner = admin(dsn, "计量复核");
    let key = owner["token"].as_str().unwrap();
    let room = ok(
        client,
        url,
        key,
        json!({"operation":"create_room","request_id":format!("{:032x}",0x17),
        "draft":{"title":"计量检查场","opening":"","rundown":{}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let (db, connection) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let connection = tokio::spawn(connection);
    let version: i32 = db
        .query_one("SELECT max(version) FROM os_schema", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(version, 15);
    let show:i64=db.query_one("WITH route AS (
        INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        SELECT team,id,'meter-test','meter-test',ARRAY['one','two'],946684800 FROM os_rooms WHERE id=$1
        RETURNING id)
        INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts)
        SELECT r.team,r.id,route.id,r.created_by,'meter-test',946684800,946684800,946685000,1,'{}','ended',0
        FROM os_rooms r CROSS JOIN route WHERE r.id=$1 RETURNING id",&[&room]).await.unwrap().get(0);
    db.execute(
        "INSERT INTO os_show_rates VALUES ($1,3600,1800,17,10,2)",
        &[&show],
    )
    .await
    .unwrap();
    let first = claim(&db, show, 1, "one", 946684800).await;

    let base = json!({"sequence":200,"programme_frames":50,"model_calls":1,
        "gpu_engine_ms":110,"gpu_sample_ms":2000,"sealed":false,
        "outputs":{"first":{"frames":50,"bytes":2500,"retries":3},"second":{"frames":45,"bytes":2300,"retries":2}}});
    let sample = |v: Value| serde_json::from_value::<Sample>(v).unwrap();
    let mut s = sample(base.clone());
    let mut invalid = s.clone();
    invalid.outputs.remove("second");
    assert_eq!(checkpoint(&db, show, 1, &invalid).await, 0);
    invalid = s.clone();
    invalid.outputs.get_mut("first").unwrap().bytes = -1;
    assert_eq!(checkpoint(&db, show, 1, &invalid).await, 0);
    assert_eq!(checkpoint(&db, show, 1, &s).await, 1);
    assert_eq!(checkpoint(&db, show, 1, &s).await, 0);

    for path in [
        "/outputs/first/frames",
        "/outputs/second/bytes",
        "/outputs/second/retries",
        "/gpu_engine_ms",
        "/gpu_sample_ms",
        "/programme_frames",
        "/model_calls",
    ] {
        let mut value = base.clone();
        value["sequence"] = json!(201);
        let n = value.pointer(path).unwrap().as_i64().unwrap();
        *value.pointer_mut(path).unwrap() = json!(n - 1);
        assert_eq!(checkpoint(&db, show, 1, &sample(value)).await, 0, "{path}");
    }
    invalid = s.clone();
    invalid.sequence += 1;
    let previous = invalid.outputs.remove("first").unwrap();
    invalid.outputs.insert("substitute".into(), previous);
    assert_eq!(checkpoint(&db, show, 1, &invalid).await, 0);
    invalid = s.clone();
    invalid.sealed = true;
    invalid.gpu_engine_ms = Some(112);
    assert_eq!(checkpoint(&db, show, 1, &invalid).await, 0);
    assert_eq!(warning(&db, show, 1, 2, "stale_sequence").await, 1);
    assert_eq!(warning(&db, show, 1, 2, "malformed").await, 0);
    assert_eq!(warning(&db, show, 1, 1, "malformed").await, 0);
    assert_eq!(warning(&db, show, 1, 3, "counter_regression").await, 1);
    let status = json!({"delivery":[{"destination":"first","connection":1,"state":"sending",
        "transport":"rtmp","platform":"custom","meter":{"bytes":-1,"frames":0,"retries":0}}]});
    db.execute(
        "INSERT INTO os_control_status(schedule,generation,value) VALUES ($1,1,$2::text::jsonb)",
        &[&show, &status.to_string()],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_schedules SET state='sending',heartbeat=extract(epoch FROM now())::bigint,ends=extract(epoch FROM now())::bigint+180 WHERE id=$1",
        &[&show],
    )
    .await
    .unwrap();
    let query = json!({"operation":"console","id":show});
    assert_eq!(
        call(client, url, outsider, query.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let console = ok(client, url, key, query).await;
    assert_eq!(console["usage_rejected"], 3);
    assert_eq!(console["usage_issue"], "counter_regression");
    assert_eq!(console["delivery"][0]["meter"], base["outputs"]["first"]);
    db.execute(
        "UPDATE os_schedules SET state='ended',ends=946685000 WHERE id=$1",
        &[&show],
    )
    .await
    .unwrap();

    db.execute(
        "UPDATE os_playout_runs SET ended=946684803 WHERE schedule=$1",
        &[&show],
    )
    .await
    .unwrap();
    s.sealed = true;
    assert_eq!(checkpoint(&db, show, 1, &s).await, 0);
    assert_eq!(warning(&db, show, 1, 8, "malformed").await, 0);
    let second = claim(&db, show, 2, "two", 946684806).await;
    assert_eq!(checkpoint(&db, show, 1, &s).await, 0);
    s.sealed = false;
    assert_eq!(checkpoint(&db, show, 2, &s).await, 1);
    s.sequence += 1;
    s.outputs.get_mut("second").unwrap().bytes += 15;
    assert_eq!(checkpoint(&db, show, 2, &s).await, 1);
    s.sealed = true;
    assert_eq!(checkpoint(&db, show, 2, &s).await, 1);
    assert_eq!(checkpoint(&db, show, 2, &s).await, 0);
    db.execute(
        "UPDATE os_playout_runs SET ended=946684809 WHERE schedule=$1 AND generation=2",
        &[&show],
    )
    .await
    .unwrap();
    let request = json!({"operation":"usage_detail","id":show});
    assert_eq!(
        call(client, url, outsider, request.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let runs: Vec<Detail> =
        serde_json::from_value(ok(client, url, key, request).await["generations"].clone()).unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].node, Some(first));
    assert_eq!(runs[1].node, Some(second));
    assert_eq!(runs[0].rejected, Some(3));
    assert_eq!(runs[0].issue.as_deref(), Some("counter_regression"));
    assert_eq!(runs[0].sample.as_ref().unwrap(), &sample(base));
    assert_eq!(runs[1].rejected, Some(0));
    let renewed = ok(client, url, key, json!({"operation":"console","id":show})).await;
    assert_eq!(renewed["usage_rejected"], 0);
    assert!(renewed["usage_issue"].is_null());
    assert_eq!(runs[1].sample.as_ref(), Some(&s));
    assert_eq!(runs[1].ended_utc.as_deref(), Some("2000-01-01 00:00:09"));
    let report: Report = serde_json::from_value(
        ok(
            client,
            url,
            key,
            json!({"operation":"usage","room":room,"month":"2000-01"}),
        )
        .await,
    )
    .unwrap();
    assert_eq!(report.lines.len(), 1);
    assert_eq!(report.totals.rejected, 3);
    assert_eq!(report.lines[0].rejected, 3);
    assert_eq!(report.lines[0].coverage, "partial");
    assert_eq!(report.totals.programme_ms, 4000);
    assert_eq!(report.totals.output_ms, 7600);
    assert_eq!(report.totals.model_calls, 2);
    assert_eq!(report.totals.media_bytes, 9615);
    assert_eq!(report.totals.gpu_engine_ms, Some(220));
    assert_eq!(report.scope_fen, 42);

    let csv = client
        .post(format!("{url}/usage.csv"))
        .bearer_auth(key)
        .json(&json!({"room":room,"month":"2000-01"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    let rows: Vec<std::collections::HashMap<String, String>> =
        csv::Reader::from_reader(csv.as_bytes())
            .deserialize()
            .collect::<Result<_, _>>()
            .unwrap();
    let check = orange_program::usage::audit::verify(csv.as_bytes()).unwrap();
    assert_eq!(
        (check.partial, check.cost_fen, check.rejected_checkpoints),
        (1, 42, 3)
    );
    assert_eq!(rows.len(), 7);
    assert_eq!(rows[0]["rejected_checkpoints"], "3");
    assert_eq!(rows[0]["cost_fen"], "42");
    assert_eq!(rows[1]["last_checkpoint_issue"], "counter_regression");
    assert_eq!(rows[1]["began_utc"], "2000-01-01 00:00:00");
    assert!(rows.iter().skip(1).all(|r| r["cost_fen"].is_empty()));
    assert!(!csv.contains("substitute"));
    eprintln!(
        "PostgreSQL v{version}: two generations, three reported rejections, one partial show, 42 fen, 7 scoped CSV rows."
    );
    drop(db);
    connection.await.unwrap().unwrap();
}
