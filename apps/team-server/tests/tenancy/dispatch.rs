//! Two local supervisors and two independent RTMP listeners. Only model
//! inventories are simulated. Neither the test nor the nodes contact a model.
use super::*;
use tokio_postgres::Client as Db;

const TAG: &str = "local-fixture:3b";

fn plan(f: &Fixture, key: u64) -> Value {
    let mut op = booking(f, now() + 2, 90, key);
    op["booking"]["preferred_model"] = TAG.into();
    op
}

pub(super) async fn status(c: &Client, url: &str, f: &Fixture, id: &Value) -> Value {
    let list = ok(
        c,
        url,
        &f.token,
        json!({"operation":"calendar","room":f.room}),
    )
    .await;
    list["shows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == *id)
        .unwrap()
        .clone()
}

pub(super) async fn history(c: &Client, url: &str, f: &Fixture, id: &Value) -> Vec<Value> {
    ok(c, url, &f.token, json!({"operation":"runs","id":id})).await["attempts"]
        .as_array()
        .unwrap()
        .clone()
}

pub(super) async fn stop(
    c: &Client,
    url: &str,
    f: &Fixture,
    id: &Value,
    receivers: &mut [Service],
) {
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":id}),
    )
    .await;
    wait_state(c, url, f, id, "ended").await;
    scenes::end(receivers).await;
}

pub(super) async fn claims(db: &Db, id: &Value) -> i64 {
    db.query_one(
        "SELECT count(*) FROM os_live_outputs WHERE schedule=$1",
        &[&id.as_i64().unwrap()],
    )
    .await
    .unwrap()
    .get(0)
}

fn frames(tools: &Path, dir: &Path, prefix: &str) -> [usize; 2] {
    [0, 1].map(|i| {
        let path = dir.join(format!("{prefix}-{i}.flv"));
        let raw = scenes::decode(
            tools,
            &path,
            &[
                "-an",
                "-vf",
                "scale=16:16",
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
            ],
        );
        let frames = raw.as_chunks::<768>().0;
        assert!(frames.len() >= 20, "{prefix} {i} too short");
        assert!(frames.iter().all(|frame| frame.iter().any(|v| *v > 80)));
        frames.len()
    })
}

async fn advertise(db: &Db, f: &Fixture, node: &str) {
    assert_eq!(db.execute("INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        SELECT w.route,w.node,w.runner,floor(extract(epoch FROM clock_timestamp())),ARRAY[$3::text],ARRAY[$3::text]
        FROM os_node_workers w JOIN os_nodes n ON n.id=w.node WHERE w.route=$1 AND n.name=$2",
        &[&f.route,&node,&TAG]).await.unwrap(),1);
}

pub(crate) async fn verify(dsn: &str, c: &Client, url: &str, tmp: &Path, tools: &Path) {
    let root = tmp.join("model-routing");
    std::fs::create_dir(&root).unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let destinations = ports
        .each_ref()
        .map(|l| format!("rtmp://{}/live", l.local_addr().unwrap()));
    drop(ports);
    let mut f = fixture(dsn, c, url, &root, 71, &destinations).await;
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let driver = tokio::spawn(conn);
    let mut main = receivers(tools, &root, &destinations, "main");
    advertise(&db, &f, "spare-71").await;
    let request = plan(&f, 710);
    let result = ok(c, url, &f.token, request.clone()).await;
    let id = &result["id"];
    assert_eq!(result["preferred_model"], TAG);
    assert!(result["model_dispatch"].is_null());
    assert_eq!(ok(c, url, &f.token, request.clone()).await["id"], *id);
    let mut altered = request;
    altered["booking"]["preferred_model"] = "different:7b".into();
    assert_eq!(
        call(c, url, &f.token, altered).await.0,
        StatusCode::CONFLICT
    );

    let live = wait_state(c, url, &f, id, "sending").await;
    assert_eq!(live["model_dispatch"], "matched");
    assert_eq!(live["model_state"], "present");
    assert_eq!(claims(&db, id).await, 3);
    assert_eq!(history(c, url, &f, id).await[0]["node_name"], "spare-71");
    wait_outputs(c, url, &f, id, None).await;
    // A changed report never relocates a running show or rewrites its decision.
    db.execute(
        "UPDATE os_node_model_checks SET installed=ARRAY[]::text[] WHERE route=$1",
        &[&f.route],
    )
    .await
    .unwrap();
    let changed = status(c, url, &f, id).await;
    assert_eq!(changed["model_state"], "missing");
    assert_eq!(changed["model_dispatch"], "matched");
    assert_eq!(changed["attempts"], 1);
    sleep(Duration::from_millis(1200)).await;
    let lost = Instant::now();
    drop(f._agents.remove(1));
    scenes::end(&mut main).await;
    let mut rescue = receivers(tools, &root, &destinations, "rescue");
    let recovered = loop {
        let s = status(c, url, &f, id).await;
        if s["attempts"] == 2 && s["state"] == "sending" {
            break s;
        }
        assert!(lost.elapsed() < Duration::from_secs(60), "no takeover");
        sleep(Duration::from_millis(200)).await;
    };
    let recover_ms = lost.elapsed().as_millis();
    assert_eq!(recovered["model_dispatch"], "recovery");
    assert_eq!(recovered["model_state"], "not_advertised");
    assert_eq!(claims(&db, id).await, 3);
    wait_outputs(c, url, &f, id, None).await;
    sleep(Duration::from_millis(1200)).await;
    stop(c, url, &f, id, &mut rescue).await;
    assert_eq!(claims(&db, id).await, 0);
    let attempts = history(c, url, &f, id).await;
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0]["model_dispatch"], "recovery");
    assert_eq!(attempts[1]["model_dispatch"], "matched");

    // A fresh but unresponsive peer appears eligible. While the current
    // worker yields, no generation or live-output lock may be reserved.
    assert_eq!(db.execute("INSERT INTO os_node_workers(route,node,runner,seen_at,voices,scene_protocol,actor_digest)
        SELECT w.route,w.node,'dormant',floor(extract(epoch FROM clock_timestamp())),w.voices,w.scene_protocol,w.actor_digest
        FROM os_node_workers w WHERE w.route=$1 AND w.runner<>'dormant'",&[&f.route]).await.unwrap(),1);
    db.execute("INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        SELECT route,node,runner,seen_at,ARRAY[$2::text],ARRAY[$2::text] FROM os_node_workers WHERE route=$1 AND runner='dormant'",
        &[&f.route,&TAG]).await.unwrap();
    let mut delayed = receivers(tools, &root, &destinations, "delayed");
    let timeout = ok(c, url, &f.token, plan(&f, 711)).await;
    let second = &timeout["id"];
    let start = timeout["starts"].as_i64().unwrap();
    let mut yielded = false;
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        let s = status(c, url, &f, second).await;
        if s["attempts"] != 0 {
            break;
        }
        if now() == start + 1 {
            assert_eq!(claims(&db, second).await, 0);
            yielded = true;
        }
        assert!(Instant::now() < until, "waiting indefinitely");
        sleep(Duration::from_millis(100)).await;
    }
    assert!(yielded);
    let live = wait_state(c, url, &f, second, "sending").await;
    assert_eq!(live["model_dispatch"], "timeout");
    let lag = history(c, url, &f, second).await[0]["began"]
        .as_i64()
        .unwrap()
        - start;
    assert!((3..=6).contains(&lag));
    wait_outputs(c, url, &f, second, None).await;
    sleep(Duration::from_millis(1200)).await;
    stop(c, url, &f, second, &mut delayed).await;

    // A stale report must no longer cause a wait.
    db.execute("UPDATE os_node_workers SET seen_at=floor(extract(epoch FROM clock_timestamp())) WHERE route=$1 AND runner='dormant'",&[&f.route]).await.unwrap();
    db.execute(
        "UPDATE os_node_model_checks SET checked_at=0 WHERE route=$1",
        &[&f.route],
    )
    .await
    .unwrap();
    let mut fallback = receivers(tools, &root, &destinations, "fallback");
    let missing = ok(c, url, &f.token, plan(&f, 712)).await;
    let third = &missing["id"];
    let live = wait_state(c, url, &f, third, "sending").await;
    assert_eq!(live["model_dispatch"], "fallback");
    let direct = history(c, url, &f, third).await[0]["began"]
        .as_i64()
        .unwrap()
        - missing["starts"].as_i64().unwrap();
    assert!((0..3).contains(&direct));
    wait_outputs(c, url, &f, third, None).await;
    sleep(Duration::from_millis(1200)).await;
    stop(c, url, &f, third, &mut fallback).await;
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"logical_nodes":2,"outputs":2,
        "simulated_inventory":true,"decisions":["matched","recovery","timeout","fallback"],
        "idempotent_retry":true,"different_tag_denied":true,"running_report_changed":true,
        "recovery_sending_after_ms":recover_ms,"claims_during_wait":0,
        "timeout_claim_after_secs":lag,"stale_claim_after_secs":direct,
        "frames":{"matched":frames(tools,&root,"main"),"recovery":frames(tools,&root,"rescue"),
            "timeout":frames(tools,&root,"delayed"),"fallback":frames(tools,&root,"fallback")}});
    println!("Dispatch evidence {report}");
    drop(db);
    driver.await.unwrap().unwrap();
}
