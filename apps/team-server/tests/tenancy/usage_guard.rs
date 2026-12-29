//! Exercise the real checkpoint statements against an isolated database.
//! The two fixture generations do not start a worker or publish to a platform.
#[path = "recovery_guard.rs"]
mod recovery_guard;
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
    assert_eq!(version as usize, orange_program::team::DATABASE_SCHEMA);
    let show:i64=db.query_one("WITH route AS (
        INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        SELECT team,id,'meter-test','meter-test',ARRAY['one','two'],946684800 FROM os_rooms WHERE id=$1
        RETURNING id)
        INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts)
        SELECT r.team,r.id,route.id,r.created_by,'meter-test',946684800,946684800,946685000,1,'{\"title\":\"fixture\"}','ended',0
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
    recovery_guard::verify(&db, client, url, key, outsider, show).await;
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
    quality_archive(&db, client, url, key, outsider, show).await;
    drop(db);
    connection.await.unwrap().unwrap();
}

async fn quality_archive(
    db: &tokio_postgres::Client,
    client: &Client,
    url: &str,
    key: &str,
    outsider: &str,
    show: i64,
) {
    let get = |token: &str| {
        client
            .post(format!("{url}/quality.csv"))
            .bearer_auth(token)
            .json(&json!({"show":show}))
            .send()
    };
    assert_eq!(get(outsider).await.unwrap().status(), StatusCode::NOT_FOUND);
    assert_eq!(
        get("invalid").await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let download = || async {
        let r = get(key).await.unwrap().error_for_status().unwrap();
        assert_eq!(r.headers()["cache-control"], "no-store");
        let bytes = r.bytes().await.unwrap();
        assert!(bytes.starts_with(b"\xef\xbb\xbfroom,schedule,generation,"));
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        let audit = orange_program::output_minutes::audit::verify(bytes.as_ref()).unwrap();
        assert_eq!(audit.schedule, show);
        assert_eq!(audit.generations, 2);
        if audit.rows == 2 {
            assert_eq!(audit.generations_without_output, 2);
        } else {
            assert_eq!(audit.output_minutes, 1442);
            assert_eq!(audit.missing_minutes, 1);
            assert_eq!(audit.open_minutes, 1);
            assert_eq!(audit.resource_minutes, 2);
            assert_eq!(audit.cpu_us, 1300);
            assert_eq!(audit.measured_ms, 120000);
            assert_eq!(audit.peak_rss_bytes, Some(23456));
            assert_eq!(audit.skipped_frames, 2884);
            assert_eq!(audit.retries, 1442);
            assert_eq!(audit.queue_peak, Some(4));
            // Slot 1 sends one frame per minute. The resource-only minute
            // is a break in coverage and must not produce a two-minute gap.
            assert_eq!(audit.max_video_gap_ms, Some(60_000));
            let longest = audit.longest_boundary.unwrap();
            assert_eq!(
                (
                    longest.generation,
                    longest.destination,
                    longest.from_ms,
                    longest.to_ms
                ),
                (2, 1, 1, 60_001)
            );
            assert_eq!(audit.final_video[1].last_frame_ms, None);
            assert_eq!(audit.final_video[1].quiet_ms, (1441 - 77) * 60_000);
            let lines = String::from_utf8_lossy(&bytes);
            let truncated = lines.lines().take(2885).collect::<Vec<_>>().join("\n");
            assert!(orange_program::output_minutes::audit::verify(truncated.as_bytes()).is_err());
            let corrupt = lines.replacen("1.500", "5.000", 1);
            assert!(orange_program::output_minutes::audit::verify(corrupt.as_bytes()).is_err());
        }
        csv::Reader::from_reader(bytes.as_ref())
            .deserialize::<std::collections::HashMap<String, String>>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let empty = download().await;
    assert_eq!(empty.len(), 2);
    assert!(
        empty
            .iter()
            .all(|row| row["destination"].is_empty() && row["skipped_frames"].is_empty())
    );
    let write = |generation: i32, minute: i64, duration_ms: i32, closed: bool, amount: i64| {
        json!({
            "generation":generation,"minute":minute,"duration_ms":duration_ms,"closed":closed,
            "lanes":[{"id":"private-a","bytes":amount,"frames":1,"retries":0,"lagged_packets":0,"skipped_frames":2,
                "target_fps":25,"first_video_ms":1,"last_video_ms":1,
                "queue_reads":4,"queue_sum":6,"queue_peak":4,"max_age_ms":18},
                {"id":"private-b","bytes":0,"frames":0,"target_fps":25,"retries":1,"skipped_frames":0,"lagged_packets":0,
                "queue_reads":0,"queue_sum":0,"queue_peak":0,"max_age_ms":0}]
        })
    };
    let checkpoint = |g: i32, rows: Vec<Value>| async move {
        db.execute(
            include_str!("../../src/output_checkpoint.sql"),
            &[&show, &g, &serde_json::json!(rows).to_string()],
        )
        .await
        .unwrap()
    };
    assert_eq!(checkpoint(1, vec![write(1, 0, 3000, false, 100)]).await, 1);
    assert_eq!(checkpoint(1, vec![write(1, 0, 1000, false, 10)]).await, 0);
    assert_eq!(checkpoint(2, vec![write(2, 0, 60000, false, 250)]).await, 1);
    assert_eq!(
        checkpoint(
            2,
            vec![write(2, 0, 60000, true, 300), write(2, 1, 20, false, 50)]
        )
        .await,
        2
    );
    assert_eq!(checkpoint(2, vec![write(2, 0, 60000, true, 600)]).await, 0);
    let minutes = (1..=1441)
        .filter(|&i| i != 77)
        .map(|i| write(2, i, 60000, true, 400))
        .collect();
    assert_eq!(checkpoint(2, minutes).await, 1440);
    db.execute(
        "INSERT INTO os_process_minutes(schedule,generation,minute,elapsed_ms,stats)
        VALUES ($1,2,77,4680000,jsonb_build_object('measured_ms',60000,'cpu_us',400,'rss_bytes',12345,'peak_rss_bytes',12345,'samples',12,'missing',0,'longest_gap_ms',5000)),
               ($1,2,0,60000,jsonb_build_object('minute',0,'elapsed_ms',60000,'observed_at_ms',946684860000,'measured_ms',60000,'cpu_us',900,'rss_bytes',23456,'peak_rss_bytes',23456,'samples',12,'missing',0,'longest_gap_ms',5000,
                'graphics',jsonb_build_object('samples',10,'nonlocal_samples',6,'over_budget_samples',2,'peak_local_bytes',4000,'peak_nonlocal_bytes',0,'latest',null)))",
        &[&show],
    )
    .await
    .unwrap();
    let rows = download().await;
    assert_eq!(rows.len(), 2885);
    assert!(!rows[2].contains_key("gpu_samples"));
    let extended = client
        .post(format!("{url}/quality.csv"))
        .bearer_auth(key)
        .header(orange_program::resources::GRAPHICS_HEADER, "1")
        .json(&json!({"show":show}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let audit = orange_program::output_minutes::audit::verify(extended.as_ref()).unwrap();
    let gpu = audit.graphics.unwrap();
    assert_eq!(
        (
            gpu.minutes,
            gpu.samples,
            gpu.nonlocal_samples,
            gpu.over_budget_samples
        ),
        (1, 10, 6, 2)
    );
    assert_eq!(
        (gpu.peak_local_bytes, gpu.peak_nonlocal_bytes),
        (4000, Some(0))
    );
    let invalid =
        String::from_utf8_lossy(&extended).replacen(",10,6,2,4000,0", ",10,6,2,4001,0", 1);
    assert!(orange_program::output_minutes::audit::verify(invalid.as_bytes()).is_err());
    let new_history = client
        .post(url)
        .bearer_auth(key)
        .header(orange_program::resources::GRAPHICS_HEADER, "1")
        .json(&json!({"operation":"runs","id":show}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        new_history["data"]["attempts"][0]["resources"][0]["graphics"]["samples"],
        10
    );
    eprintln!(
        "Graphics export checked: scoped opt-in, two destinations, ten readings, two over budget, stale format preserved."
    );
    assert_eq!(rows[0]["media_bytes"], "100");
    assert_eq!(rows[0]["closed"], "f");
    assert_eq!(rows[2]["media_bytes"], "300");
    assert_eq!(rows[2]["queue_mean"], "1.500");
    assert_eq!(rows[3]["queue_peak"], "");
    assert_eq!(rows[3]["cpu_us"], "900");
    assert_eq!(rows.last().unwrap()["minute"], "1441");
    let gap = rows.iter().find(|row| row["minute"] == "77").unwrap();
    assert!(gap["destination"].is_empty() && gap["queue_peak"].is_empty());
    assert_eq!(gap["rss_bytes"], "12345");
    let report = ok(client, url, key, json!({"operation":"runs","id":show})).await;
    assert!(
        report["attempts"][0]["resources"][0]
            .get("graphics")
            .is_none()
    );
    let q = &report["attempts"][0]["output_quality"];
    assert_eq!(q["minutes"], 1441);
    assert_eq!(q["missing"], 1);
    assert_eq!(q["open"], 0);
    assert_eq!(q["skipped"], 2882);
    assert_eq!(q["retries"], 1441);
    assert_eq!(q["max_video_gap_ms"], 60_000);
    assert_eq!(q["video"][0]["longest_boundary"]["duration_ms"], 60_000);
    assert_eq!(q["video"][1]["quiet_ms"], (1441 - 77) * 60_000);
    assert!(q["video"][1]["max_gap_ms"].is_null());
    assert!(report["attempts"][1]["output_quality"]["video"][0]["longest_boundary"].is_null());
    assert_eq!(report["attempts"][1]["output_quality"]["open"], 1);
    eprintln!(
        "Quality archive: 2885 rows, 1441 observed minutes, gap retained, stale and duplicate writes refused, outsider denied."
    );
}
