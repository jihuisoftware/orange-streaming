//! Exercise the actual HTTP service, supervisor, voice worker and dual
//! encoders. The comment provider alone is synthetic.
use super::super::shortlist::Collector;
use super::*;

const LINE: &str = "欢迎来到宠物街。小橘猫正在花园里晒太阳。";

pub(super) fn check(tools: &Path, file: &Path) -> Value {
    let pcm = scenes::decode(
        tools,
        file,
        &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
    );
    let data = pcm.as_chunks::<2>().0;
    let peak = |samples: &[[u8; 2]]| {
        samples
            .iter()
            .map(|s| i16::from_le_bytes(*s).unsigned_abs())
            .max()
            .unwrap()
    };
    let early = peak(&data[..48000]);
    let audible = peak(data);
    assert!(early < 120 && audible > 800, "{early}, {audible}");
    let first = data
        .iter()
        .position(|b| i16::from_le_bytes(*b).unsigned_abs() > 800)
        .unwrap();
    let video = scenes::decode(
        tools,
        file,
        &[
            "-an",
            "-vf",
            "scale=96:54",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    let frames = video.as_chunks::<5184>().0;
    assert!(frames.len() > 60);
    assert!(frames.iter().all(|v| v.iter().any(|x| *x > 55)));
    json!({"early_peak":early,"peak":audible,"first_speech":first,"samples":data.len(),"frames":frames.len()})
}
pub(crate) async fn verify(dsn: &str, root: &Path) {
    let tools = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLY_TOOLS").unwrap());
    let helper = std::env::var_os("ORANGE_TEST_SHORTLIST_COLLECTOR").unwrap();
    let dir = root.join("replies");
    std::fs::create_dir(&dir).unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let c = &client;
    let outsider = admin(dsn, "Unrelated");
    let (_service, url) = start(dsn);
    let url = &url;
    let leases = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = leases
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(leases);
    let mut sinks = receivers(&tools, &dir, &servers, "reply");
    let f = fixture(dsn, c, url, &dir, 71, &servers).await;
    let owner = &f.token;
    billing::pricing(c,url,&f,json!({"budget_fen":1000,"deny_over_budget":true,"programme_fen_hour":10,"output_fen_hour":5,"model_fen_call":17,"calls_per_show":0})).await;
    ok(
        c,
        url,
        owner,
        json!({"operation":"update_room","id":f.room,"change":{"revision":1,
        "draft":{"title":"Silent until review","opening":"","rundown":{}}}}),
    )
    .await;
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let producer = ok(c, url, owner, invite("writer", "operator")).await;
    let writer = producer["token"].as_str().unwrap();
    let revoked = ok(c, url, owner, invite("temporary", "operator")).await;
    let viewer = ok(c, url, owner, invite("viewer", "viewer")).await;
    let mut book = booking(&f, 0, 100, 711);
    book["booking"]["revision"] = 2.into();
    let id = ok(c, url, owner, book).await["id"].clone();
    let show = id.as_i64().unwrap();
    wait_state(c, url, &f, &id, "sending").await;
    let live = wait_outputs(c, url, &f, &id, None).await;
    assert_eq!(live["remaining_calls"], 0);
    let (db, connection) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let job = tokio::spawn(connection);
    db.execute(
        "INSERT INTO os_chat_sources(schedule,video,state) VALUES($1,'fixture_123','live')",
        &[&show],
    )
    .await
    .unwrap();
    let collector = Collector {
        exe: &helper,
        dsn,
        team: f.team,
        show,
    };
    collector.page("initial");
    let console = || json!({"operation":"console","id":id});
    let act = |decision: Value| json!({"operation":"audience","show":id,"generation":1,"decision":decision});
    let propose = |comment: i64, replaces: Option<i64>, text: &str| {
        act(json!({"kind":"draft_reply","comment":comment,"replaces":replaces,"text":text}))
    };
    let review = |comment: i64, draft: i64, approve: bool| {
        act(json!({"kind":"review_reply","comment":comment,"draft":draft,"approve":approve}))
    };
    let draft = |s: &Value| {
        s["audience"]["replies"]["draft"]["id"]
            .as_i64()
            .expect("missing draft")
    };
    let state = ok(c, url, writer, console()).await;
    assert!(state["audience"]["replies"].is_object(), "{state}");
    let ids: Vec<_> = state["audience"]["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    let [a, _b, q, d]: [i64; 4] = ids.try_into().unwrap();
    assert_eq!(
        call(
            c,
            url,
            viewer["token"].as_str().unwrap(),
            propose(q, None, LINE)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            c,
            url,
            outsider["token"].as_str().unwrap(),
            propose(q, None, LINE)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, writer, propose(q, None, " ")).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let gone = draft(&ok(c, url, writer, propose(a, None, "private-withdrawn")).await);
    collector.page("withdraw");
    assert_eq!(
        call(c, url, owner, review(a, gone, true)).await.0,
        StatusCode::CONFLICT
    );
    let demoted = draft(
        &ok(
            c,
            url,
            revoked["token"].as_str().unwrap(),
            propose(d, None, "private-demoted"),
        )
        .await,
    );
    ok(c,url,owner,json!({"operation":"change_member","id":revoked["id"],"change":{"role":"viewer","active":true}})).await;
    assert_eq!(
        call(c, url, owner, review(d, demoted, true)).await.0,
        StatusCode::CONFLICT
    );
    ok(c,url,owner,json!({"operation":"change_member","id":revoked["id"],"change":{"role":"operator","active":true}})).await;
    assert_eq!(
        call(c, url, owner, review(d, demoted, true)).await.0,
        StatusCode::CONFLICT
    );
    let old = draft(&ok(c, url, writer, propose(d, None, "private-expired")).await);
    db.execute(
        "UPDATE os_chat_reply_drafts SET expires=clock_timestamp()-interval '1 second' WHERE id=$1",
        &[&old],
    )
    .await
    .unwrap();
    assert_eq!(
        call(c, url, owner, review(d, old, true)).await.0,
        StatusCode::CONFLICT
    );
    let denied = draft(&ok(c, url, writer, propose(d, None, "private-rejected")).await);
    let state = ok(c, url, owner, review(d, denied, false)).await;
    assert!(state["audience"]["replies"]["draft"].is_null());
    assert_eq!(
        call(c, url, writer, review(d, denied, true)).await.0,
        StatusCode::CONFLICT
    );
    let original = draft(&ok(c, url, writer, propose(q, None, "private-edited")).await);
    assert_eq!(
        call(
            c,
            url,
            owner,
            act(json!({"kind":"answer","comment":q,"model":"no-model"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let ready = ok(c, url, writer, propose(q, Some(original), LINE)).await;
    let current = draft(&ready);
    assert_ne!(original, current);
    assert_eq!(
        call(c, url, owner, review(q, original, true)).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, owner, review(d, current, true)).await.0,
        StatusCode::CONFLICT
    );
    let mut stale = review(q, current, true);
    stale["generation"] = 2.into();
    assert_eq!(call(c, url, owner, stale).await.0, StatusCode::CONFLICT);
    let other = ok(c, url, owner, console()).await;
    assert_eq!(draft(&other), current);
    assert_eq!(other["audience"]["replies"]["draft"]["text"], LINE);
    assert!(other["requests"].as_array().unwrap().is_empty());
    sleep(Duration::from_millis(1350)).await;
    let approve = review(q, current, true);
    let (left, right) = tokio::join!(
        ok(c, url, owner, approve.clone()),
        ok(c, url, owner, approve.clone())
    );
    assert_eq!(left["requests"][0]["id"], right["requests"][0]["id"]);
    let until = Instant::now() + Duration::from_secs(30);
    let done = loop {
        let s = ok(c, url, owner, console()).await;
        let r = &s["audience"]["selected"][0];
        if r["operator_reply"]["finished"] == true {
            break s;
        }
        assert!(
            Instant::now() < until
                && !matches!(
                    r["state"].as_str(),
                    Some("expired" | "rejected" | "cancelled" | "revoked")
                ),
            "{r} voice {}",
            s["state"]
        );
        sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(done["requests"].as_array().unwrap().len(), 1);
    assert_eq!(done["requests"][0]["kind"], "comment_reply");
    assert_eq!(done["requests"][0]["state"], "accepted");
    assert_eq!(done["remaining_calls"], 0);
    let outcome = &done["audience"]["selected"][0]["operator_reply"];
    assert_eq!(outcome["author"], producer["id"]);
    assert_ne!(outcome["reviewer"], producer["id"]);
    assert_eq!(outcome["draft"], current);
    for before in live["delivery"].as_array().unwrap() {
        assert!(
            done["delivery"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["destination"] == before["destination"]
                    && r["connection"] == before["connection"]
                    && r["state"] == "sending")
        );
    }
    ok(c, url, owner, json!({"operation":"stop_booking","id":id})).await;
    wait_state(c, url, &f, &id, "ended").await;
    for sink in &mut sinks {
        let until = Instant::now() + Duration::from_secs(10);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until);
            sleep(Duration::from_millis(70)).await;
        }
    }
    let row = db
        .query_one(
            "SELECT (SELECT count(*) FROM os_chat_reply_drafts WHERE schedule=$1),
        (SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND payload IS NOT NULL),
        (SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND kind='ask'),
        (SELECT sum(model_calls)::bigint FROM os_usage_generations WHERE schedule=$1)",
            &[&show],
        )
        .await
        .unwrap();
    for i in 0..4 {
        assert_eq!(row.get::<_, i64>(i), 0, "check {i}");
    }
    let audit=db.query("SELECT action,detail FROM os_events WHERE team=$1 AND subject=$2 AND action LIKE 'reply_%'",&[&f.team,&show]).await.unwrap();
    for r in &audit {
        let detail: &str = r.get(1);
        assert!(!detail.contains("private") && !detail.contains(LINE));
    }
    for key in ["reply_finished", "reply_approved", "reply_rejected"] {
        assert_eq!(
            audit.iter().filter(|r| r.get::<_, &str>(0) == key).count(),
            1
        );
    }
    collector.page("maintain");
    let page = ok(
        c,
        url,
        viewer["token"].as_str().unwrap(),
        json!({"operation":"answer_history","id":show,"generation":1}),
    )
    .await;
    let archived = &page["entries"][0];
    assert_eq!(page["entries"].as_array().unwrap().len(), 1);
    assert_eq!(archived["receipt"], done["requests"][0]["id"]);
    assert_eq!(archived["method"], "operator");
    assert_eq!(archived["comment"], q);
    assert_eq!(archived["draft"], current);
    assert_eq!(archived["selector"], producer["id"]);
    assert_eq!(archived["reviewer"], outcome["reviewer"]);
    assert_eq!(archived["finished"], true);
    assert_eq!(archived["approved"], true);
    assert_eq!(archived["progress"]["stage"], "finished");
    assert!(archived["progress"]["onset_48k"].is_u64());
    assert!(
        archived["progress"]["samples"]
            .as_u64()
            .is_some_and(|n| n > 10000)
    );
    assert!(!page.to_string().contains(LINE) && !page.to_string().contains("private"));
    let outputs = [0, 1].map(|i| check(&tools, &dir.join(format!("reply-{i}.flv"))));
    eprintln!(
        "Operator archive evidence {}",
        json!({"post_cleanup":true,"progress":archived["progress"],"viewer_read":true,"redacted":true})
    );
    eprintln!(
        "Team reply evidence {}",
        json!({"outputs":outputs,"connections_kept":true,"distinct_operators":true,"replaced":true,"withdrawn_blocked":true,"expired_blocked":true,"revoked_blocked":true,"stale_review_blocked":true,"concurrent_approvals":2,"accepted":1,"model_limit":0,"model_calls":0,"pending_drafts":0,"retained_payloads":0,"audit_rows":audit.len(),"finished":true})
    );
    drop(db);
    job.await.unwrap().unwrap();
}
