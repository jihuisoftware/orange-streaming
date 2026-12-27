use super::*;

pub(super) async fn legacy_assignment(dsn: &str, show: i64) {
    let (mut db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let driver = tokio::spawn(conn);
    let tx = db.transaction().await.unwrap();
    let error = tx
        .execute(
            "UPDATE os_schedules SET state='starting',heartbeat=0,
        attempts=attempts+1,runner='previous-version' WHERE id=$1",
            &[&show],
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.as_db_error().unwrap().message(),
        "playout worker requires node registration"
    );
    tx.rollback().await.unwrap();
    drop(db);
    driver.await.unwrap().unwrap();
}

pub(super) fn start_worker(dsn: &str, dir: &Path, team: usize, worker: usize) -> (Service, i64) {
    start_worker_with(dsn, dir, team, worker, server())
}
pub(super) fn start_worker_with(
    dsn: &str,
    dir: &Path,
    team: usize,
    worker: usize,
    mut command: Command,
) -> (Service, i64) {
    let name = if worker == 0 {
        "shared-host".to_string()
    } else {
        format!("spare-{team}")
    };
    command
        .env("ORANGE_NODE_ID", name)
        .env("ORANGE_NODE_SLOTS", "1")
        .env(
            "ORANGE_ASSET_CACHE",
            dir.join(format!("node-cache-{team}-{worker}")),
        );
    playout_with(dsn, &dir.join(format!("room-{team}.json")), command)
}

async fn calendar(c: &Client, url: &str, f: &Fixture) -> Value {
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"calendar","room":f.room}),
    )
    .await
}
pub(super) async fn inventory(c: &Client, url: &str, f: &Fixture) -> Value {
    calendar(c, url, f).await["nodes"].clone()
}
pub(super) fn named<'a>(nodes: &'a Value, name: &str) -> &'a Value {
    nodes
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == name)
        .unwrap()
}
fn change(f: &Fixture, node: &Value, drain: bool) -> Value {
    json!({"operation":"set_node_drain","room":f.room,"node":node["node"],"revision":node["revision"],"drain":drain})
}
pub(super) async fn prepare(
    c: &Client,
    url: &str,
    a: &Fixture,
    b: &Fixture,
    dsn: &str,
    dir: &Path,
) {
    let left = inventory(c, url, a).await;
    let right = inventory(c, url, b).await;
    assert_eq!(left.as_array().unwrap().len(), 2);
    assert_eq!(right.as_array().unwrap().len(), 2);
    let shared = named(&left, "shared-host");
    assert_eq!(shared["node"], named(&right, "shared-host")["node"]);
    assert_eq!(shared["slots"], 1);
    assert_eq!(shared["hardware"]["arch"], std::env::consts::ARCH);
    let mut conflict = tokio::process::Command::from(server());
    let denied = tokio::time::timeout(
        Duration::from_secs(8),
        conflict
            .kill_on_drop(true)
            .arg("playout")
            .arg(dir.join("room-1.json"))
            .env("ORANGE_DATABASE_URL", dsn)
            .env("ORANGE_OUTPUT_TEST", "schedule-test")
            .env("ORANGE_NODE_ID", "shared-host")
            .env("ORANGE_NODE_SLOTS", "2")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("slot limit conflicts"));
    let spare = named(&left, "spare-1");
    let drain = change(a, spare, true);
    for role in ["viewer", "operator"] {
        let member = ok(
            c,
            url,
            &a.token,
            json!({"operation":"invite","invite":{"name":format!("节点验证-{role}"),"role":role}}),
        )
        .await;
        let token = member["token"].as_str().unwrap();
        assert_eq!(
            call(c, url, token, drain.clone()).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            ok(c, url, token, json!({"operation":"calendar","room":a.room})).await["nodes"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    assert_eq!(
        call(c, url, &b.token, change(b, spare, true)).await.0,
        StatusCode::NOT_FOUND
    );
    if let Some(desktop) = std::env::var_os("ORANGE_TEST_DESKTOP_PANEL") {
        let status = Command::new(desktop)
            .args([
                "native_admin_drains_registered_spare",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", &a.token)
            .env("ORANGE_TEST_NODE_ROOM", a.room.to_string())
            .status()
            .unwrap();
        assert!(status.success());
    } else {
        ok(c, url, &a.token, drain.clone()).await;
    }
    assert_eq!(call(c, url, &a.token, drain).await.0, StatusCode::CONFLICT);
    ok(c, url, &b.token, change(b, named(&right, "spare-2"), true)).await;
}
pub(super) async fn occupied(
    c: &Client,
    url: &str,
    a: &Fixture,
    b: &Fixture,
    first: &Value,
    other: &Value,
) -> Value {
    let a_nodes = inventory(c, url, a).await;
    let shared = named(&a_nodes, "shared-host");
    assert_eq!(&shared["active_show"], first);
    let a_draining = ok(c, url, &a.token, change(a, shared, true)).await;
    assert_eq!(named(&a_draining["nodes"], "shared-host")["draining"], true);
    let before = calendar(c, url, b).await;
    let start = Instant::now();
    let initial_seen = named(&before["nodes"], "shared-host")["last_seen"]
        .as_i64()
        .unwrap();
    let held = loop {
        let page = calendar(c, url, b).await;
        let peer = named(&page["nodes"], "shared-host");
        assert_eq!(peer["draining"], false);
        assert_eq!(peer["slot_available"], false);
        assert!(
            peer["active_show"].is_null(),
            "other team's show leaked into the room inventory"
        );
        let queued = page["shows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| &s["id"] == other)
            .unwrap();
        assert_eq!(queued["state"], "queued");
        assert_eq!(queued["attempts"], 0);
        if peer["last_seen"].as_i64().unwrap() >= initial_seen + 2 {
            break page;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waiting node stopped reporting"
        );
        sleep(Duration::from_millis(150)).await;
    };
    ok(
        c,
        url,
        &b.token,
        change(b, named(&held["nodes"], "spare-2"), false),
    )
    .await;
    ok(
        c,
        url,
        &a.token,
        change(a, named(&a_draining["nodes"], "spare-1"), false),
    )
    .await;
    json!({"occupied_show":first,"waiting_show":other,"waiting_attempts":0,
        "fresh_heartbeat_span_secs":named(&held["nodes"],"shared-host")["last_seen"].as_i64().unwrap()-initial_seen,
        "owner_view":a_draining["nodes"],"other_team_view":held["nodes"]})
}
