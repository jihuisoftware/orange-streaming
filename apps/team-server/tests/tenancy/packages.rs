//! Exercise real package publication and HTTP verification in an isolated
//! database. No playout workers, capture devices or destinations.
use super::*;
use orange_program::{
    scene::{ImageStore, Input, Scene, media::Clip},
    team::{
        SCENE_MIME, SCENE_PART,
        package_check::{Outcome, Report, Selection},
    },
};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

pub(super) async fn publish(
    client: &Client,
    url: &str,
    key: &str,
    store: &ImageStore,
    scene: &Scene,
) -> (String, usize) {
    let tmp = tempfile::tempdir().unwrap();
    let name = tmp.path().join("fixture.orange-scene");
    store.export_scene(scene, &name).unwrap();
    let bytes = std::fs::read(&name).unwrap();
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let n = bytes.len();
    let r = client
        .post(format!("{url}/scenes/{digest}"))
        .bearer_auth(key)
        .header("content-type", SCENE_MIME)
        .body(bytes)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    (digest, n)
}

pub(super) async fn check(c: &Client, path: &str, key: &str, request: Selection) -> Report {
    let response = c
        .post(path)
        .bearer_auth(key)
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.text().await.unwrap();
    assert!(!body.contains("private") && !body.contains(key) && body.len() < 1024);
    let r: Report = serde_json::from_str(&body).unwrap();
    assert_eq!(r.selection, request);
    assert!(r.checked_at > 0);
    r
}

pub(super) async fn fingerprint(db: &tokio_postgres::Client) -> String {
    db.query_one(
        "SELECT jsonb_build_array(
        (SELECT count(*) FROM os_schedules),(SELECT count(*) FROM os_events),
        (SELECT count(*) FROM os_show_rates),(SELECT count(*) FROM os_live_outputs),
        (SELECT sum(revision) FROM os_rooms))::text",
        &[],
    )
    .await
    .unwrap()
    .get(0)
}

pub(super) async fn verify(dsn: &str) {
    let owner = admin(dsn, "package test");
    let outsider = admin(dsn, "unrelated");
    let owner = owner["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap();
    let c = &client;
    let team = ok(c, &url, owner, json!({"operation":"workspace"})).await["id"]
        .as_i64()
        .unwrap();
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let operator = ok(c, &url, owner, invite("desk", "operator")).await;
    let viewer = ok(c, &url, owner, invite("review", "viewer")).await;
    let key = operator["token"].as_str().unwrap();
    let room = ok(
        c,
        &url,
        key,
        json!({"operation":"create_room","request_id":"abc001f0066778855ddee006efebaa01",
        "draft":{"title":"private studio","opening":"private script","rundown":{"items":[]}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let endpoint = format!("{url}/package-check");
    let mut selection = Selection {
        team,
        room,
        revision: 1,
        booking: None,
    };
    assert_eq!(
        call(c, &endpoint, key, json!(selection)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let pack = assets::edition("2", "orange-duck");
    let actor = pack.digest();
    assert_eq!(
        assets::post(c, &url, key, &pack).await.status(),
        StatusCode::OK
    );
    let updated = ok(
        c,
        &url,
        key,
        json!({"operation":"choose_asset","id":room,"revision":1,"digest":actor}),
    )
    .await;
    selection.revision = updated["revision"].as_i64().unwrap();
    let only = check(c, &endpoint, key, selection).await;
    assert_eq!(
        (only.primary, only.backup, only.actor),
        (None, None, Some(Outcome::Verified))
    );

    // A real, silent PCM file makes the primary span multiple SQL pages.
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let file = tmp.path().join("private.wav");
    let n = 5 * SCENE_PART as u32 + 362;
    let mut data = b"RIFF".to_vec();
    data.extend((n + 36).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(48000u32.to_le_bytes());
    data.extend(96000u32.to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend(n.to_le_bytes());
    data.resize(n as usize + 44, 0);
    std::fs::write(&file, data).unwrap();
    let mut scene = Scene::new(1, "private primary".into());
    scene
        .add(Input::Media {
            clip: Clip::new(store.import_clip(&file).unwrap()),
        })
        .unwrap();
    let (primary, len) = publish(c, &url, key, &store, &scene).await;
    assert!(len > 5 * SCENE_PART);
    let mut scene = Scene::new(2, "private backup".into());
    scene.add(Input::Solid { rgb: [28, 88, 109] }).unwrap();
    let (backup, _) = publish(c, &url, key, &store, &scene).await;
    let updated=ok(c,&url,key,json!({"operation":"choose_scenes","id":room,"revision":selection.revision,"scene":primary,"backup":backup})).await;
    assert_eq!(
        call(c, &endpoint, key, json!(selection)).await.0,
        StatusCode::CONFLICT
    );
    selection.revision = updated["revision"].as_i64().unwrap();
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
            outsider["token"].as_str().unwrap(),
            json!(selection)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let mut extra = json!(selection);
    extra["digest"] = primary.clone().into();
    assert_eq!(
        call(c, &endpoint, key, extra).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (mut db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let task = tokio::spawn(conn);
    let route: i64 = db
        .query_one(
            "INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        VALUES($1,$2,'test','fixture',ARRAY['private-destination'],0) RETURNING id",
            &[&team, &room],
        )
        .await
        .unwrap()
        .get(0);
    let before = fingerprint(&db).await;
    let good = check(c, &endpoint, owner, selection).await;
    assert_eq!(
        [good.primary, good.backup, good.actor],
        [Some(Outcome::Verified); 3]
    );
    let mut native = false;
    if let Some(exe) = std::env::var_os("ORANGE_TEST_PACKAGE_DESK") {
        let result = Command::new(exe)
            .args([
                "native_operator_verifies_saved_packages",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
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
    assert_eq!(
        db.execute(
            "UPDATE os_scene_chunks SET payload=set_byte(payload,0,get_byte(payload,0)#1)
        WHERE team=$1 AND digest=$2 AND part=4",
            &[&team, &primary]
        )
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        db.execute(
            "UPDATE os_assets SET payload=set_byte(payload,0,get_byte(payload,0)#1)
        WHERE team=$1 AND digest=$2",
            &[&team, &actor]
        )
        .await
        .unwrap(),
        1
    );
    let quick = ok(
        c,
        &url,
        key,
        json!({"operation":"check_booking","check":{
            "room":room,"revision":selection.revision,"route":route,"start":0,"duration_secs":60
        }}),
    )
    .await;
    assert_eq!(quick["primary_complete"], true);
    let altered = check(c, &endpoint, key, selection).await;
    assert_eq!(
        [altered.primary, altered.backup, altered.actor],
        [
            Some(Outcome::Mismatch),
            Some(Outcome::Verified),
            Some(Outcome::Mismatch)
        ]
    );
    db.execute(
        "DELETE FROM os_scene_chunks WHERE team=$1 AND digest=$2 AND part=0",
        &[&team, &backup],
    )
    .await
    .unwrap();
    assert_eq!(
        check(c, &endpoint, key, selection).await.backup,
        Some(Outcome::Incomplete)
    );
    db.execute(
        "UPDATE os_scene_chunks SET part=12 WHERE team=$1 AND digest=$2 AND part=2",
        &[&team, &primary],
    )
    .await
    .unwrap();
    assert_eq!(
        check(c, &endpoint, key, selection).await.primary,
        Some(Outcome::Incomplete)
    );
    assert_eq!(fingerprint(&db).await, before);

    // Hold the first page while two authenticated scans occupy the
    // service slots. An unrelated workspace request must still succeed.
    // Neither the operator nor the owner may receive a stale report.
    for downgrade in [false, true] {
        let tx = db.transaction().await.unwrap();
        tx.batch_execute("LOCK TABLE os_scene_chunks IN ACCESS EXCLUSIVE MODE")
            .await
            .unwrap();
        let scan = |actor: &str| {
            tokio::spawn(c.post(&endpoint).bearer_auth(actor).json(&selection).send())
        };
        let pending = scan(key);
        let second = scan(owner);
        let until = Instant::now() + Duration::from_secs(3);
        while tx.query_one("SELECT count(*) FROM pg_locks WHERE relation='os_scene_chunks'::regclass AND NOT granted",&[])
            .await.unwrap().get::<_,i64>(0) < 2 {
            assert!(Instant::now()<until);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            call(c, &endpoint, owner, json!(selection)).await.0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            ok(c, &url, key, json!({"operation":"workspace"})).await["id"],
            team
        );
        if downgrade {
            ok(c,&url,owner,json!({"operation":"change_member","id":operator["id"],"change":{"role":"viewer","active":true}})).await;
        } else {
            ok(
                c,
                &url,
                owner,
                json!({"operation":"update_room","id":room,"change":{"revision":selection.revision,
                "draft":{"title":"updated","opening":"","rundown":{"items":[]}}}}),
            )
            .await;
        }
        tx.commit().await.unwrap();
        let first = pending.await.unwrap().unwrap().status();
        let other = second.await.unwrap().unwrap().status();
        if downgrade {
            assert_eq!((first, other), (StatusCode::FORBIDDEN, StatusCode::OK));
        } else {
            assert_eq!((first, other), (StatusCode::CONFLICT, StatusCode::CONFLICT));
            selection.revision += 1;
        }
    }
    let version: String = db
        .query_one("SHOW server_version", &[])
        .await
        .unwrap()
        .get(0);
    eprintln!(
        "Package verification evidence {}",
        json!({"postgres":version,"primary_bytes":len,
        "parts":len.div_ceil(SCENE_PART),"native":native,"verified":3,"same_size_mismatches":2,
        "gap_detected":true,"missing_backup":true,"actor_only":true,"wrong_team_denied":true,
        "viewer_denied":true,"stale_rejected":true,"membership_rechecked":true,"room_change_rechecked":true,"concurrent_scans":2,"excess_scan_rejected":true,
        "quick_length_check_still_passed":true,"read_only":true})
    );
    drop(db);
    task.abort();
}
