//! Use the real team API for roles, booking and drain. Synthesize worker
//! registration and lease observations here. The optional transfer exercise
//! runs the same impact checks against two actual local playout processes.
use super::*;
#[path = "maintenance/capacity.rs"]
mod capacity;
#[path = "maintenance/continuity.rs"]
mod continuity;
#[path = "maintenance/coverage.rs"]
mod coverage;
use orange_program::team::maintenance::{Report, State};
use std::path::Path;
use tokio_postgres::Client as Db;

async fn node(db: &Db, name: &str) -> i64 {
    db.query_one("INSERT INTO os_nodes(name,slots,hardware) VALUES($1,4,'{\"arch\":\"fixture\"}') RETURNING id",&[&name]).await.unwrap().get(0)
}
async fn route(db: &Db, team: i64, room: i64, nodes: &[i64]) -> i64 {
    let actor = "a".repeat(64);
    let route: i64 = db
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at,actor_digest)
        VALUES($1,$2,'demo','private-fingerprint',ARRAY[$3::text],0,$4) RETURNING id",
            &[&team, &room, &format!("hidden-endpoint-{room}"), &actor],
        )
        .await
        .unwrap()
        .get(0);
    for &id in nodes {
        db.execute(
            "INSERT INTO os_team_nodes(team,node) VALUES($1,$2) ON CONFLICT DO NOTHING",
            &[&team, &id],
        )
        .await
        .unwrap();
        db.execute(
            "INSERT INTO os_node_routes(team,room,route,node) VALUES($1,$2,$3,$4)",
            &[&team, &room, &route, &id],
        )
        .await
        .unwrap();
        db.execute("INSERT INTO os_node_workers(route,node,runner,seen_at,actor_digest,voices,transfer_ready)
           VALUES($1,$2,'private-runner',floor(extract(epoch FROM clock_timestamp())),$3,
             '[{\"id\":\"private-voice\",\"name\":\"Mandarin\",\"language\":\"zh-CN\"}]',true)",&[&route,&id,&actor]).await.unwrap();
    }
    route
}

async fn fingerprint(db: &Db, team: i64) -> String {
    db.query_one("SELECT jsonb_build_array(
      (SELECT jsonb_agg(to_jsonb(s) ORDER BY id) FROM os_schedules s WHERE team=$1),
      (SELECT jsonb_agg(to_jsonb(n) ORDER BY node) FROM os_team_nodes n WHERE team=$1),
      (SELECT count(*) FROM os_node_transfers WHERE team=$1),
      (SELECT count(*) FROM os_events WHERE team=$1),
      (SELECT count(*) FROM os_live_outputs),
      (SELECT count(*) FROM os_show_rates r JOIN os_schedules s ON s.id=r.schedule WHERE s.team=$1))::text",&[&team]).await.unwrap().get(0)
}

async fn inspect(c: &Client, url: &str, admin: &str, request: &Value) -> Report {
    let raw = ok(c, url, admin, request.clone()).await;
    let text = raw.to_string();
    for hidden in ["private-", "hidden-endpoint", "other-only", &"a".repeat(64)] {
        assert!(!text.contains(hidden));
    }
    serde_json::from_value(raw).unwrap()
}

pub(super) async fn verify(dsn: &str, dir: &Path) {
    let a = admin(dsn, "Maintenance A");
    let b = admin(dsn, "Maintenance B");
    let owner = a["token"].as_str().unwrap();
    let outsider = b["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let url = url.as_str();
    let c = &Client::builder().no_proxy().build().unwrap();
    let (mut db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let task = tokio::spawn(conn);
    let team = ok(c, url, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let other = ok(c, url, outsider, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let main = node(&db, "A-main").await;
    let one = node(&db, "B-common").await;
    let two = node(&db, "C-extra").await;
    let outside = node(&db, "other-only").await;
    let now: i64 = db
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let mut rooms = vec![];
    let mut routes = vec![];
    let mut ids = vec![];
    for (i, (key, tenant, nodes)) in [
        (owner, team, vec![main, one, two]),
        (owner, team, vec![main, one]),
        (outsider, other, vec![main, outside]),
    ]
    .into_iter()
    .enumerate()
    {
        let room = ok(
            c,
            url,
            key,
            json!({"operation":"create_room","request_id":format!("{i:032x}"),
            "draft":{"title":"private-title","opening":"private-script","rundown":{}}}),
        )
        .await["id"]
            .as_i64()
            .unwrap();
        let r = route(&db, tenant, room, &nodes).await;
        let book = json!({"operation":"book","booking":{"room":room,"route":r,"revision":1,
            "start":0,"duration_secs":1800,"request_id":format!("{:032x}",i+50),"preferred_model":"private-model"}});
        let id = ok(c, url, key, book).await["id"].as_i64().unwrap();
        ids.push(id);
        rooms.push(room);
        routes.push(r);
    }
    let room = rooms[0];
    let r = routes[0];
    for (i, delay) in [3600, 90000].into_iter().enumerate() {
        ok(
            c,
            url,
            owner,
            json!({"operation":"book","booking":{"room":room,"route":r,"revision":1,
            "start":now+delay,"duration_secs":300,"request_id":format!("{:032x}",i+80)}}),
        )
        .await;
    }
    db.execute(
        "UPDATE os_schedules SET attempts=1,state='sending',runner='private-runner',node=$1,
        heartbeat=$2,granted_at=clock_timestamp(),sent=true WHERE id=ANY($3)",
        &[&main, &now, &ids],
    )
    .await
    .unwrap();
    db.execute("INSERT INTO os_node_workers(route,node,runner,seen_at,actor_digest,voices,transfer_ready)
        SELECT route,node,'private-twin',seen_at,actor_digest,voices,true FROM os_node_workers WHERE route=$1 AND node=$2",&[&r,&one]).await.unwrap();
    db.execute(
        "INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        VALUES ($1,$2,'private-runner',$3,ARRAY['private-model'],ARRAY['private-model'])",
        &[&r, &two, &now],
    )
    .await
    .unwrap();
    let check = json!({"operation":"node_impact","node":main,"room":room,"revision":1});
    for role in ["operator", "viewer"] {
        let seat = ok(
            c,
            url,
            owner,
            json!({"operation":"invite","invite":{"name":role,"role":role}}),
        )
        .await;
        assert_eq!(
            call(c, url, seat["token"].as_str().unwrap(), check.clone())
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(c, url, outsider, check.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let before = fingerprint(&db, team).await;
    let data = inspect(c, url, owner, &check).await;
    assert_eq!(
        (data.active_total, data.queued_total, data.entries.len()),
        (2, 1, 3)
    );
    assert!(!data.truncated() && !data.draining);
    let first = data.entries.iter().find(|e| e.show == ids[0]).unwrap();
    let second = data.entries.iter().find(|e| e.show == ids[1]).unwrap();
    assert_eq!(first.state, State::Sending);
    assert_eq!(first.alternatives, 2);
    assert_eq!(first.with_model, Some(1));
    assert_eq!(first.suggestion.as_ref().unwrap().node, two);
    assert_eq!(second.suggestion.as_ref().unwrap().node, one);
    assert!(data.coverage.as_ref().unwrap().gaps.is_empty());
    let stable = data.coverage.as_ref().unwrap().continuity.as_ref().unwrap();
    assert!(stable.conflicts.is_empty() && stable.unresolved.is_empty());
    assert_eq!(stable.placements.len(), 3);
    assert!(
        stable
            .placements
            .iter()
            .any(|p| p.show == ids[0] && p.target.node == two && p.target.with_model)
    );
    assert_eq!(data.entries[2].state, State::Upcoming);
    assert!(data.entries[2].suggestion.is_none() && data.entries[2].with_model.is_none());
    let foreign = json!({"room":rooms[2],"operation":"node_impact","node":main,"revision":1});
    let other_report = ok(c, url, outsider, foreign).await;
    assert_eq!(other_report["entries"].as_array().unwrap().len(), 1);
    assert_eq!(other_report["entries"][0]["show"], ids[2]);
    let mut native = false;
    if let Some(exe) = std::env::var_os("ORANGE_TEST_MAINTENANCE_DESK") {
        let child = Command::new(exe)
            .args([
                "native_operator_inspects_node_impact_without_changing_policy",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", owner)
            .env("ORANGE_TEST_NODE_ROOM", room.to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        native = true;
    }
    assert_eq!(before, fingerprint(&db, team).await);
    // Occupy the last slot from a different team. Only the existing
    // capacity signal is visible, never the other tenant's show or route.
    db.execute("UPDATE os_nodes SET slots=1 WHERE id=$1", &[&two])
        .await
        .unwrap();
    db.execute(
        "UPDATE os_schedules SET node=$1,granted_at=clock_timestamp() WHERE id=$2",
        &[&two, &ids[2]],
    )
    .await
    .unwrap();
    let full = inspect(c, url, owner, &check).await;
    assert_eq!(full.entries[0].alternatives, 1);
    assert!(
        full.entries[0]
            .obstacles
            .contains(&orange_program::team::preflight::Obstacle::Full)
    );
    assert!(full.entries.iter().all(|e| e.show != ids[2]));
    assert_eq!(full.coverage.as_ref().unwrap().gaps[0].missing, 1);
    assert!(
        full.coverage
            .unwrap()
            .gaps
            .iter()
            .all(|g| !g.involved.contains(&ids[2]))
    );
    db.execute(
        "UPDATE os_schedules SET node=$1 WHERE id=$2",
        &[&main, &ids[2]],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_schedules SET granted_at=clock_timestamp() WHERE id=ANY($1)",
        &[&ids],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_node_workers SET seen_at=floor(extract(epoch FROM clock_timestamp()))",
        &[],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_node_workers SET transfer_ready=false WHERE node=$1",
        &[&two],
    )
    .await
    .unwrap();
    let shared = inspect(c, url, owner, &check).await;
    assert_eq!(
        shared
            .entries
            .iter()
            .filter(|e| e.suggestion.is_some())
            .count(),
        1
    );
    assert!(shared.entries[0].old_worker);
    assert_eq!(shared.entries[2].alternatives, 2);
    db.execute(
        "UPDATE os_node_workers SET voices='[]' WHERE node=$1",
        &[&one],
    )
    .await
    .unwrap();
    let none = inspect(c, url, owner, &check).await;
    assert!(none.entries.iter().take(2).all(|e| {
        e.alternatives == 0
            && e.obstacles
                .contains(&orange_program::team::preflight::Obstacle::Voice)
    }));
    db.execute(
        "UPDATE os_schedules SET granted_at=clock_timestamp()-interval '20 seconds' WHERE id=$1",
        &[&ids[1]],
    )
    .await
    .unwrap();
    let lost = inspect(c, url, owner, &check).await;
    assert!(
        lost.entries
            .iter()
            .any(|e| e.show == ids[1] && e.state == State::Unreachable)
    );
    ok(
        c,
        url,
        owner,
        json!({"operation":"set_node_drain","room":room,"node":main,"revision":1,"drain":true}),
    )
    .await;
    assert_eq!(
        call(c, url, owner, check.clone()).await.0,
        StatusCode::CONFLICT
    );
    let mut updated = check;
    updated["revision"] = 2.into();
    assert!(inspect(c, url, owner, &updated).await.draining);
    // Bound long calendars independently of current playout.
    db.execute("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,default_actor_digest)
        SELECT team,room,route,creator,lpad((g+1000)::text,32,'0'),$2::bigint+g*60,$2::bigint+g*60,$2::bigint+g*60+30,revision,draft,default_actor_digest
        FROM os_schedules CROSS JOIN generate_series(1,128) g WHERE id=$1",&[&ids[0],&(now+12000)]).await.unwrap();
    let bounded = inspect(c, url, owner, &updated).await;
    assert!(bounded.truncated());
    assert!(bounded.coverage.is_none());
    assert_eq!(
        (
            bounded.active_total,
            bounded.queued_total,
            bounded.entries.len()
        ),
        (2, 129, 130)
    );
    // Hold the same team lock used for changes, then downgrade a second
    // administrator after its read has reached the lock.
    let member = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"temp-admin","role":"admin"}}),
    )
    .await;
    let tx = db.transaction().await.unwrap();
    tx.query_one("SELECT id FROM os_teams WHERE id=$1 FOR UPDATE", &[&team])
        .await
        .unwrap();
    let client = c.clone();
    let api = url.to_owned();
    let reader = tokio::spawn(async move {
        call(&client, &api, member["token"].as_str().unwrap(), updated).await
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !tx.query_one("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND pg_backend_pid()=ANY(pg_blocking_pids(pid)))",&[]).await.unwrap().get::<_,bool>(0){
        assert!(std::time::Instant::now()<until,"maintenance reader did not reach team lock");
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    assert_eq!(
        tx.execute(
            "UPDATE os_members SET role='viewer' WHERE team=$1 AND name='temp-admin'",
            &[&team]
        )
        .await
        .unwrap(),
        1
    );
    tx.commit().await.unwrap();
    let (status, _) = reader.await.unwrap();
    assert_eq!(status, StatusCode::FORBIDDEN);
    println!(
        "Maintenance evidence {}",
        json!({"teams":2,"active":2,"upcoming":1,"routes":2,
        "distinct_spares":2,"after_capability_change":1,"after_voice_loss":0,"lost_lease":true,
        "cross_team_hidden":true,"shared_capacity":true,"admin_only":true,"concurrent_downgrade":true,"queued_total":129,"queued_shown":128,"stale_refused":true,"read_only":true,"native":native})
    );
    coverage::verify(dsn, &db, c, url).await;
    continuity::verify(dsn, &db, c, url).await;
    capacity::verify(dsn, &mut db, c, url).await;
    drop(db);
    task.await.unwrap().unwrap();
    preflight::verify(dsn, c, url, outsider).await;
    if let Some(tools) = std::env::var_os("ORANGE_TEST_TRANSFER_TOOLS") {
        scheduling::transfer::verify(dsn, c, url, dir, &PathBuf::from(tools), outsider).await;
    }
}
