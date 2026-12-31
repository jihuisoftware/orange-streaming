//! Every window can have a matching while a spanning booking has to
//! move midway. Check the real API before and after one operator edit.
use super::*;

pub(super) async fn verify(dsn: &str, db: &Db, c: &Client, url: &str) {
    let a = admin(dsn, "Maintenance continuity");
    let owner = a["token"].as_str().unwrap();
    let team = ok(c, url, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    db.execute("UPDATE os_teams SET parallel_limit=4 WHERE id=$1", &[&team])
        .await
        .unwrap();
    let source = node(db, "A-continuity").await;
    let blue = node(db, "B-continuity").await;
    let green = node(db, "C-continuity").await;
    let spare = node(db, "D-continuity").await;
    let now: i64 = db
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let mut ids = vec![];
    let mut rooms = vec![];
    let mut revisions = vec![];
    for (i, (start, duration, nodes)) in [
        (600, 1200, vec![source, blue]),
        (900, 1800, vec![source, blue, green]),
        (1800, 1200, vec![source, green]),
        (1200, 300, vec![source, spare]),
    ]
    .into_iter()
    .enumerate()
    {
        let room = ok(
            c,
            url,
            owner,
            json!({"operation":"create_room","request_id":format!("{:032x}",i+720),
            "draft":{"title":"private-bridge","opening":"private-line","rundown":{}}}),
        )
        .await["id"]
            .as_i64()
            .unwrap();
        let route = route(db, team, room, &nodes).await;
        let show = ok(
            c,
            url,
            owner,
            json!({"operation":"book","booking":{
            "room":room,"route":route,"revision":1,"start":now+start,"duration_secs":duration,
            "request_id":format!("{:032x}",i+740)}}),
        )
        .await;
        rooms.push(room);
        ids.push(show["id"].as_i64().unwrap());
        revisions.push(show["time_revision"].as_i64().unwrap());
    }
    let check = json!({"operation":"node_impact","node":source,"room":rooms[0],"revision":1});
    let initial = fingerprint(db, team).await;
    let before = inspect(c, url, owner, &check).await.coverage.unwrap();
    assert_eq!(before.peak_demand, 3);
    assert!(before.gaps.is_empty());
    let blocked = before.continuity.unwrap();
    assert_eq!(blocked.conflicts, [ids[..3].to_vec()]);
    assert_eq!(blocked.placements.len(), 1);
    assert_eq!(blocked.placements[0].show, ids[3]);
    assert_eq!(blocked.placements[0].target.node, spare);
    assert!(blocked.unresolved.is_empty());
    assert_eq!(fingerprint(db, team).await, initial);
    let change = ok(
        c,
        url,
        owner,
        json!({"operation":"reschedule","id":ids[2],"expected":revisions[2],"start":now+2700}),
    )
    .await;
    assert_eq!(change["starts"], now + 2700);
    let moved = fingerprint(db, team).await;
    let after = inspect(c, url, owner, &check).await.coverage.unwrap();
    let fixed = after.continuity.unwrap();
    assert!(after.gaps.is_empty() && fixed.conflicts.is_empty() && fixed.unresolved.is_empty());
    assert_eq!(fixed.placements.len(), 4);
    for (show, node) in ids.iter().zip([blue, green, green, spare]) {
        assert!(
            fixed
                .placements
                .iter()
                .any(|p| p.show == *show && p.target.node == node)
        );
    }
    assert_eq!(fingerprint(db, team).await, moved);
    println!(
        "Whole show evidence {}",
        json!({"rooms":4,"peak":3,"interval_gaps":0,
        "conflicting_shows":blocked.conflicts[0].len(),"independent_placements":blocked.placements.len(),
        "after_reschedule":fixed.placements.len(),"shared_boundary":true,"inspection_read_only":true})
    );
}
