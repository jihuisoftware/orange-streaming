//! Exercise real publication and booking. Only node registrations are synthetic.
use super::packages::{check, fingerprint, publish};
use super::*;
use orange_program::{
    scene::{ImageStore, Input, Scene},
    team::{
        Show,
        package_check::{Outcome, Selection},
        preflight::Obstacle,
    },
};

pub(super) async fn verify(dsn: &str) {
    let admin_key = admin(dsn, "frozen checks");
    let stranger = admin(dsn, "other");
    let owner = admin_key["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let api = url.as_str();
    let endpoint = format!("{api}/package-check");
    let client = Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .unwrap();
    let c = &client;
    let team = ok(c, api, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let op = ok(
        c,
        api,
        owner,
        json!({"operation":"invite","invite":{"name":"desk","role":"operator"}}),
    )
    .await;
    let key = op["token"].as_str().unwrap();
    let viewer = ok(
        c,
        api,
        owner,
        json!({"operation":"invite","invite":{"name":"reader","role":"viewer"}}),
    )
    .await;

    let actor = assets::edition("3", "orange-duck");
    assert_eq!(
        assets::post(c, api, key, &actor).await.status(),
        StatusCode::OK
    );
    let digest = actor.digest();
    let room = ok(
        c,
        api,
        key,
        json!({"operation":"create_room","request_id":"e".repeat(32),
        "draft":{"title":"private show","opening":"private script",
        "rundown":{"presenters":{(digest.clone()):{"voice":{"id":"private-voice"}}}}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let mut scene = Scene::new(1, "private primary".into());
    scene
        .add(Input::Avatar {
            digest: digest.clone(),
        })
        .unwrap();
    let (primary, _) = publish(c, api, key, &store, &scene).await;
    let mut slate = Scene::new(2, "private backup".into());
    slate.add(Input::Solid { rgb: [15, 46, 86] }).unwrap();
    let (backup, _) = publish(c, api, key, &store, &slate).await;
    let choose = |revision, main: Option<&str>, spare: Option<&str>| json!({"operation":"choose_scenes","id":room,"revision":revision,"scene":main,"backup":spare});
    ok(c, api, key, choose(1, Some(&primary), Some(&backup))).await;
    ok(
        c,
        api,
        key,
        json!({"operation":"choose_asset","id":room,"revision":2,"digest":digest}),
    )
    .await;
    let (mut db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let task = tokio::spawn(conn);
    let route: i64 = db
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        VALUES($1,$2,'route','private-route',ARRAY['private-output'],0) RETURNING id",
            &[&team, &room],
        )
        .await
        .unwrap()
        .get(0);
    let now: i64 = db
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let node: i64 = db
        .query_one(
            "INSERT INTO os_nodes(name,slots,hardware)
        VALUES('private-node',4,'{\"arch\":\"test\"}') RETURNING id",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    db.execute(
        "INSERT INTO os_team_nodes(team,node) VALUES($1,$2)",
        &[&team, &node],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_routes(team,room,route,node) VALUES($1,$2,$3,$4)",
        &[&team, &room, &route, &node],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_workers(route,node,runner,seen_at,voices,scene_protocol)
        SELECT $1,$2,r,$3,'[{\"id\":\"private-voice\",\"language\":\"zh-CN\",\"name\":\"local\"}]',1
        FROM unnest(ARRAY['private-a','private-b']) r",
        &[&route, &node, &now],
    )
    .await
    .unwrap();
    db.execute(
        "INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        VALUES($1,$2,'private-a',$3,ARRAY['demo:3b'],ARRAY['demo:3b'])",
        &[&route, &node, &now],
    )
    .await
    .unwrap();
    let booked: Show = serde_json::from_value(
        ok(
            c,
            api,
            key,
            json!({"operation":"book","booking":{
        "room":room,"revision":3,"route":route,"start":now+3600,"duration_secs":90,
        "preferred_model":"demo:3b","request_id":"a".repeat(32)}}),
        )
        .await,
    )
    .unwrap();
    assert_eq!(booked.required_voice.as_deref(), Some("private-voice"));
    let selection = Selection::queued(team, &booked).unwrap();
    // Change the draft to use just the old backup. The queued show must
    // still check both original scenes and the original presenter.
    ok(c, api, key, choose(3, Some(&backup), None)).await;
    ok(
        c,
        api,
        key,
        json!({"operation":"choose_asset","id":room,"revision":4,"digest":null}),
    )
    .await;
    let saved = Selection {
        team,
        room,
        revision: 5,
        booking: None,
    };
    let before = fingerprint(&db).await;
    let report = check(c, &endpoint, key, selection).await;
    assert!(report.matches_show(team, &booked));
    assert_eq!(
        [report.primary, report.backup, report.actor],
        [Some(Outcome::Verified); 3]
    );
    let ready = report.readiness.unwrap();
    assert_eq!(
        (ready.ready_nodes, ready.ready_workers, ready.with_model),
        (1, 2, Some(1))
    );
    assert_eq!(
        call(
            c,
            &endpoint,
            viewer["token"].as_str().unwrap(),
            json!(selection)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            c,
            &endpoint,
            stranger["token"].as_str().unwrap(),
            json!(selection)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let mut wrong = selection;
    wrong.room += 1;
    assert_eq!(
        call(c, &endpoint, key, json!(wrong)).await.0,
        StatusCode::NOT_FOUND
    );
    let mut wrong = selection;
    wrong.booking.as_mut().unwrap().route += 1;
    assert_eq!(
        call(c, &endpoint, key, json!(wrong)).await.0,
        StatusCode::CONFLICT
    );
    let mut native = false;
    if let Some(exe) = std::env::var_os("ORANGE_TEST_PACKAGE_DESK") {
        let result = Command::new(exe)
            .args([
                "native_operator_rechecks_the_frozen_show",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                api.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", key)
            .env("ORANGE_TEST_PACKAGE_ROOM", room.to_string())
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        native = true;
    }
    db.execute(
        "UPDATE os_node_workers SET seen_at=floor(extract(epoch FROM clock_timestamp())),
        voices='[]' WHERE route=$1",
        &[&route],
    )
    .await
    .unwrap();
    db.execute(
        "UPDATE os_scene_chunks SET payload=set_byte(payload,0,get_byte(payload,0)#1)
        WHERE team=$1 AND digest=$2 AND part=0",
        &[&team, &primary],
    )
    .await
    .unwrap();
    let altered = check(c, &endpoint, key, selection).await;
    assert_eq!(
        [altered.primary, altered.backup, altered.actor],
        [
            Some(Outcome::Mismatch),
            Some(Outcome::Verified),
            Some(Outcome::Verified)
        ]
    );
    let blocked = altered.readiness.unwrap();
    assert_eq!(
        (
            blocked.ready_nodes,
            blocked.ready_workers,
            blocked.with_model
        ),
        (0, 0, Some(0))
    );
    assert_eq!(blocked.obstacles, [Obstacle::Voice]);
    let other = check(c, &endpoint, key, saved).await;
    assert_eq!(
        [other.primary, other.backup, other.actor],
        [Some(Outcome::Verified), None, None]
    );
    assert!(other.readiness.is_none());
    assert_eq!(before, fingerprint(&db).await);

    // A -> B -> A: restoring the original start does not revive an old check.
    let edit = |expected, start| json!({"operation":"reschedule","id":booked.id,"expected":expected,"start":start});
    ok(c, api, key, edit(0, now + 7200)).await;
    let restored: Show =
        serde_json::from_value(ok(c, api, key, edit(1, booked.starts)).await).unwrap();
    assert_eq!(restored.time_revision, Some(2));
    assert_eq!(
        call(c, &endpoint, key, json!(selection)).await.0,
        StatusCode::CONFLICT
    );
    let fresh = Selection::queued(team, &restored).unwrap();
    assert!(
        check(c, &endpoint, key, fresh)
            .await
            .matches_show(team, &restored)
    );
    let tx = db.transaction().await.unwrap();
    tx.batch_execute("LOCK TABLE os_scene_chunks IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let scan = tokio::spawn(c.post(&endpoint).bearer_auth(key).json(&fresh).send());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !tx.query_one("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE relation='os_scene_chunks'::regclass AND NOT granted)",&[]).await.unwrap().get::<_,bool>(0) {
        assert!(std::time::Instant::now()<until);
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    ok(
        c,
        api,
        key,
        json!({"operation":"stop_booking","id":booked.id,"expected":2}),
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(scan.await.unwrap().unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(
        call(c, &endpoint, key, json!(fresh)).await.0,
        StatusCode::CONFLICT
    );
    eprintln!(
        "Queued verification evidence {}",
        json!({"native":native,"booked_revision":3,"draft_revision":5,
        "frozen_verified":3,"ready_workers":ready.ready_workers,"ready_nodes":ready.ready_nodes,
        "preferred_model_workers":ready.with_model,"missing_voice_workers_ready":blocked.ready_workers,
        "same_size_damage_detected":true,"current_draft_unaffected":true,"read_only":true,
        "viewer_denied":true,"wrong_team_denied":true,"wrong_room_denied":true,
        "time_revision_rechecked":true,"cancelled_during_scan":true})
    );
    drop(db);
    task.abort();
}
