//! End-to-end presenter transport with a frozen scene, independent RTMP
//! receivers and a transfer to a second local playout supervisor.
use super::*;
use orange_program::scene::{ImageStore, Input, Scene};

struct Desk<'a> {
    client: &'a Client,
    url: &'a str,
    token: &'a str,
    id: &'a Value,
}
impl Desk<'_> {
    async fn read(&self) -> Value {
        ok(
            self.client,
            self.url,
            self.token,
            json!({"operation":"console","id":self.id}),
        )
        .await
    }
    async fn wait(
        &self,
        generation: i32,
        state: &str,
        index: Option<usize>,
        minimum: u64,
    ) -> Value {
        let until = Instant::now() + Duration::from_secs(22);
        loop {
            let console = self.read().await;
            let p = &console["programme"];
            let cursor = &p["progress"];
            if console["generation"] == generation
                && p["fresh"] == true
                && p["pending"] == false
                && cursor["state"] == state
                && cursor["index"] == json!(index)
                && cursor["position_ms"].as_u64().is_some_and(|n| n >= minimum)
            {
                return console;
            }
            assert!(
                Instant::now() < until,
                "expected {state} at index {index:?}, got {p} with {:?}",
                console["requests"]
            );
            sleep(Duration::from_millis(120)).await
        }
    }
    fn cue(&self, snapshot: &Value, n: u64, operation: Value) -> Value {
        json!({"operation":"live_cue","id":self.id,"generation":snapshot["generation"],"request_id":format!("{n:032x}"),
            "cue":{"kind":"programme","expected":snapshot["programme"]["progress"]["revision"],
                "scene_revision":snapshot["scene_control"]["revision"],"operation":operation}})
    }
    async fn send(&self, request: &Value) -> i64 {
        let submit = ok(self.client, self.url, self.token, request.clone()).await;
        let receipt = submit["requests"][0]["id"].as_i64().unwrap();
        let same = ok(self.client, self.url, self.token, request.clone()).await;
        assert_eq!(same["requests"][0]["id"], receipt);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let current = self.read().await;
            let last = &current["requests"][0];
            assert_eq!(last["id"], receipt);
            assert_eq!(last["kind"], "programme");
            if last["state"] == "accepted" {
                return receipt;
            }
            assert!(
                Instant::now() < until
                    && matches!(last["state"].as_str(), Some("queued" | "claimed")),
                "{last}"
            );
            sleep(Duration::from_millis(130)).await
        }
    }
    async fn refuse(&self, request: Value, expected: StatusCode) {
        assert_eq!(
            call(self.client, self.url, self.token, request).await.0,
            expected
        )
    }
}

fn audio(tools: &Path, file: &Path) -> Vec<i16> {
    scenes::decode(
        tools,
        file,
        &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
    )
    .as_chunks::<2>()
    .0
    .iter()
    .map(|b| i16::from_le_bytes(*b))
    .collect()
}

// The full-screen path has no scene revision. Lose the actual owner,
// then verify silent recovery and an explicit operator restart.
async fn native_replacement(
    c: &Client,
    url: &str,
    f: &mut Fixture,
    dir: &Path,
    tools: &Path,
    servers: &[String],
) -> Value {
    let selected = ok(
        c,
        url,
        &f.token,
        json!({"operation":"choose_scenes","id":f.room,"revision":5,"scene":null,"backup":null}),
    )
    .await;
    let draft = json!({"title":"Full screen","opening":"原始房间单独的开场白。".repeat(6),
        "rundown":{"items":[{"title":"Walk","text":"一起来看小动物。欢迎来到今天的宠物街。"}]}});
    let changed = ok(
        c,
        url,
        &f.token,
        json!({"operation":"update_room","id":f.room,
        "change":{"revision":selected["revision"],"draft":draft}}),
    )
    .await;
    let mut initial = receivers(tools, dir, servers, "native-first");
    let mut book = booking(f, 0, 100, 750);
    book["booking"]["revision"] = changed["revision"].clone();
    let booked = ok(c, url, &f.token, book).await;
    let id = &booked["id"];
    let live = wait_state(c, url, f, id, "sending").await;
    let desk = Desk {
        client: c,
        url,
        token: &f.token,
        id,
    };
    let first = desk.wait(1, "playing", Some(0), 700).await;
    assert!(first["scene_control"].is_null());
    wait_outputs(c, url, f, id, None).await;
    let runner = live["runner"].as_str().unwrap();
    let owner = f
        ._agents
        .iter()
        .position(|s| runner.contains(&format!("-{}-", s.0.id())))
        .unwrap();
    drop(f._agents.remove(owner));
    scenes::end(&mut initial).await;
    let mut spare = receivers(tools, dir, servers, "native-spare");
    let awaiting = desk.wait(2, "awaiting_segment", None, 0).await;
    assert_eq!(awaiting["programme"]["progress"]["count"], 1);
    assert_eq!(awaiting["programme"]["segments"][0]["title"], "Walk");
    assert_eq!(awaiting["recovery"]["origin"], "lease_expired");
    wait_outputs(c, url, f, id, None).await;
    sleep(Duration::from_millis(1500)).await;
    let play = desk.cue(&awaiting, 751, json!({"action":"play_from","index":0}));
    let mut bad = play.clone();
    bad["cue"]["scene_revision"] = 0.into();
    desk.refuse(bad, StatusCode::CONFLICT).await;
    desk.send(&play).await;
    let active = desk.wait(2, "playing", Some(0), 200).await;
    let duration = active["programme"]["progress"]["total_ms"]
        .as_u64()
        .unwrap();
    desk.wait(2, "completed", None, 0).await;
    dispatch::stop(c, url, f, id, &mut spare).await;
    let starts = [0, 1].map(|i| {
        let pcm = audio(tools, &dir.join(format!("native-spare-{i}.flv")));
        let first = pcm.iter().position(|s| s.unsigned_abs() > 200).unwrap();
        assert!(first > 48000 && pcm[..48000].iter().all(|s| s.unsigned_abs() <= 3));
        let last = pcm.iter().rposition(|s| s.unsigned_abs() > 200).unwrap();
        assert!((last - first) / 48 > 650 && (last - first) / 48 < duration as usize + 100);
        first / 48
    });
    assert_eq!(starts[0], starts[1]);
    json!({"owner_lost":true,"origin":"lease_expired","opening_removed":true,"segments":1,
        "invalid_scene_rejected":true,"first_sound_ms":starts,"duration_ms":duration,"completed":true})
}

pub(crate) async fn verify(
    dsn: &str,
    c: &Client,
    url: &str,
    tmp: &Path,
    tools: &Path,
    outsider: &str,
) {
    let dir = tmp.join("team-programme");
    std::fs::create_dir(&dir).unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut original = receivers(tools, &dir, &servers, "initial");
    let mut f = fixture(dsn, c, url, &dir, 73, &servers).await;
    let token = &f.token;
    let actor = assets::edition("73", "orange-duck");
    assert!(
        assets::post(c, url, token, &actor)
            .await
            .status()
            .is_success()
    );
    let mut scene = Scene::new(1, "Team presenter".into());
    scene
        .add(Input::Avatar {
            digest: actor.digest(),
        })
        .unwrap();
    let digest =
        scenes::publish(c, url, token, &scenes::pack(&scene, &ImageStore::new(&dir))).await;
    ok(
        c,
        url,
        token,
        json!({"operation":"choose_asset","id":f.room,"revision":1,"digest":actor.digest()}),
    )
    .await;
    ok(
        c,
        url,
        token,
        json!({"operation":"choose_scenes","id":f.room,"revision":2,"scene":digest,"backup":null}),
    )
    .await;
    let draft = json!({"title":"Booked","opening":"欢迎来到宠物街，接下来和我们一起去看不同的小动物。".repeat(7),
        "rundown":{"opening_gestures":[{"at_ms":0,"action":"blink"}],
        "items":[{"title":"Park","gestures":[{"at_ms":0,"action":"greet"}],"text":"第一段讲解，沿着街道看小伙伴们玩耍。".repeat(6)},
                           {"title":"Garden","kind":"closing","gestures":[{"at_ms":70,"action":"greet"}],"text":"第二段讲解。小伙伴们在花园里散步，今天就讲到这里。"}]}});
    ok(
        c,
        url,
        token,
        json!({"operation":"update_room","id":f.room,"change":{"revision":3,"draft":draft}}),
    )
    .await;
    let mut book = booking(&f, 0, 135, 730);
    book["booking"]["revision"] = 4.into();
    let booked = ok(c, url, token, book).await;
    let id = &booked["id"];
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let operator = ok(c, url, token, invite("Desk", "operator")).await;
    let viewer = ok(c, url, token, invite("Reader", "viewer")).await;
    let desk = Desk {
        client: c,
        url,
        token: operator["token"].as_str().unwrap(),
        id,
    };
    wait_state(c, url, &f, id, "sending").await;
    wait_outputs(c, url, &f, id, None).await;
    let first = desk.wait(1, "playing", Some(0), 500).await;
    assert_eq!(first["programme"]["progress"]["count"], 3);
    assert_eq!(first["programme"]["segments"][0]["kind"], "opening");
    assert!(first["gesture_cue"]["segment"].is_null());
    assert_eq!(first["gesture_cue"]["outcome"], "started");
    assert_eq!(first["gesture_cue"]["mark"]["action"], "blink");
    assert!(!first["programme"].to_string().contains("宠物街"));
    // New room content must not retarget either generation.
    ok(
        c,
        url,
        token,
        json!({"operation":"update_room","id":f.room,"change":{"revision":4,
        "draft":{"title":"Edited","opening":"changed","rundown":{}}}}),
    )
    .await;

    let allowed = &first["gesture"];
    assert_eq!(allowed["greet_ms"], 1200);
    let gesture = |n: u64| {
        json!({"operation":"live_cue","id":id,"generation":1,"request_id":format!("{n:032x}"),
        "cue":{"kind":"gesture","edit":{"revision":allowed["revision"],"action":"greet"}}})
    };
    let ask = gesture(7401);
    for (key, status) in [
        (outsider, StatusCode::NOT_FOUND),
        (viewer["token"].as_str().unwrap(), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(call(c, url, key, ask.clone()).await.0, status);
    }
    let requested = ok(c, url, desk.token, ask.clone()).await;
    let number = requested["requests"][0]["id"].clone();
    assert_eq!(requested["requests"][0]["kind"], "gesture");
    assert_eq!(
        ok(c, url, desk.token, ask).await["requests"][0]["id"],
        number
    );
    let until = Instant::now() + Duration::from_secs(12);
    let completed = loop {
        let s = desk.read().await;
        if s["gesture"]["last"]["phase"] == "completed" && s["requests"][0]["state"] == "accepted" {
            break s;
        }
        assert!(
            Instant::now() < until,
            "gesture {:?} {:?}",
            s["gesture"],
            s["requests"]
        );
        sleep(Duration::from_millis(150)).await;
    };
    assert!(completed["gesture"]["last"]["rendered_48k"].is_u64());
    assert_eq!(completed["remaining_calls"], first["remaining_calls"]);
    assert!(
        completed["programme"]["progress"]["position_ms"].as_u64()
            > first["programme"]["progress"]["position_ms"].as_u64()
    );
    desk.refuse(gesture(7402), StatusCode::CONFLICT).await;
    eprintln!(
        "Team gesture evidence {}",
        json!({"action":completed["gesture"]["last"],"viewer_denied":true,"outsider_denied":true,
       "retry_deduplicated":true,"stale_rejected":true,"model_allowance_unchanged":true,"script_advanced":true})
    );
    let pause = desk.cue(&first, 731, json!({"action":"pause"}));
    for (key, code) in [
        (outsider, StatusCode::NOT_FOUND),
        (viewer["token"].as_str().unwrap(), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(call(c, url, key, pause.clone()).await.0, code)
    }
    let ack = desk.send(&pause).await;
    let paused = desk.wait(1, "paused", Some(0), 500).await;
    let at = paused["programme"]["progress"]["position_ms"]
        .as_u64()
        .unwrap();
    sleep(Duration::from_millis(1150)).await;
    assert_eq!(
        desk.read().await["programme"]["progress"]["position_ms"],
        at
    );
    desk.refuse(
        desk.cue(&first, 732, json!({"action":"pause"})),
        StatusCode::CONFLICT,
    )
    .await;
    desk.refuse(
        desk.cue(&paused, 731, json!({"action":"resume"})),
        StatusCode::CONFLICT,
    )
    .await;
    desk.send(&desk.cue(&paused, 733, json!({"action":"resume"})))
        .await;
    let resumed = desk.wait(1, "playing", Some(0), at + 300).await;
    desk.send(&desk.cue(&resumed, 734, json!({"action":"skip"})))
        .await;
    let skipped = desk.wait(1, "playing", Some(1), 300).await;
    assert_eq!(skipped["programme"]["segments"][1]["title"], "Park");
    assert_eq!(skipped["gesture_cue"]["segment"], 1);
    assert_eq!(skipped["gesture_cue"]["mark"]["action"], "greet");
    assert_eq!(skipped["gesture_cue"]["outcome"], "started");
    let options = ok(
        c,
        url,
        token,
        json!({"operation":"transfer_options","id":id,"generation":1}),
    )
    .await;
    let target = &options["targets"][0]["node"];
    ok(
        c,
        url,
        token,
        json!({"operation":"transfer_show","request":{"show":id,"generation":1,
        "target":target,"request_id":format!("{:032x}",735)}}),
    )
    .await;
    scenes::end(&mut original).await;
    let mut next = receivers(tools, &dir, &servers, "replacement");
    let covered = desk.wait(2, "awaiting_segment", None, 0).await;
    assert_eq!(covered["programme"]["progress"]["count"], 2);
    assert_eq!(covered["programme"]["segments"][0]["title"], "Park");
    assert_eq!(covered["programme"]["segments"][1]["title"], "Garden");
    assert_eq!(covered["scene_control"]["backup"], true);
    let play = json!({"action":"play_from","index":1});
    desk.refuse(
        desk.cue(&covered, 736, play.clone()),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let switched = scenes::switch(c, url, &f, id, 2, 0, false).await;
    sleep(Duration::from_millis(1500)).await;
    let ready = desk.wait(2, "awaiting_segment", None, 0).await;
    assert!(covered["gesture_cue"].is_null() && ready["gesture_cue"].is_null());
    desk.refuse(desk.cue(&covered, 737, play.clone()), StatusCode::CONFLICT)
        .await;
    desk.refuse(desk.cue(&skipped, 738, play.clone()), StatusCode::CONFLICT)
        .await;
    desk.refuse(
        desk.cue(&ready, 739, json!({"action":"resume"})),
        StatusCode::CONFLICT,
    )
    .await;
    desk.refuse(
        desk.cue(&ready, 740, json!({"action":"play_from","index":2})),
        StatusCode::CONFLICT,
    )
    .await;
    let start = desk.cue(&ready, 741, play);
    desk.send(&start).await;
    let active = desk.wait(2, "playing", Some(1), 120).await;
    assert_eq!(active["gesture_cue"]["segment"], 2);
    assert_eq!(
        active["gesture_cue"]["mark"],
        json!({"at_ms":70,"action":"greet"})
    );
    assert_eq!(active["gesture_cue"]["outcome"], "started");
    let duration = active["programme"]["progress"]["total_ms"]
        .as_u64()
        .unwrap();
    assert!(duration > 1000);
    let completed = desk.wait(2, "completed", None, 0).await;
    assert_eq!(completed["gesture"]["last"]["phase"], "completed");
    assert!(completed["gesture"]["last"]["rendered_48k"].is_u64());
    assert_eq!(completed["gesture_cue"], active["gesture_cue"]);
    eprintln!(
        "Script team evidence {}",
        json!({
            "opening":first["gesture_cue"], "first_segment":skipped["gesture_cue"],
            "replacement":completed["gesture_cue"], "replacement_action":completed["gesture"]["last"],
            "opening_not_replayed":true,"frozen":true
        })
    );
    desk.refuse(
        desk.cue(&completed, 742, json!({"action":"resume"})),
        StatusCode::CONFLICT,
    )
    .await;
    // A retry for an old generation can return its existing receipt, but
    // it cannot inject a new instruction into the replacement.
    let retry = ok(c, url, desk.token, pause).await;
    assert_eq!(retry["generation"], 2);
    assert_eq!(retry["programme"]["progress"]["state"], "completed");
    assert_eq!(retry["requests"].as_array().unwrap().len(), 2);
    dispatch::stop(c, url, &f, id, &mut next).await;

    let boundary = switched["sample_48k"].as_u64().unwrap() as usize;
    let mut lanes = vec![];
    for i in 0..2 {
        let before = audio(tools, &dir.join(format!("initial-{i}.flv")));
        assert!(before.iter().any(|s| s.unsigned_abs() > 1000));
        let after = audio(tools, &dir.join(format!("replacement-{i}.flv")));
        let first_sound = after.iter().position(|s| s.unsigned_abs() > 200).unwrap();
        assert!(
            first_sound > boundary + 48000,
            "early speech {first_sound} vs {boundary}"
        );
        assert!(
            after[..boundary + 48000]
                .iter()
                .all(|s| s.unsigned_abs() <= 3)
        );
        let last = after.iter().rposition(|s| s.unsigned_abs() > 200).unwrap();
        let spoken = (last - first_sound) / 48;
        assert!(spoken > 650 && spoken < duration as usize + 100);
        lanes.push(json!({"first_sound_ms":first_sound/48,"speech_span_ms":spoken,"primary_at_ms":boundary/48}));
    }
    assert_eq!(lanes[0], lanes[1]);
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let connection = tokio::spawn(conn);
    let n: i64 = db
        .query_one(
            "SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND kind='programme'
          AND state='accepted' AND payload IS NULL",
            &[&id.as_i64().unwrap()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 4);
    assert_eq!(dispatch::claims(&db, id).await, 0);
    drop(db);
    connection.await.unwrap().unwrap();
    let full_screen = native_replacement(c, url, &mut f, &dir, tools, &servers).await;
    let result = json!({"version":env!("CARGO_PKG_VERSION"),"full_screen":full_screen,"generations":2,"accepted":n,"pause_acknowledged":ack>0,
        "pause_position_ms":at,"pause_stable_ms":1150,"resume_position_ms":resumed["programme"]["progress"]["position_ms"],
        "opening_removed":true,"next_segment":1,"frozen_entries":2,"replacement_index":1,"completed":true,
        "ordinary_resume_refused_on_takeover":true,"stale_revision_rejected":true,"stale_generation_rejected":true,
        "standby_refused":true,"stale_scene_rejected":true,"invalid_index_rejected":true,"viewer_denied":true,"outsider_denied":true,
        "retry_after_transfer_safe":true,"duration_ms":duration,"lanes":lanes});
    eprintln!("Programme evidence {result}");
}
