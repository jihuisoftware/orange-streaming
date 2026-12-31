//! Verify the node's actual packet clocks first. Then drive independent
//! faults through synthetic control reports in this disposable cluster.
use super::*;
use orange_program::viewing::Tracks;

pub(super) async fn live_tracks(lab: &Lab<'_>, fixture: &Fixture, show: &Value) -> Vec<Tracks> {
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let current = session(lab.c, lab.url, fixture, show).await;
        let clocks: Vec<_> = current["delivery"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|lane| lane["state"] == "sending")
            .filter_map(|lane| serde_json::from_value::<Tracks>(lane["tracks"].clone()).ok())
            .collect();
        if clocks.len() == 2
            && clocks
                .iter()
                .all(|t| t.audio_age_ms.is_some() && t.video_age_ms.is_some() && t.gap().is_none())
        {
            return clocks;
        }
        assert!(Instant::now() < until, "no paired delivery clocks");
        sleep(Duration::from_millis(150)).await;
    }
}

fn reading(audio: Value, video: i64) -> Value {
    json!({"delivery":[
        {"destination":"private-audio","connection":1,"state":"sending","transport":"rtmp","platform":"custom",
         "video_age_ms":video,"tracks":{"elapsed_ms":7000,"video_age_ms":video,"audio_age_ms":audio}},
        {"destination":"legacy","connection":1,"state":"sending","video_age_ms":0},
        {"destination":"boundary","connection":2,"state":"sending","video_age_ms":3000,
         "tracks":{"elapsed_ms":7000,"video_age_ms":3000,"audio_age_ms":3000}}
    ]})
}

async fn sample(db: &tokio_postgres::Client, show: i64, report: &Value, stale: bool) {
    db.execute(
        "UPDATE os_schedules SET heartbeat=$2 WHERE id=$1",
        &[&show, &now()],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_control_status SET value=$2::text::jsonb,received_at=clock_timestamp()-
        CASE WHEN $3 THEN interval '12 seconds' ELSE interval '0 seconds' END WHERE schedule=$1",
        &[&show, &report.to_string(), &stale],
    )
    .await
    .unwrap();
}

fn has(p: &Value, show: i64, kind: &str, active: bool) -> bool {
    entries(p)
        .iter()
        .any(|e| e["show"] == show && e["kind"] == kind && e["resolution"].is_null() == active)
}

pub(super) async fn exercise(
    db: &mut tokio_postgres::Client,
    lab: &Lab<'_>,
    route: i64,
    read: &str,
    foreign: &str,
    clocks: Vec<Tracks>,
) {
    let (c, url, token) = (lab.c, lab.url, lab.token);
    let tx = db.transaction().await.unwrap();
    let start = now() - 15;
    let show:i64=tx.query_one("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts,heartbeat)
        SELECT r.team,r.room,r.id,b.created_by,'measure-audio',$2,$2,$2::bigint+180,1,'{}','sending',1,$3
        FROM os_routes r JOIN os_rooms b ON r.room=b.id WHERE r.id=$1 RETURNING id",&[&route,&start,&now()]).await.unwrap().get(0);
    tx.execute("INSERT INTO os_control_status(schedule,generation,value,received_at) VALUES($1,1,$2::text::jsonb,clock_timestamp())",
        &[&show,&reading(json!(4100),3800).to_string()]).await.unwrap();
    tx.commit().await.unwrap();
    let active = wait(c, url, read, |p| {
        has(p, show, "no_audio", true) && has(p, show, "no_video", true)
    })
    .await;
    assert_eq!(active["active"], 2);
    let first = entries(&active)
        .iter()
        .find(|e| e["kind"] == "no_audio" && e["show"] == show)
        .unwrap();
    assert_eq!(first["destination"], "private-audio");
    let id = first["id"].as_i64().unwrap();
    assert_eq!(call(c, url, read, ack(id)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        call(c, url, foreign, ack(id)).await.0,
        StatusCode::NOT_FOUND
    );
    ok(c, url, token, ack(id)).await;
    let board = ok(
        c,
        url,
        read,
        json!({"operation":"multiview","after":show-1}),
    )
    .await;
    let tile = board["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["show"] == show)
        .expect("monitor row");
    assert_eq!(
        (tile["audio_alerts"].as_u64(), tile["video_alerts"].as_u64()),
        (Some(1), Some(1))
    );
    assert!(!board.to_string().contains("private-audio"));
    // Video recovers first. Malformed readings and absent legacy clocks
    // cannot clear the audio incident or break an entire sampling pass.
    sample(db, show, &reading(json!("invalid"), 10), false).await;
    let video = wait(c, url, read, |p| has(p, show, "no_video", false)).await;
    assert!(has(&video, show, "no_audio", true));
    let mut legacy = reading(json!(10), 10);
    legacy["delivery"][0]
        .as_object_mut()
        .unwrap()
        .remove("tracks");
    sample(db, show, &legacy, false).await;
    sleep(Duration::from_millis(1500)).await;
    assert!(has(
        &ok(c, url, read, page("active")).await,
        show,
        "no_audio",
        true
    ));
    sample(db, show, &reading(json!(10), 10), true).await;
    let stale = wait(c, url, read, |p| has(p, show, "status_stale", true)).await;
    assert!(has(&stale, show, "no_audio", true));
    sample(db, show, &reading(json!(3000), 10), false).await;
    let closed = wait(c, url, read, |p| p["active"] == 0).await;
    let old = entries(&closed).iter().find(|e| e["id"] == id).unwrap();
    assert_eq!(old["resolution"], "recovered");
    assert!(old["acknowledged_by"].is_i64());
    // A new connection gets its own initial audio grace period.
    let mut missing = reading(Value::Null, 0);
    missing["delivery"][0]["connection"] = json!(2);
    missing["delivery"][0]["tracks"]["elapsed_ms"] = json!(3000);
    sample(db, show, &missing, false).await;
    sleep(Duration::from_millis(1500)).await;
    assert_eq!(ok(c, url, read, page("active")).await["active"], 0);
    missing["delivery"][0]["tracks"]["elapsed_ms"] = json!(3001);
    sample(db, show, &missing, false).await;
    let again = wait(c, url, read, |p| has(p, show, "no_audio", true)).await;
    assert_eq!(again["active"], 1);
    assert!(entries(&again).iter().any(|e| e["show"] == show
        && e["kind"] == "no_audio"
        && e["id"] != id
        && e["acknowledged_by"].is_null()));
    db.execute(
        "UPDATE os_schedules SET state='ended' WHERE id=$1",
        &[&show],
    )
    .await
    .unwrap();
    wait(c, url, read, |p| p["active"] == 0).await;
    let csv = download(c, url, read, show, StatusCode::OK).await;
    let review = orange_program::team::alerts::review::scan(csv.as_slice()).unwrap();
    let raw = std::str::from_utf8(&csv).unwrap();
    assert_eq!(review.summary.scope.alerts, 4);
    assert_eq!(raw.matches("no_audio").count(), 2);
    assert!(!raw.contains("private-audio") && !raw.contains("tracks"));
    assert!(
        download(c, url, foreign, show, StatusCode::NOT_FOUND)
            .await
            .is_empty()
    );
    eprintln!(
        "Team audio evidence {}",
        json!({"live_clocks":clocks,"audio_alerts":2,"video_alerts":1,"stale_alerts":1,
        "video_recovered_first":true,"legacy_held":true,"malformed_held":true,"stale_held":true,
        "first_audio_grace_ms":3000,"new_incident":true,"export_redacted":true,"viewer_read_only":true,"foreign_denied":true})
    );
}
