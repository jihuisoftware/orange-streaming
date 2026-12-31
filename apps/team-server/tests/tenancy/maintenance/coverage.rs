//! Four real bookings on separate routes. Simulate the worker heartbeats
//! and one sending lease, then call the same read-only API as the desktop.
use super::*;

pub(super) async fn verify(dsn: &str, db: &Db, c: &Client, url: &str) {
    let a = admin(dsn, "Maintenance overlap");
    let owner = a["token"].as_str().unwrap();
    let team = ok(c, url, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    db.execute("UPDATE os_teams SET parallel_limit=4 WHERE id=$1", &[&team])
        .await
        .unwrap();
    let source = node(db, "A-overlap").await;
    let common = node(db, "B-overlap").await;
    let spare = node(db, "C-overlap").await;
    let isolated = node(db, "D-overlap").await;
    let now: i64 = db
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let mut rooms = vec![];
    let mut shows = vec![];
    for (i, (delay, duration, nodes)) in [
        (0, 3600, vec![source, common, spare]),
        (600, 1200, vec![source, common]),
        (900, 300, vec![source, common]),
        (300, 1800, vec![source, isolated]),
    ]
    .into_iter()
    .enumerate()
    {
        let room = ok(
            c,
            url,
            owner,
            json!({"operation":"create_room","request_id":format!("{:032x}",i+300),
            "draft":{"title":"private-overlap","opening":"private-script","rundown":{}}}),
        )
        .await["id"]
            .as_i64()
            .unwrap();
        rooms.push(room);
        let route = route(db, team, room, &nodes).await;
        let start = if delay == 0 { 0 } else { now + delay };
        let id = ok(
            c,
            url,
            owner,
            json!({"operation":"book","booking":{"room":room,"route":route,"revision":1,
            "start":start,"duration_secs":duration,"request_id":format!("{:032x}",i+400)}}),
        )
        .await["id"]
            .as_i64()
            .unwrap();
        shows.push(id);
    }
    db.execute(
        "UPDATE os_schedules SET attempts=1,state='sending',runner='private-runner',node=$1,
        heartbeat=$2,granted_at=clock_timestamp(),sent=true WHERE id=$3",
        &[&source, &now, &shows[0]],
    )
    .await
    .unwrap();
    let check = json!({"operation":"node_impact","node":source,"room":rooms[0],"revision":1});
    let before = fingerprint(db, team).await;
    let report = inspect(c, url, owner, &check).await;
    assert!(report.entries.iter().all(|e| e.alternatives > 0));
    assert_eq!(report.entries[0].suggestion.as_ref().unwrap().node, common);
    let plan = report.coverage.unwrap();
    assert_eq!(
        (plan.peak_demand, plan.excluded, plan.gaps.len()),
        (4, 0, 3)
    );
    for (gap, (from, to, missing, minimum)) in
        plan.gaps
            .iter()
            .zip([(600, 900, 1, 0), (900, 1200, 2, 1), (1200, 1800, 1, 0)])
    {
        assert_eq!((gap.starts - now, gap.ends - now), (from, to));
        assert_eq!(
            (gap.missing, gap.minimum_missing, gap.without_candidate),
            (missing, minimum, 0)
        );
        assert_eq!(gap.involved, shows[..1 + missing]);
    }
    let full = plan.continuity.as_ref().unwrap();
    assert_eq!(full.conflicts.len(), 1);
    assert_eq!(full.placements.len(), 1);
    assert_eq!(full.placements[0].target.node, isolated);
    let mut native = false;
    if let Some(exe) = std::env::var_os("ORANGE_TEST_MAINTENANCE_DESK") {
        let child = Command::new(exe)
            .args([
                "native_operator_compares_maintenance_windows",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", owner)
            .env("ORANGE_TEST_NODE_ROOM", rooms[0].to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        native = true;
    }
    assert!(before == fingerprint(db, team).await);
    // The prepared live suggestion never changes. Losing the extra node
    // removes the hypothetical benefit of reassigning that show.
    ok(c,url,owner,json!({"operation":"set_node_drain","room":rooms[0],"node":spare,"revision":1,"drain":true})).await;
    let reduced = inspect(c, url, owner, &check).await.coverage.unwrap();
    assert_eq!(reduced.gaps.len(), 3);
    assert!(reduced.gaps.iter().all(|g| g.missing == g.minimum_missing));
    // Free the spare and move just the middle booking. The original
    // live suggestion is preserved for comparison, while choosing the
    // other live target makes both future bookings possible.
    ok(c,url,owner,json!({"operation":"set_node_drain","room":rooms[0],"node":spare,"revision":2,"drain":false})).await;
    ok(
        c,
        url,
        owner,
        json!({"operation":"reschedule","id":shows[2],"expected":0,"start":now+1800}),
    )
    .await;
    db.execute("UPDATE os_schedules SET heartbeat=floor(extract(epoch FROM clock_timestamp())),granted_at=clock_timestamp() WHERE id=$1", &[&shows[0]]).await.unwrap();
    db.execute("UPDATE os_node_workers w SET seen_at=floor(extract(epoch FROM clock_timestamp())) FROM os_routes r WHERE r.id=w.route AND r.team=$1",&[&team]).await.unwrap();
    let snapshot = fingerprint(db, team).await;
    let revised = inspect(c, url, owner, &check).await;
    assert_eq!(revised.entries[0].suggestion.as_ref().unwrap().node, common);
    let coverage = revised.coverage.unwrap();
    assert!(!coverage.gaps.is_empty() && coverage.gaps.iter().all(|g| g.minimum_missing == 0));
    let full = coverage.continuity.unwrap();
    assert_eq!(full.placements.len(), 4);
    assert!(full.unresolved.is_empty() && full.conflicts.is_empty());
    for (show, node) in shows.iter().zip([spare, common, common, isolated]) {
        assert!(
            full.placements
                .iter()
                .any(|p| p.show == *show && p.target.node == node)
        );
    }
    assert_eq!(snapshot, fingerprint(db, team).await);
    println!(
        "Overlap evidence {}",
        json!({"rooms":4,"peak":plan.peak_demand,
        "gaps":plan.gaps.iter().map(|g|json!({"start":g.starts-now,"end":g.ends-now,
            "demand":g.demand,"missing":g.missing,"minimum_missing":g.minimum_missing,
            "affected":g.involved.len()})).collect::<Vec<_>>(),
        "after_drain_minimum":reduced.gaps.iter().map(|g|g.minimum_missing).collect::<Vec<_>>(),
        "revised_live_target":true,"continuous_after_change":full.placements.len(),
        "all_had_candidates":true,"independent_room_excluded":true,"read_only":true,"native":native})
    );
}
