//! All DB fixtures here belong to the short-lived cluster created by tenancy.rs.
use super::*;
use std::process::Output;

fn run_cli(dsn: &str, args: &[&str]) -> Output {
    let out = server()
        .env("ORANGE_DATABASE_URL", dsn)
        .env("ORANGE_TEAM_LISTEN", "192.0.2.1:1234")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    for stream in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(
            !text.contains(dsn) && !text.contains("private-") && !text.contains("postgresql://")
        );
    }
    out
}

fn probe(dsn: &str, strict: bool, status: &str, success: bool) -> Value {
    let args = if strict {
        &["--require-current", "check-database"][..]
    } else {
        &["check-database"][..]
    };
    let out = run_cli(dsn, args);
    assert_eq!(out.status.success(), success, "{status}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["status"], status);
    assert_eq!(v["required_schema"], orange_program::team::DATABASE_SCHEMA);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    v
}

pub(super) async fn verify(dsn: &str) {
    let previous = std::env::var_os("ORANGE_TEST_PRIOR_SERIES").expect("set the schema 25 service");
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let poll = tokio::spawn(conn);
    let check = probe(dsn, false, "empty", true);
    assert_eq!(check["installed_schema"], 0);
    assert_eq!(check["pending_migrations"], 26);
    probe(dsn, true, "empty", false);
    let version = server()
        .env_remove("ORANGE_DATABASE_URL")
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    let v: Value = serde_json::from_slice(&version.stdout).unwrap();
    assert_eq!(v["database_schema"], 26);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    let invalid = [
        vec!["serv"],
        vec!["check-database", "extra"],
        vec!["migrate-database", "--from", "abc"],
        vec!["create-team", " ", "private-admin"],
        vec!["youtube-chat", "1", "2", "bad"],
        vec!["playout", "does-not-exist.json"],
        vec!["serve"],
        vec![
            "--require-current",
            "create-team",
            "private-team",
            "private-admin",
        ],
        vec!["--require-current", "migrate-database", "--from", "0"],
    ];
    for args in &invalid {
        assert!(!run_cli(dsn, args).status.success());
    }
    assert!(
        db.query_one("SELECT to_regclass('os_schema') IS NULL", &[])
            .await
            .unwrap()
            .get::<_, bool>(0)
    );
    db.batch_execute("CREATE TABLE unrelated (id integer)")
        .await
        .unwrap();
    probe(dsn, false, "unrecognized", false);
    assert!(
        !run_cli(dsn, &["migrate-database", "--from", "0"])
            .status
            .success()
    );
    assert!(
        !run_cli(dsn, &["create-team", "private-team", "private-admin"])
            .status
            .success()
    );
    db.batch_execute("DROP TABLE unrelated").await.unwrap();

    let owner = bootstrap(dsn, "private-team", Command::new(previous));
    let key = owner["token"].as_str().unwrap();
    let schema = || async {
        db.query_one("SELECT max(version) FROM os_schema", &[])
            .await
            .unwrap()
            .get::<_, i32>(0)
    };
    assert_eq!(schema().await, 25);
    db.batch_execute("INSERT INTO os_rooms(team,title,opening,rundown,created_by,request_id,request_hash)
        SELECT team,'private-room','private-opening','{}',id,'fixture',decode(repeat('01',32),'hex') FROM os_members LIMIT 1;
        INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        SELECT team,id,'private-route','private-key',ARRAY['private-destination'],0 FROM os_rooms;
        INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state)
        SELECT r.team,r.room,r.id,b.created_by,'private-'||n,t+offset_sec,t+offset_sec,t+offset_sec+3600,1,'{}',phase
        FROM os_routes r JOIN os_rooms b ON r.room=b.id
        CROSS JOIN (SELECT floor(extract(epoch from now()))::bigint AS t) tick
        CROSS JOIN (VALUES (1,-120,'sending'),(2,-60,'queued'),(3,600,'queued'),(4,7200,'queued')) slots(n,offset_sec,phase);
        INSERT INTO os_nodes(name,slots,hardware) VALUES ('private-node',1,'{}');
        INSERT INTO os_team_nodes(team,node) SELECT t.id,n.id FROM os_teams t CROSS JOIN os_nodes n;
        INSERT INTO os_node_routes(team,room,route,node) SELECT r.team,r.room,r.id,n.id FROM os_routes r CROSS JOIN os_nodes n;
        INSERT INTO os_node_workers(route,node,runner,seen_at) SELECT route,node,'private-runner',floor(extract(epoch FROM now()))::bigint+60 FROM os_node_routes;
        ALTER ROLE studio SET default_transaction_read_only = on;").await.unwrap();
    let old = probe(dsn, false, "upgrade_required", true);
    probe(dsn, true, "upgrade_required", false);
    assert_eq!(
        old["activity"],
        json!({"active_shows":1,"due_now":1,"starts_within_15_minutes":1,"recent_workers":1})
    );
    assert_eq!(old["installed_schema"], 25);
    assert_eq!(old["pending_migrations"], 1);
    db.batch_execute("ALTER ROLE studio RESET default_transaction_read_only")
        .await
        .unwrap();
    let upgrade = ["migrate-database", "--from", "25"];
    let strict = [
        "--require-current",
        "create-team",
        "private-new",
        "private-admin",
    ];
    assert!(!run_cli(dsn, &strict).status.success());
    assert!(!run_cli(dsn, &upgrade).status.success());
    db.batch_execute("UPDATE os_schedules SET state='ended' WHERE state='sending'")
        .await
        .unwrap();
    assert!(!run_cli(dsn, &upgrade).status.success());
    db.batch_execute("UPDATE os_schedules SET state='cancelled' WHERE starts<extract(epoch from now()) AND state='queued'").await.unwrap();
    assert!(!run_cli(dsn, &upgrade).status.success());
    db.batch_execute("UPDATE os_node_workers SET seen_at=0")
        .await
        .unwrap();
    assert!(
        !run_cli(dsn, &["migrate-database", "--from", "24"])
            .status
            .success()
    );
    assert_eq!(schema().await, 25);
    // The ALTER TABLE precedes CREATE INDEX in migration 26. Fail the
    // second statement and verify that neither the column nor the new
    // version survived. Drop only our synthetic index before retrying.
    db.batch_execute("CREATE INDEX os_calendar_by_id ON os_schedules(id)")
        .await
        .unwrap();
    assert!(!run_cli(dsn, &upgrade).status.success());
    assert_eq!(schema().await, 25);
    assert!(
        !db.query_one(
            "SELECT EXISTS(SELECT FROM pg_attribute WHERE attrelid='os_schedules'::regclass
        AND attname='time_revision' AND NOT attisdropped)",
            &[]
        )
        .await
        .unwrap()
        .get::<_, bool>(0)
    );
    db.batch_execute("DROP INDEX os_calendar_by_id")
        .await
        .unwrap();
    let (x, y) = std::thread::scope(|scope| {
        let x = scope.spawn(|| run_cli(dsn, &upgrade));
        let y = run_cli(dsn, &upgrade);
        (x.join().unwrap(), y)
    });
    assert_ne!(x.status.success(), y.status.success());
    let win = if x.status.success() { x } else { y };
    let applied: Value = serde_json::from_slice(&win.stdout).unwrap();
    assert_eq!(applied["applied"], 1);
    assert_eq!(schema().await, 26);
    let current = probe(dsn, true, "current", true);
    assert_eq!(current["activity"]["starts_within_15_minutes"], 1);
    assert_eq!(current["pending_migrations"], 0);
    assert_eq!(
        db.query_one(
            "SELECT count(*) FROM os_schedules WHERE time_revision=0",
            &[]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        4
    );
    let mut guarded = server();
    guarded.arg("--require-current");
    let (service, url) = start_with(dsn, guarded);
    let ws = ok(
        &Client::builder().no_proxy().build().unwrap(),
        &url,
        key,
        json!({"operation":"workspace"}),
    )
    .await;
    assert_eq!(ws["rooms"].as_array().unwrap().len(), 1);
    drop(service);

    db.batch_execute("INSERT INTO os_schema(version) VALUES (27)")
        .await
        .unwrap();
    probe(dsn, false, "newer", false);
    assert!(!run_cli(dsn, &strict).status.success());
    db.batch_execute("DELETE FROM os_schema WHERE version=10")
        .await
        .unwrap();
    probe(dsn, false, "invalid_history", false);
    db.batch_execute(
        "DELETE FROM os_schema WHERE version=27;INSERT INTO os_schema(version) VALUES(10);
        ALTER TABLE os_schedules DROP COLUMN time_revision",
    )
    .await
    .unwrap();
    probe(dsn, false, "invalid_history", false);
    assert!(
        !run_cli(dsn, &["create-team", "private-new", "private-admin"])
            .status
            .success()
    );
    eprintln!(
        "Database upgrade evidence {}",
        json!({"invalid_commands":invalid.len(),"read_only":true,"ddl_rollback":true,
        "initial":old,"applied":applied,"current":current,"concurrent_winners":1,"preserved_schedules":4,
        "blocked_activity":["active","due","recent_worker"],"strict_start":true,
        "refused":["unrecognized","wrong_baseline","newer","gap","missing_column"]})
    );
    drop(db);
    poll.await.unwrap().unwrap();
}
