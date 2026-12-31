//! Operator-confirmed handover with two live local playout supervisors.
//! The extra synthetic registration never has a sender. It exercises
//! cancellation, stale capabilities and revocation during the handshake.
use super::dispatch::{claims, history, status};
use super::*;
use orange_program::scene::{ImageStore, Input, Scene};

fn move_to(id: &Value, target: i64, key: u32) -> Value {
    json!({"operation":"transfer_show","request":{"show":id,"generation":1,
        "target":target,"request_id":format!("{key:032x}")}})
}
fn cancel(id: &Value, transfer: &Value) -> Value {
    json!({"operation":"cancel_transfer","id":id,"generation":1,"transfer":transfer["id"]})
}
async fn phase(c: &Client, url: &str, f: &Fixture, id: &Value, expected: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(22);
    loop {
        let show = status(c, url, f, id).await;
        if show["transfer"]["phase"] == expected {
            return show;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected}, got {} / {} / {}",
            show["state"],
            show["attempts"],
            show["transfer"]
        );
        sleep(Duration::from_millis(120)).await;
    }
}
fn inspect(tools: &Path, root: &Path, prefix: &str, green: bool) -> [usize; 2] {
    [0, 1].map(|i| {
        let file = root.join(format!("{prefix}-{i}.flv"));
        let video = scenes::decode(
            tools,
            &file,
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
        let frames = video.as_chunks::<768>().0;
        assert!(frames.len() >= 20, "short {prefix}-{i}");
        for frame in frames {
            let [r, g, b] = frame.as_chunks::<3>().0[0];
            if green {
                assert!(g > 135 && r < 85 && b < 110, "backup {r} {g} {b}");
            } else {
                assert!(r > 165 && g < 115 && b < 105, "primary {r} {g} {b}");
            }
        }
        if green {
            let pcm = scenes::decode(
                tools,
                &file,
                &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
            );
            assert!(pcm.len() > 24000);
            assert!(
                pcm.as_chunks::<2>()
                    .0
                    .iter()
                    .all(|b| i16::from_le_bytes(*b).unsigned_abs() <= 2)
            );
        }
        frames.len()
    })
}

pub(crate) async fn verify(
    dsn: &str,
    c: &Client,
    url: &str,
    tmp: &Path,
    tools: &Path,
    outsider: &str,
) {
    let dir = tmp.join("node-transfer");
    std::fs::create_dir(&dir).unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut original = receivers(tools, &dir, &servers, "original");
    let mut f = fixture(dsn, c, url, &dir, 72, &servers).await;
    let store = ImageStore::new(&dir);
    let package = |color| {
        let mut s = Scene::new(1, "Synthetic".into());
        s.add(Input::Pattern).unwrap();
        s.add(Input::Solid { rgb: color }).unwrap();
        s.tone = true;
        scenes::pack(&s, &store)
    };
    let main = scenes::publish(c, url, &f.token, &package([220, 56, 30])).await;
    let backup = scenes::publish(c, url, &f.token, &package([34, 185, 72])).await;
    let selected = ok(
        c,
        url,
        &f.token,
        json!({"operation":"choose_scenes","id":f.room,"revision":1,"scene":main,"backup":backup}),
    )
    .await;
    let mut op = booking(&f, 0, 125, 720);
    op["booking"]["revision"] = selected["revision"].clone();
    let booked = ok(c, url, &f.token, op).await;
    let id = &booked["id"];
    let live = wait_state(c, url, &f, id, "sending").await;
    assert_eq!(live["scene_output"], "primary");
    wait_outputs(c, url, &f, id, None).await;
    // Subsequent room edits cannot change the source used by a transfer.
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"choose_scenes","id":f.room,"revision":2,"scene":null,"backup":null}),
    )
    .await;
    let options = json!({"operation":"transfer_options","id":id,"generation":1});
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let op = ok(c, url, &f.token, invite("Operator", "operator")).await;
    let admin = ok(c, url, &f.token, invite("Backup admin", "admin")).await;
    let viewer = ok(c, url, &f.token, invite("Reader", "viewer")).await;
    let targets = ok(c, url, &f.token, options.clone()).await;
    assert_eq!(targets["targets"].as_array().unwrap().len(), 1);
    let target = targets["targets"][0]["node"].as_i64().unwrap();
    let target_name = targets["targets"][0]["name"].as_str().unwrap();
    let (db, connection) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let conn = tokio::spawn(connection);
    let source: i64 = db
        .query_one(
            "SELECT node FROM os_schedules WHERE id=$1",
            &[&id.as_i64().unwrap()],
        )
        .await
        .unwrap()
        .get(0);
    assert_ne!(source, target);
    // The named receiver must be able to take its own reserved last slot.
    assert_eq!(
        db.execute(
            "UPDATE os_nodes SET slots=1 WHERE id=$1 OR id=$2",
            &[&source, &target]
        )
        .await
        .unwrap(),
        2
    );
    let impact = |node| json!({"operation":"node_impact","room":f.room,"node":node,"revision":1});
    let report = ok(c, url, &f.token, impact(source)).await;
    assert_eq!(report["active_total"], 1);
    assert_eq!(report["entries"][0]["show"], *id);
    assert_eq!(report["entries"][0]["state"], "sending");
    assert_eq!(report["entries"][0]["suggestion"]["node"], target);
    assert!(!report.to_string().contains(&main));
    assert_eq!(claims(&db, id).await, 3);
    for token in [&op["token"], &viewer["token"]] {
        for request in [options.clone(), move_to(id, target, 721)] {
            assert_eq!(
                call(c, url, token.as_str().unwrap(), request).await.0,
                StatusCode::FORBIDDEN
            );
        }
    }
    assert_eq!(
        call(c, url, outsider, options.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, outsider, move_to(id, target, 721)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, &f.token, move_to(id, source, 721)).await.0,
        StatusCode::PRECONDITION_FAILED
    );
    let drain = |node, revision, drain| json!({"operation":"set_node_drain","room":f.room,"node":node,"revision":revision,"drain":drain});
    ok(c, url, &f.token, drain(target, 1, true)).await;
    let blocked = ok(c, url, &f.token, impact(source)).await;
    assert_eq!(blocked["entries"][0]["alternatives"], 0);
    assert!(blocked["entries"][0]["suggestion"].is_null());
    assert_eq!(claims(&db, id).await, 3);
    assert_eq!(
        call(c, url, &f.token, move_to(id, target, 721)).await.0,
        StatusCode::PRECONDITION_FAILED
    );
    ok(c, url, &f.token, drain(target, 2, false)).await;

    let offline:i64=db.query_one("INSERT INTO os_nodes(name,slots,hardware) VALUES('transfer-dormant',1,'{\"arch\":\"fixture\"}') RETURNING id",&[]).await.unwrap().get(0);
    db.execute(
        "INSERT INTO os_team_nodes(team,node) VALUES($1,$2)",
        &[&f.team, &offline],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_routes(team,room,route,node) VALUES($1,$2,$3,$4)",
        &[&f.team, &f.room, &f.route, &offline],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_workers(route,node,runner,seen_at,scene_protocol,transfer_ready)
        VALUES($1,$2,'private-receiver',floor(extract(epoch FROM clock_timestamp())),2,true)",
        &[&f.route, &offline],
    )
    .await
    .unwrap();
    let waiting = ok(c, url, &f.token, move_to(id, offline, 722)).await;
    assert_eq!(waiting["phase"], "waiting");
    let outgoing = ok(c, url, &f.token, impact(source)).await;
    let incoming = ok(c, url, &f.token, impact(offline)).await;
    assert_eq!(outgoing["entries"][0]["state"], "leaving");
    assert_eq!(incoming["entries"][0]["state"], "incoming");
    assert_eq!(claims(&db, id).await, 3);
    assert_eq!(
        call(c, url, &f.token, move_to(id, target, 723)).await.0,
        StatusCode::CONFLICT
    );
    let cancellation = cancel(id, &waiting);
    assert_eq!(
        call(c, url, op["token"].as_str().unwrap(), cancellation.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    for _ in 0..2 {
        assert_eq!(
            ok(c, url, &f.token, cancellation.clone()).await["phase"],
            "cancelled"
        );
    }
    let expired = ok(c, url, &f.token, move_to(id, offline, 724)).await;
    db.execute("UPDATE os_node_transfers SET requested_at=clock_timestamp()-interval '20 seconds' WHERE id=$1",
        &[&expired["id"].as_i64().unwrap()]).await.unwrap();
    let current = phase(c, url, &f, id, "expired").await;
    assert_eq!(current["attempts"], 1);
    let denied = ok(
        c,
        url,
        admin["token"].as_str().unwrap(),
        move_to(id, offline, 725),
    )
    .await;
    ok(c,url,&f.token,json!({"operation":"change_member","id":admin["id"],"change":{"role":"viewer","active":false}})).await;
    db.execute("UPDATE os_node_transfers SET phase='ready',ready_at=clock_timestamp(),receiver='private-receiver' WHERE id=$1",
        &[&denied["id"].as_i64().unwrap()]).await.unwrap();
    let current = phase(c, url, &f, id, "aborted").await;
    assert_eq!(current["attempts"], 1);
    assert_eq!(claims(&db, id).await, 3);
    assert_eq!(current["state"], "sending");
    wait_outputs(c, url, &f, id, None).await;

    let request = move_to(id, target, 726);
    let start = Instant::now();
    let result = ok(c, url, &f.token, request.clone()).await;
    assert_eq!(
        ok(c, url, &f.token, request.clone()).await["id"],
        result["id"]
    );
    assert_eq!(
        call(c, url, &f.token, move_to(id, offline, 726)).await.0,
        StatusCode::CONFLICT
    );
    scenes::end(&mut original).await;
    let (mut replacement, frames) = recovery::listeners(tools, &dir, &servers, "replacement");
    let recovered = phase(c, url, &f, id, "sending").await;
    let elapsed = start.elapsed().as_millis();
    assert_eq!(recovered["attempts"], 2);
    assert_eq!(recovered["state"], "sending");
    assert_eq!(recovered["scene_output"], "backup");
    assert_eq!(recovered["transfer"]["actual"], target_name);
    assert_eq!(recovered["ends"], live["ends"]);
    assert_eq!(recovered["scene_digest"], main);
    assert!(recovered["transfer"]["release_to_send_ms"].is_i64());
    assert_eq!(claims(&db, id).await, 3);
    assert_eq!(ok(c, url, &f.token, request).await["phase"], "sending");
    assert_eq!(
        call(c, url, &f.token, options).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, &f.token, move_to(id, source, 727)).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, &f.token, cancel(id, &result)).await.0,
        StatusCode::CONFLICT
    );
    assert!(
        f._agents
            .iter_mut()
            .all(|a| a.0.try_wait().unwrap().is_none())
    );
    wait_outputs(c, url, &f, id, None).await;
    let decoded = recovery::decoded(start, frames).await;
    let operator = op["token"].as_str().unwrap();
    let marks = recovery::recognize(c, url, operator, id, 2, "transfer").await;
    sleep(Duration::from_millis(1200)).await;
    // Simulate a different, eligible receiver disappearing immediately
    // after its acknowledgment. There must be no alternate sender while
    // it holds priority, and automatic recovery must remain possible.
    db.execute(
        "UPDATE os_node_workers SET seen_at=floor(extract(epoch FROM clock_timestamp()))
        WHERE route=$1 AND node=$2",
        &[&f.route, &offline],
    )
    .await
    .unwrap();
    let mut next = move_to(id, offline, 729);
    next["request"]["generation"] = 2.into();
    let fallback_start = Instant::now();
    let lost = ok(c, url, &f.token, next).await;
    db.execute("UPDATE os_node_transfers SET phase='ready',ready_at=clock_timestamp(),receiver='private-receiver'
        WHERE id=$1",&[&lost["id"].as_i64().unwrap()]).await.unwrap();
    let released = phase(c, url, &f, id, "released").await;
    assert_eq!(released["attempts"], 2);
    assert_eq!(released["state"], "queued");
    assert_eq!(claims(&db, id).await, 0);
    // An older supervisor that does not know the selection rule must
    // not be able to take the next generation early either.
    let mut client = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let guard = tokio::spawn(client.1);
    let tx = client.0.transaction().await.unwrap();
    let invalid = tx
        .execute(
            "UPDATE os_schedules SET attempts=attempts+1 WHERE id=$1",
            &[&id.as_i64().unwrap()],
        )
        .await
        .unwrap_err();
    assert_eq!(
        invalid.as_db_error().unwrap().message(),
        "planned transfer has priority"
    );
    tx.rollback().await.unwrap();
    drop(client.0);
    guard.await.unwrap().unwrap();
    scenes::end(&mut replacement).await;
    let (mut rescue, frames) = recovery::listeners(tools, &dir, &servers, "fallback");
    let fallback = phase(c, url, &f, id, "fallback").await;
    assert_eq!(fallback["attempts"], 3);
    assert_eq!(fallback["scene_output"], "backup");
    assert_eq!(claims(&db, id).await, 3);
    let lag = fallback["transfer"]["release_to_send_ms"].as_i64().unwrap();
    assert!(lag >= 3000);
    wait_outputs(c, url, &f, id, None).await;
    let rescue_decoded = recovery::decoded(fallback_start, frames).await;
    let rescue_marks = recovery::recognize(c, url, operator, id, 3, "transfer").await;
    sleep(Duration::from_millis(1100)).await;
    dispatch::stop(c, url, &f, id, &mut rescue).await;
    assert_eq!(claims(&db, id).await, 0);
    let runs = history(c, url, &f, id).await;
    assert_eq!(runs.len(), 3);
    recovery::archived(&runs[1], "transfer", &marks);
    recovery::archived(&runs[0], "transfer", &rescue_marks);
    assert!(runs[2]["recovery"].is_null());
    assert_eq!(runs[1]["node_name"], target_name);
    assert_eq!(runs[1]["reason"], "transferred");
    assert_eq!(runs[1]["transfers"][0]["phase"], "fallback");
    assert_eq!(runs[2]["reason"], "transferred");
    let history = &runs[2]["transfers"];
    assert_eq!(history.as_array().unwrap().len(), 4);
    assert_eq!(history[0]["phase"], "sending");
    assert_eq!(history[1]["phase"], "aborted");
    assert_eq!(history[2]["phase"], "expired");
    assert_eq!(history[3]["phase"], "cancelled");
    assert!(!history.to_string().contains("private-receiver"));
    let generations = ok(
        c,
        url,
        &f.token,
        json!({"operation":"usage_detail","id":id}),
    )
    .await;
    assert_eq!(generations["generations"].as_array().unwrap().len(), 3);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"logical_nodes":2,"outputs":2,
        "maintenance_checked":true,"pending_impact":true,"unchanged_end":true,"frozen_scene":true,"operator_and_viewer_refused":true,"cross_team_refused":true,
        "same_node_refused":true,"draining_refused":true,"cancelled":true,"expired":true,
        "revocation_aborted":true,"stale_generation_refused":true,"idempotent":true,
        "supervisors_survived":true,"generations":3,"metered_generations":3,"claims_after_stop":0,
        "stalled_target_simulated":true,"early_claim_blocked":true,"fallback_release_to_send_ms":lag,
        "request_to_decoded_ms":decoded,"release_to_report":marks,
        "fallback_request_to_decoded_ms":rescue_decoded,"fallback_release_to_report":rescue_marks,
        "loopback_platform_recognition_rejected":true,"stale_recognition_rejected":true,
        "ordinary_observation_excluded":true,"first_confirmation_preserved":true,
        "fallback_frames":inspect(tools,&dir,"fallback",true),
        "request_to_sending_ms":elapsed,"release_to_sending_ms":history[0]["release_to_send_ms"],
        "original_frames":inspect(tools,&dir,"original",false),
        "protected_frames":inspect(tools,&dir,"replacement",true),"backup_silent":true});
    println!("Transfer evidence {report}");
    drop(db);
    conn.await.unwrap().unwrap();
}
