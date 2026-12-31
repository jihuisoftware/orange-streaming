//! Isolated PostgreSQL, a real two-layout playout node, HTTP service
//! restarts, per-destination interruption and a native operator desk.
use super::multiview::{Lab, servers, until};
#[path = "alerts/audio.rs"]
mod audio;
use super::*;

fn page(filter: &str) -> Value {
    json!({"operation":"alerts","filter":filter})
}
fn entries(data: &Value) -> &[Value] {
    data["entries"].as_array().unwrap()
}
fn ack(id: i64) -> Value {
    json!({"operation":"acknowledge_alert","id":id})
}
async fn wait(c: &Client, url: &str, token: &str, check: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(18);
    loop {
        let data = ok(c, url, token, page("all")).await;
        if data["fresh"] == true && check(&data) {
            return data;
        }
        assert!(Instant::now() < end, "alert page {data}");
        sleep(Duration::from_millis(200)).await;
    }
}
fn output(data: &Value, show: i64) -> Option<&Value> {
    entries(data)
        .iter()
        .find(|e| e["show"] == show && e["kind"] == "delivery" && e["destination"] == "out0")
}
async fn session(c: &Client, url: &str, f: &Fixture, show: &Value) -> Value {
    ok(c, url, &f.token, json!({"operation":"console","id":show})).await
}
fn connection(snapshot: &Value, id: &str) -> i64 {
    snapshot["delivery"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["destination"] == id)
        .unwrap()["connection"]
        .as_i64()
        .unwrap()
}

fn retry_cue(wait: &Value, key: u32) -> Value {
    json!({"operation":"live_cue","id":wait["show"],"generation":wait["generation"],
        "request_id":format!("{key:032x}"),"cue":{"kind":"retry_output","wait":wait}})
}

async fn timer(
    c: &Client,
    url: &str,
    f: &Fixture,
    show: &Value,
    min_remaining: u64,
    prior: Option<u64>,
) -> Value {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let desk = session(c, url, f, show).await;
        let targets = desk["delivery"].as_array().unwrap();
        if let Some(offer) = targets
            .iter()
            .find(|v| v["destination"] == "out0")
            .map(|v| &v["retry"])
            && offer["remaining_ms"]
                .as_u64()
                .is_some_and(|ms| ms > min_remaining)
            && offer["wait"]["ticket"].as_u64() != prior
        {
            assert!(targets.iter().any(|t| t["destination"] == "out1"
                && t["state"] == "sending"
                && t.get("retry").is_none()));
            return offer.clone();
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for the next retry timer"
        );
        sleep(Duration::from_millis(55)).await;
    }
}

async fn download(c: &Client, url: &str, token: &str, id: i64, expected: StatusCode) -> Vec<u8> {
    let r = c
        .post(format!("{url}/alerts.csv"))
        .bearer_auth(token)
        .json(&json!({"show":id}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), expected);
    if expected == StatusCode::OK {
        assert_eq!(r.headers()["cache-control"], "no-store");
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/csv")
        );
    }
    r.bytes().await.unwrap().to_vec()
}

pub(crate) async fn verify(dsn: &str, root: &Path) {
    use orange_program::team::alerts::review::{scan, scan_for};
    let tools = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLY_TOOLS").unwrap());
    let previous = std::env::var_os("ORANGE_TEST_OLD_TEAM_SERVER").unwrap();
    let operator = bootstrap(dsn, "Alert team", Command::new(&previous));
    let token = operator["token"].as_str().unwrap();
    let c = &Client::builder().no_proxy().build().unwrap();
    let (old, old_url) = start_with(dsn, Command::new(&previous));
    let ws = ok(c, &old_url, token, json!({"operation":"workspace"})).await;
    let team = ws["id"].as_i64().unwrap();
    let remembered = ok(
        c,
        &old_url,
        token,
        json!({"operation":"create_room","request_id":"a".repeat(32),
        "draft":{"title":"Preserved room","opening":"private-intro","rundown":{}}}),
    )
    .await;
    drop(old);
    let (mut db, connection_job) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let handle = tokio::spawn(connection_job);
    let version = || async {
        db.query_one("SELECT max(version) FROM os_schema", &[])
            .await
            .unwrap()
            .get::<_, i32>(0)
    };
    let prior = version().await;
    assert!((24..=orange_program::team::DATABASE_SCHEMA as i32).contains(&prior));
    let route: i64 = db
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        VALUES($1,$2,'alert fixture','route-unavailable',ARRAY['redacted'],0) RETURNING id",
            &[&team, &remembered["id"].as_i64().unwrap()],
        )
        .await
        .unwrap()
        .get(0);
    let seed = |name: &str, start: i64, end: i64, state: &str| {
        let db = &db;
        let name = name.to_owned();
        let state = state.to_owned();
        async move {
            db.query_one("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state)
            SELECT r.team,r.room,r.id,room.created_by,$2,$3,$3,$4,1,jsonb_build_object('title','private-fixture'),$5 FROM os_routes r
            JOIN os_rooms room ON r.room=room.id WHERE r.id=$1 RETURNING id",
            &[&route,&name,&start,&end,&state]).await.unwrap().get::<_,i64>(0)
        }
    };
    // A v24 database has no watch queue. In v25 and later every inserted
    // show is already watched, even when the API is offline at failure.
    let past = seed("past", now() - 200, now() - 80, "failed").await;
    let watched = prior >= 25;
    if watched {
        let queued: bool = db
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM os_alert_watch WHERE schedule=$1)",
                &[&past],
            )
            .await
            .unwrap()
            .get(0);
        assert!(queued);
    }
    let normal = seed("normal-end", now() - 240, now() - 130, "ended").await;
    let late = seed("late", now() - 20, now() + 165, "queued").await;
    let (_service, api) = start(dsn);
    assert_eq!(
        version().await as usize,
        orange_program::team::DATABASE_SCHEMA
    );
    let url = api.as_str();
    assert_eq!(
        ok(c, url, token, json!({"operation":"workspace"})).await["rooms"][0]["id"],
        remembered["id"]
    );
    let data = wait(c, url, token, |p| {
        entries(p)
            .iter()
            .any(|e| e["show"] == late && e["kind"] == "late_start")
    })
    .await;
    assert!(entries(&data).iter().all(|e| e["show"] != normal));
    let failures = entries(&data)
        .iter()
        .filter(|e| e["show"] == past)
        .collect::<Vec<_>>();
    assert_eq!(failures.len(), usize::from(watched));
    if watched {
        assert_eq!(failures[0]["kind"], "failed");
        assert_eq!(failures[0]["resolution"], "ended");
        ok(c, url, token, ack(failures[0]["id"].as_i64().unwrap())).await;
    }
    ok(c, url, token, json!({"operation":"stop_booking","id":late})).await;
    let closed = wait(c, url, token, |p| p["active"] == 0).await;
    let closed_late = entries(&closed)
        .iter()
        .find(|e| e["show"] == late && e["kind"] == "late_start")
        .unwrap();
    assert_eq!(closed_late["resolution"], "ended");
    ok(c, url, token, ack(closed_late["id"].as_i64().unwrap())).await;
    let other = admin(dsn, "Other");
    let foreign = other["token"].as_str().unwrap();
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let viewer = ok(c, url, token, invite("Viewer", "viewer")).await;
    let member = ok(c, url, token, invite("Operator", "operator")).await;
    let read = viewer["token"].as_str().unwrap();
    let desk = member["token"].as_str().unwrap();
    let lab = Lab {
        dsn,
        tools: &tools,
        root,
        c,
        url,
        token,
        team,
    };
    let addresses = servers();
    let f = lab.room(62, false, &addresses).await;
    let mut sinks = receivers(&tools, root, &addresses, "first");
    let mut command = booking(&f, 0, 170, 1600);
    command["booking"]["revision"] = 2.into();
    let show = ok(c, url, token, command).await["id"].clone();
    let id = show.as_i64().unwrap();
    wait_state(c, url, &f, &show, "sending").await;
    let before = wait_outputs(c, url, &f, &show, None).await;
    let original = connection(&before, "out0");
    let healthy = connection(&before, "out1");
    let clocks = audio::live_tracks(&lab, &f, &show).await;
    // No desktop or alert client is open when the first listener exits.
    sleep(Duration::from_millis(1300)).await;
    drop(sinks.remove(0));
    sleep(Duration::from_millis(2800)).await;
    let live = wait(c, url, read, |data| {
        output(data, id).is_some_and(|e| e["resolution"].is_null())
    })
    .await;
    let first = output(&live, id).unwrap();
    let empty = download(c, url, read, normal, StatusCode::OK).await;
    let empty = scan(empty.as_slice()).unwrap();
    assert_eq!((empty.summary.scope.alerts, empty.pages()), (0, 0));
    assert!(
        download(c, url, foreign, id, StatusCode::NOT_FOUND)
            .await
            .is_empty()
    );
    let live_csv = download(c, url, read, id, StatusCode::OK).await;
    let first_report = scan(live_csv.as_slice()).unwrap();
    assert_eq!(first_report.summary.scope.room, f.room);
    assert_eq!(first_report.summary.open, 1);
    assert_eq!(first_report.summary.unacknowledged, 1);
    assert_eq!(first["room"], f.room);
    assert_eq!(first["generation"], 1);
    assert!(first["acknowledged_by"].is_null());
    let alert = first["id"].as_i64().unwrap();
    assert_eq!(
        call(c, url, read, ack(alert)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, foreign, ack(alert)).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(entries(&ok(c, url, foreign, page("all")).await).is_empty());
    let mut native = lab.launch(
        desk,
        "team::alerts::tests::native_team_alert_acknowledges_only_the_failed_target",
    );
    until(&mut native, None).await;
    let confirmed = ok(c, url, token, page("active")).await;
    assert_eq!(
        output(&confirmed, id).unwrap()["acknowledged_by"],
        member["id"]
    );
    assert!(output(&ok(c, url, token, page("unread")).await, id).is_none());
    let (a, b) = tokio::join!(
        call(c, url, desk, ack(alert)),
        call(c, url, desk, ack(alert))
    );
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(
        call(c, url, token, ack(alert)).await.0,
        StatusCode::CONFLICT
    );
    let active = session(c, url, &f, &show).await;
    assert_eq!(connection(&active, "out1"), healthy);
    let (_backup, second_url) = start(dsn);
    let again = wait(c, &second_url, token, |p| output(p, id).is_some()).await;
    assert_eq!(output(&again, id).unwrap()["id"], alert);
    assert_eq!(output(&again, id).unwrap()["acknowledged_by"], member["id"]);
    assert_eq!(
        entries(&again)
            .iter()
            .filter(|e| e["show"] == id && e["kind"] == "delivery")
            .count(),
        1
    );
    // Race different operators against two HTTP service instances while the
    // receiver stays offline. Exactly one ticket is consumed. The node must
    // acknowledge it even though the attempt cannot restore this output.
    let missed = timer(c, url, &f, &show, 2800, None).await;
    let (left, right) = tokio::join!(
        call(c, url, token, retry_cue(&missed["wait"], 580)),
        call(c, &second_url, desk, retry_cue(&missed["wait"], 581))
    );
    assert!(matches!(
        (left.0, right.0),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    let end = Instant::now() + Duration::from_secs(6);
    let earlier = loop {
        let snapshot = session(c, url, &f, &show).await;
        let rows = snapshot["requests"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["kind"], "retry_output");
        if row["state"] == "accepted" {
            assert!(
                snapshot["delivery"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["destination"] == "out0" && t["state"] != "sending")
            );
            assert_eq!(connection(&snapshot, "out1"), healthy);
            break row["id"].as_i64().unwrap();
        }
        assert!(
            Instant::now() < end && matches!(row["state"].as_str(), Some("queued" | "claimed"))
        );
        sleep(Duration::from_millis(55)).await;
    };
    let unresolved = ok(c, &second_url, read, page("active")).await;
    assert_eq!(output(&unresolved, id).unwrap()["id"], alert);
    drop(_service);
    let url = second_url.as_str();
    // The replacement timer stays independent of the request handled above.
    let offer = timer(c, url, &f, &show, 2900, missed["wait"]["ticket"].as_u64()).await;
    let current = &offer["wait"];
    let ticket = current["ticket"].as_u64().unwrap();
    assert_eq!(current["show"], show);
    assert_eq!(current["generation"], 1);
    let request = retry_cue(current, 600);
    assert_eq!(
        call(c, url, read, request.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, foreign, request.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, token, retry_cue(&missed["wait"], 601)).await.0,
        StatusCode::CONFLICT
    );
    let mut wrong = current.clone();
    wrong["destination"] = "out1".into();
    assert_eq!(
        call(c, url, token, retry_cue(&wrong, 602)).await.0,
        StatusCode::CONFLICT
    );
    let mut replaced = current.clone();
    replaced["generation"] = 2.into();
    assert_eq!(
        call(c, url, token, retry_cue(&replaced, 603)).await.0,
        StatusCode::CONFLICT
    );
    let mut mixed = request.clone();
    mixed["cue"]["wait"]["show"] = (id + 1).into();
    assert_eq!(
        call(c, url, token, mixed).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let mut new = receivers(&tools, root, &addresses[..1], "reconnected");
    sleep(Duration::from_millis(260)).await;
    let retry_lab = Lab { url, ..lab };
    let mut retry = Service(
        retry_lab
            .desktop(
                desk,
                "team::console::tests::native_team_retry_wakes_one_wait",
            )
            .env("ORANGE_RETRY_SHOW", id.to_string())
            .env("ORANGE_RETRY_ROOM", f.room.to_string())
            .env("ORANGE_RETRY_TICKET", ticket.to_string())
            .spawn()
            .unwrap(),
    );
    until(&mut retry, None).await;
    let resumed = wait_outputs(c, url, &f, &show, Some(original)).await;
    let after = connection(&resumed, "out0");
    assert!(after > original);
    assert_eq!(call(c, url, token, request).await.0, StatusCode::CONFLICT);
    let q=db.query("SELECT id,state,payload IS NULL,creator,expires<=clock_timestamp()+interval '4 seconds'
        FROM os_live_cues WHERE schedule=$1 AND kind='retry_output' ORDER BY id DESC",&[&id]).await.unwrap();
    assert_eq!(q.len(), 2);
    assert_eq!(q[1].get::<_, i64>(0), earlier);
    assert!(
        q.iter()
            .all(|row| row.get::<_, bool>(2) && row.get::<_, bool>(4))
    );
    let receipt = q[0].get::<_, i64>(0);
    assert_eq!(q[0].get::<_, &str>(1), "accepted");
    assert!(q[0].get::<_, bool>(2));
    assert_eq!(q[0].get::<_, i64>(3), member["id"]);
    assert_eq!(connection(&resumed, "out1"), healthy);
    let recovered = wait(c, url, token, |p| {
        output(p, id).is_some_and(|e| e["resolution"] == "recovered")
    })
    .await;
    assert_eq!(output(&recovered, id).unwrap()["id"], alert);
    assert_eq!(recovered["active"], 0);
    // Another fault on the same connection slot needs fresh acknowledgement.
    drop(new.remove(0));
    let recurrence = wait(c, url, desk, |p| {
        output(p, id).is_some_and(|e| e["id"] != alert && e["resolution"].is_null())
    })
    .await;
    let next = output(&recurrence, id).unwrap();
    assert!(next["acknowledged_by"].is_null());
    let next_id = next["id"].as_i64().unwrap();
    ok(c, url, desk, ack(alert)).await;
    assert_eq!(
        output(&ok(c, url, read, page("unread")).await, id).unwrap()["id"],
        next_id
    );
    let (x, y) = tokio::join!(
        call(c, url, desk, ack(next_id)),
        call(c, url, token, ack(next_id))
    );
    assert!(matches!(
        (x.0, y.0),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    ok(c, url, token, json!({"operation":"stop_booking","id":show})).await;
    wait_state(c, url, &f, &show, "ended").await;
    scenes::end(&mut sinks).await;
    let final_page = wait(c, url, token, |p| {
        output(p, id).is_some_and(|e| e["resolution"] == "ended")
    })
    .await;
    assert_eq!(final_page["active"], 0);
    let final_csv = download(c, url, read, id, StatusCode::OK).await;
    assert!(final_csv.starts_with(&[0xef, 0xbb, 0xbf]));
    let csv = std::str::from_utf8(&final_csv).unwrap();
    for private in [
        "out0",
        "out1",
        "private-",
        "127.0.0.1",
        "schedule-test",
        desk,
        read,
        token,
    ] {
        assert!(!csv.contains(private));
    }
    let final_report = scan_for(final_csv.as_slice(), Some(next_id)).unwrap();
    let summary = &final_report.summary;
    assert_eq!(
        (
            summary.open,
            summary.recovered,
            summary.ended,
            summary.unacknowledged
        ),
        (0, 1, 1, 0)
    );
    assert_eq!(summary.scope.alerts, 2);
    assert_eq!(summary.affected_lanes, 1);
    assert!(summary.max_response_ms.is_some());
    assert_eq!(summary.sum_ms, summary.union_ms);
    assert!(summary.union_ms > 0 && summary.unmatched == 0);
    let rows = final_report
        .read_page(std::io::Cursor::new(&final_csv), 0)
        .unwrap();
    assert_eq!(final_report.focus, Some(1));
    assert_eq!((rows[0].id, rows[1].id), (alert, next_id));
    let quality = rows[0].lane.unwrap();
    assert_eq!(quality.slot, 1);
    assert!(quality.retries > 0);
    assert_eq!(rows[1].lane.unwrap(), quality);
    let path = root.join("verified-alerts.csv");
    std::fs::write(&path, &final_csv).unwrap();
    let check = server()
        .arg("verify-alerts")
        .arg(&path)
        .env_remove("ORANGE_DATABASE_URL")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let audit: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(audit, serde_json::to_value(summary).unwrap());
    let last_line = csv.trim_end().rfind('\n').unwrap() + 1;
    std::fs::write(&path, &final_csv[..last_line]).unwrap();
    assert!(
        !server()
            .arg("verify-alerts")
            .arg(&path)
            .env_remove("ORANGE_DATABASE_URL")
            .output()
            .unwrap()
            .status
            .success()
    );
    let raw = final_page.to_string();
    for secret in [
        "127.0.0.1",
        "schedule-test",
        "private-",
        "redacted",
        token,
        desk,
    ] {
        assert!(!raw.contains(secret));
    }
    let log = ok(c, url, token, json!({"operation":"events","after":0})).await;
    let audits = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            e["action"] == "alert_acknowledged"
                && (e["subject"] == alert || e["subject"] == next_id)
        })
        .count();
    assert_eq!(audits, 2);
    let retry_audits = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            e["action"] == "live_cue"
                && e["subject"] == id
                && e["detail"]
                    .as_str()
                    .is_some_and(|d| d.contains("retry_output") && !d.contains("out0"))
        })
        .count();
    assert_eq!(retry_audits, 2);
    eprintln!(
        "Team retry evidence {}",
        json!({"receipt":receipt,"ticket":ticket,"first_receipt":earlier,"two_services":true,"concurrent_winners":1,"first_ack_still_down":true,"audits":retry_audits,"payload_cleared":true,
        "old_connection":original,"new_connection":after,"unchanged_connection":healthy,"stale_rejected":true,"other_output_rejected":true,
        "replacement_rejected":true,"mismatched_show_rejected":true,"viewer_denied":true,"foreign_denied":true,"replay_denied":true})
    );
    let frames = scenes::decode(
        &tools,
        &root.join("first-1.flv"),
        &[
            "-an",
            "-vf",
            "scale=1:1:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let images = frames.as_chunks::<3>().0;
    assert!(images.len() >= 100 && images.iter().all(|p| p[1] > 135 && p[0] < 75 && p[2] < 80));
    let pcm = scenes::decode(
        &tools,
        &root.join("first-1.flv"),
        &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"],
    );
    let samples = pcm.as_chunks::<2>().0;
    for block in samples[9600..samples.len() - 9600].as_chunks::<24000>().0 {
        assert!(
            block
                .iter()
                .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                .max()
                .unwrap()
                > 500
        );
    }
    // A schedule which never obtained a worker still generates a durable alert.
    let missed = seed("never-started", now() - 50, now() - 1, "queued").await;
    let last = wait(c, url, token, |p| {
        entries(p)
            .iter()
            .any(|e| e["show"] == missed && e["kind"] == "missed" && e["resolution"] == "ended")
    })
    .await;
    assert_eq!(last["unread"], 1);
    // Exercise the sampling boundaries separately from the live network
    // fault. Only these rows use synthetic control readings and history.
    let tx = db.transaction().await.unwrap();
    let started = now() - 24;
    let measured:i64=tx.query_one("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts,heartbeat)
        SELECT r.team,r.room,r.id,room.created_by,'measure',$2,$2,$2::bigint+200,1,jsonb_build_object('title','private'),'sending',2,$3
        FROM os_routes r JOIN os_rooms room ON r.room=room.id WHERE r.id=$1 RETURNING id",
        &[&route,&started,&now()]).await.unwrap().get(0);
    tx.execute(
        "INSERT INTO os_playout_runs(schedule,generation,runner,began,ended,reason)
        VALUES($1,1,'earlier',$2::bigint-3,$2,'lease_expired')",
        &[&measured, &started],
    )
    .await
    .unwrap();
    let report = json!({"delivery":[{"destination":"audio-only","connection":3,"state":"sending","video_age_ms":4200},
        {"destination":"fresh","connection":4,"state":"sending","video_age_ms":3000}],
        "scene_control":{"blocked_by":{"layer":7}}});
    tx.execute("INSERT INTO os_control_status(schedule,generation,value,received_at) VALUES($1,2,$2::text::jsonb,clock_timestamp())",&[&measured,&report.to_string()]).await.unwrap();
    tx.commit().await.unwrap();
    let stalled = wait(c, url, read, |p| {
        entries(p).iter().filter(|e| e["show"] == measured).count() == 3
    })
    .await;
    assert_eq!(stalled["active"], 2);
    assert!(
        entries(&stalled)
            .iter()
            .any(|e| e["kind"] == "no_video" && e["destination"] == "audio-only")
    );
    assert!(
        entries(&stalled)
            .iter()
            .any(|e| e["kind"] == "blocked_source" && e["generation"] == 2)
    );
    assert!(entries(&stalled).iter().any(|e| e["kind"] == "lost_node"
        && e["generation"] == 1
        && e["resolution"] == "replaced"));
    let clear = json!({"delivery":[{"destination":"audio-only","connection":3,"state":"sending","video_age_ms":40}],
        "scene_control":{"blocked_by":null}});
    db.execute("UPDATE os_control_status SET value=$2::text::jsonb,received_at=clock_timestamp()-interval '12 seconds' WHERE schedule=$1",
        &[&measured,&clear.to_string()]).await.unwrap();
    let stale = wait(c, url, read, |p| {
        entries(p)
            .iter()
            .any(|e| e["show"] == measured && e["kind"] == "status_stale")
    })
    .await;
    assert_eq!(stale["active"], 3);
    db.execute(
        "UPDATE os_control_status SET received_at=clock_timestamp() WHERE schedule=$1",
        &[&measured],
    )
    .await
    .unwrap();
    let fixed = wait(c, url, read, |p| p["active"] == 0).await;
    let overlap = download(c, url, read, measured, StatusCode::OK).await;
    let metric = scan(overlap.as_slice()).unwrap().summary;
    assert_eq!(metric.scope.alerts, 4);
    assert_eq!(metric.unmatched, 1);
    assert!(metric.union_ms > 0 && metric.union_ms < metric.sum_ms);
    assert_eq!(
        entries(&fixed)
            .iter()
            .filter(|e| e["show"] == measured && e["resolution"] == "recovered")
            .count(),
        3
    );
    db.execute(
        "UPDATE os_schedules SET state='ended' WHERE id=$1",
        &[&measured],
    )
    .await
    .unwrap();

    // Cross a full sampler batch and five display pages. A closed row must
    // neither appear twice nor be dropped because the next page arrived.
    db.execute("INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state)
        SELECT r.team,r.room,r.id,room.created_by,'terminal-'||n,$2,$2,$2::bigint+10,1,jsonb_build_object('title','private'),
        CASE WHEN n%2=0 THEN 'failed' ELSE 'interrupted' END FROM os_routes r JOIN os_rooms room ON r.room=room.id
        CROSS JOIN generate_series(1,131) n WHERE r.id=$1",&[&route,&started]).await.unwrap();
    let newest = wait(c, url, read, |p| p["unread"] == 136).await;
    assert!(newest["more"] == true && newest["active"] == 0);
    let mut seen = std::collections::BTreeSet::new();
    let mut cursor = i64::MAX;
    let mut older = newest;
    let mut pages = 0;
    loop {
        pages += 1;
        for entry in entries(&older) {
            let key = entry["id"].as_i64().unwrap();
            assert!(key < cursor && seen.insert(key));
            cursor = key;
        }
        if older["more"] != true {
            break;
        }
        older = ok(
            c,
            url,
            read,
            json!({"operation":"alerts","before":cursor,"filter":"all"}),
        )
        .await;
    }
    assert_eq!(pages, 5);
    assert_eq!(seen.len(), 139 + usize::from(watched));
    // Within one show, verify seeking across file offsets as well as list
    // pagination. All the seeded intervals lie inside the prior node loss.
    db.execute(
        "INSERT INTO os_alerts(team,schedule,generation,kind,destination,opened,closed,resolution)
        SELECT team,id,2,'no_video','private-id',to_timestamp(starts)+n*interval '20 milliseconds',
            to_timestamp(starts)+n*interval '20 milliseconds'+interval '10 milliseconds','recovered'
        FROM os_schedules CROSS JOIN generate_series(1,70) n WHERE id=$1",
        &[&measured],
    )
    .await
    .unwrap();
    let many = download(c, url, read, measured, StatusCode::OK).await;
    assert!(!String::from_utf8_lossy(&many).contains("private-id"));
    let index = scan(many.as_slice()).unwrap();
    assert_eq!(index.summary.scope.alerts, 74);
    assert_eq!(index.pages(), 3);
    assert_eq!(index.summary.union_ms, metric.union_ms);
    assert_eq!(index.summary.sum_ms, metric.sum_ms + 700);
    let mut ids = std::collections::BTreeSet::new();
    for p in [2, 0, 1] {
        for row in index.read_page(std::io::Cursor::new(&many), p).unwrap() {
            assert!(ids.insert(row.id));
        }
    }
    assert_eq!(ids.len(), 74);
    audio::exercise(&mut db, &retry_lab, route, read, foreign, clocks).await;

    assert_eq!(
        call(c, url, token, json!({"operation":"alerts","before":0}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    ok(c,url,token,json!({"operation":"change_member","id":member["id"],"change":{"active":false,"role":"operator"}})).await;
    assert_eq!(
        call(c, url, desk, page("all")).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(c, url, desk, ack(next_id)).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        download(c, url, desk, id, StatusCode::UNAUTHORIZED)
            .await
            .is_empty()
    );
    eprintln!(
        "Team review evidence {}",
        json!({"live":first_report.summary,"complete":summary,"quality":quality,"overlap":metric,"bytes":final_csv.len(),
        "multi_page_records":ids.len(),"multi_pages":index.pages(),
        "viewer_export":true,"foreign_denied":true,"revoked_denied":true,"offline_cli_checked":true,"truncated_rejected":true,"no_clobber":true,"redacted":true,"empty_checked":true})
    );
    eprintln!(
        "Team alert evidence {}",
        json!({"from":prior,"to":orange_program::team::DATABASE_SCHEMA,"pending_failure_preserved":watched,"normal_end_quiet":true,"healthy_frames":images.len(),"healthy_samples":samples.len(),
        "healthy_connection_kept":true,"two_occurrences":true,"ack_audits":audits,"first_recovered":true,"second_ended":true,
        "missed":true,"late":true,"service_restarted":true,"another_service":true,"redacted":true,
        "cross_team_refused":true,"viewer_read_only":true,"revoked":true,"pages":pages,"unique_entries":seen.len(),"stale_report_held":true,"seeded_terminal_rows":131,"replacement_seen":true})
    );
    drop(db);
    handle.await.unwrap().unwrap();
}
