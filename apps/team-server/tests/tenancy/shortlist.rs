//! Drive real HTTP operators on both sides of an upgrade and restart.
//! No public platform or model credentials are required.
use super::*;

pub(super) struct Collector<'a> {
    pub(super) exe: &'a OsStr,
    pub(super) dsn: &'a str,
    pub(super) team: i64,
    pub(super) show: i64,
}
impl Collector<'_> {
    pub(super) fn page(&self, phase: &str) {
        run(Command::new(self.exe)
            .args(["shortlist_collector_page", "--ignored", "--nocapture"])
            .env("ORANGE_DATABASE_URL", self.dsn)
            .env("ORANGE_CHAT_TEAM", self.team.to_string())
            .env("ORANGE_CHAT_SHOW", self.show.to_string())
            .env("ORANGE_CHAT_PHASE", phase));
    }
}

fn order(console: &Value) -> Value {
    console["audience"]["shortlist"].clone()
}
fn decision(id: i64, change: &str, expected: &Value) -> Value {
    json!({"kind":"shortlist","comment":id,"change":change,"expected":expected})
}
fn ids(s: &Value) -> Vec<i64> {
    s["audience"]["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect()
}

pub(super) async fn verify(dsn: &str) {
    let helper = std::env::var_os("ORANGE_TEST_SHORTLIST_COLLECTOR").unwrap();
    let previous = std::env::var_os("ORANGE_TEST_OLD_TEAM_SERVER");
    let starter = || previous.as_ref().map(Command::new).unwrap_or_else(server);
    let a = bootstrap(dsn, "Audience studio", starter());
    let owner = a["token"].as_str().unwrap();
    let c = Client::builder().no_proxy().build().unwrap();
    let (old, api) = start_with(dsn, starter());
    let workspace = ok(&c, &api, owner, json!({"operation":"workspace"})).await;
    let team = workspace["id"].as_i64().unwrap();
    let room = ok(
        &c,
        &api,
        owner,
        json!({"operation":"create_room","request_id":format!("{:032x}",881),
        "draft":{"title":"Questions","opening":"","rundown":{}}}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    drop(old);
    let (db, conn) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let job = tokio::spawn(conn);
    let prior: i32 = db
        .query_one("SELECT max(version) FROM os_schema", &[])
        .await
        .unwrap()
        .get(0);
    if previous.is_some() {
        assert!((20..=orange_program::team::DATABASE_SCHEMA as i32).contains(&prior));
    } else {
        assert_eq!(prior as usize, orange_program::team::DATABASE_SCHEMA);
    }
    let show:i64=db.query_one("WITH route AS (
        INSERT INTO os_routes(team,room,name,fingerprint,targets,seen_at)
        SELECT team,id,'fixture','questions',ARRAY['private-route'],0 FROM os_rooms WHERE id=$1 RETURNING id),
        t AS (SELECT floor(extract(epoch FROM clock_timestamp()))::bigint AS n)
        INSERT INTO os_schedules(team,room,route,creator,request_id,requested_start,starts,ends,revision,draft,state,attempts,heartbeat)
        SELECT r.team,r.id,route.id,r.created_by,'shortlist',n-30,n-30,n+900,1,'{}','sending',3,n
        FROM os_rooms r CROSS JOIN route CROSS JOIN t WHERE r.id=$1 RETURNING id",&[&room]).await.unwrap().get(0);
    db.execute(
        "INSERT INTO os_show_rates VALUES ($1,3600,1800,17,10,2)",
        &[&show],
    )
    .await
    .unwrap();
    db.execute("INSERT INTO os_playout_runs(schedule,generation,runner,began) SELECT id,attempts,'fixture',starts FROM os_schedules WHERE id=$1",&[&show]).await.unwrap();
    db.execute("INSERT INTO os_chat_sources(schedule,video,state,received) VALUES($1,'fixture_123','live',1)",&[&show]).await.unwrap();
    let legacy:i64=db.query_one("INSERT INTO os_chat_messages(schedule,external_hash,posted,state,author,body) VALUES($1,'legacy',clock_timestamp(),'pending','private-reader','private-legacy') RETURNING id",&[&show]).await.unwrap().get(0);
    // An older installation could have a finished manual receipt after
    // the provider queue was already purged. Never invent a file time.
    if prior == 22 {
        db.execute(
            "INSERT INTO os_playout_runs(schedule,generation,runner,began,ended)
            SELECT id,2,'prior',starts-60,starts FROM os_schedules WHERE id=$1",
            &[&show],
        )
        .await
        .unwrap();
        db.execute("INSERT INTO os_live_cues(schedule,generation,creator,request_id,hash,kind,state,reply_draft,reply_author,reply_finished)
            SELECT id,2,creator,'old-reply','fixture','comment_reply','accepted',501,creator,true FROM os_schedules WHERE id=$1",&[&show]).await.unwrap();
    }
    let foreign = admin(dsn, "Separate studio");
    let other = foreign["token"].as_str().unwrap();
    let (service, url) = start(dsn);
    let version: i32 = db
        .query_one("SELECT max(version) FROM os_schema", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(version as usize, orange_program::team::DATABASE_SCHEMA);
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let producer = ok(&c, &url, owner, invite("producer", "operator")).await;
    let op = producer["token"].as_str().unwrap();
    let viewer = ok(&c, &url, owner, invite("read", "viewer")).await;
    let view = viewer["token"].as_str().unwrap();
    let console = || json!({"operation":"console","id":show});
    let act = |decision: Value| json!({"operation":"audience","show":show,"generation":3,"decision":decision});
    let initial = ok(&c, &url, op, console()).await;
    assert_eq!(order(&initial), json!({"revision":0,"ids":[]}));
    assert_eq!(ids(&initial), [legacy]);
    let collector = Collector {
        exe: &helper,
        dsn,
        team,
        show,
    };
    assert_eq!(
        initial["audience"]["topics"],
        json!({"pending":[],"shortlisted":[]})
    );
    collector.page("topics");
    let state = ok(&c, &url, op, console()).await;
    let [_, a, b, d, e]: [i64; 5] = ids(&state).try_into().unwrap();
    let index = &state["audience"]["topics"];
    assert_eq!(
        index,
        &json!({"pending":[{"accounts":3,"ids":[a,b,d,e]}],"shortlisted":[]})
    );
    assert!(!state.to_string().contains("author_hash"));
    assert_eq!(
        call(&c, &url, other, console()).await.0,
        StatusCode::NOT_FOUND
    );
    let pin = act(decision(a, "add", &order(&state)));
    assert_eq!(
        call(&c, &url, view, pin.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&c, &url, other, pin.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let mut stale = pin.clone();
    stale["generation"] = 2.into();
    assert_eq!(call(&c, &url, owner, stale).await.0, StatusCode::CONFLICT);
    let state = ok(&c, &url, op, pin.clone()).await;
    assert_eq!(call(&c, &url, op, pin).await.0, StatusCode::CONFLICT);
    let first = act(decision(b, "add", &order(&state)));
    let second = act(decision(d, "add", &order(&state)));
    let (l, r) = tokio::join!(call(&c, &url, owner, first), call(&c, &url, op, second));
    let (winner, missing) = if l.0 == StatusCode::OK {
        assert_eq!(r.0, StatusCode::CONFLICT);
        (b, d)
    } else {
        assert_eq!((l.0, r.0), (StatusCode::CONFLICT, StatusCode::OK));
        (d, b)
    };
    let state = ok(&c, &url, op, console()).await;
    assert_eq!(order(&state)["ids"], json!([a, winner]));
    let state = ok(&c, &url, op, act(decision(missing, "add", &order(&state)))).await;
    let state = ok(
        &c,
        &url,
        owner,
        act(decision(missing, "first", &order(&state))),
    )
    .await;
    assert_eq!(order(&state)["ids"], json!([missing, a, winner]));
    let state = ok(&c, &url, owner, act(decision(a, "later", &order(&state)))).await;
    let state = ok(&c, &url, owner, act(decision(a, "earlier", &order(&state)))).await;
    let state = ok(&c, &url, op, act(decision(e, "add", &order(&state)))).await;
    let state = ok(&c, &url, op, act(decision(e, "remove", &order(&state)))).await;
    assert_eq!(state["requests"], json!([]));
    assert_eq!(state["remaining_calls"], initial["remaining_calls"]);
    drop(service);
    let (_current, url) = start(dsn);
    let restored = ok(&c, &url, owner, console()).await;
    assert_eq!(order(&restored), order(&state));
    assert_eq!(restored["audience"]["topics"], state["audience"]["topics"]);
    assert_eq!(
        restored["audience"]["topics"]["shortlisted"],
        json!([{"accounts":3,"ids":[missing,a,winner]}])
    );
    collector.page("traffic");
    let full = ok(&c, &url, op, console()).await;
    assert_eq!(ids(&full).len(), 80);
    assert_eq!(&ids(&full)[..3], &[missing, a, winner]);
    assert!(!ids(&full).contains(&legacy) && !ids(&full).contains(&e));
    assert_eq!(full["audience"]["received"], 125);
    assert_eq!(
        full["audience"]["topics"]["pending"],
        json!([{"accounts":3,"ids":[missing,a,winner]}])
    );
    let next = ids(&full)[3];
    let before_deletion = act(decision(next, "add", &order(&full)));
    collector.page("withdraw");
    assert_eq!(
        call(&c, &url, op, before_deletion).await.0,
        StatusCode::CONFLICT
    );
    let clean = ok(&c, &url, op, console()).await;
    assert_eq!(order(&clean)["ids"], json!([d]));
    assert!(!ids(&clean).contains(&a) && !ids(&clean).contains(&b));
    assert_eq!(
        clean["audience"]["topics"],
        json!({"pending":[],"shortlisted":[]})
    );
    eprintln!(
        "Team topic evidence {}",
        json!({"accounts":3,"messages":4,"retained_after_flood":3,"after_withdrawal":0,"restart":true,"tenant_blocked":true})
    );
    db.execute("UPDATE os_schedules SET heartbeat=floor(extract(epoch FROM clock_timestamp())) WHERE id=$1",&[&show]).await.unwrap();
    let answer = act(json!({"kind":"answer","comment":d,"model":"local"}));
    let chosen = ok(&c, &url, op, answer.clone()).await;
    assert_eq!(order(&chosen)["ids"], json!([]));
    assert_eq!(chosen["requests"].as_array().unwrap().len(), 1);
    assert_eq!(
        chosen["requests"],
        ok(&c, &url, owner, answer).await["requests"]
    );
    collector.page("selected");
    let cancelled = ok(&c, &url, op, console()).await;
    assert_eq!(cancelled["requests"][0]["state"], "cancelled");
    let mut current = cancelled;
    let retained = ids(&current);
    for &id in &retained[..20] {
        current = ok(&c, &url, owner, act(decision(id, "add", &order(&current)))).await;
    }
    assert_eq!(
        call(
            &c,
            &url,
            op,
            act(decision(retained[20], "add", &order(&current)))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let current = ok(
        &c,
        &url,
        op,
        act(json!({"kind":"dismiss","comment":retained[0]})),
    )
    .await;
    assert_eq!(order(&current)["ids"].as_array().unwrap().len(), 19);
    db.execute(
        "UPDATE os_chat_messages SET posted=clock_timestamp()-interval '11 minutes' WHERE id=$1",
        &[&retained[1]],
    )
    .await
    .unwrap();
    collector.page("maintain");
    let current = ok(&c, &url, op, console()).await;
    assert_eq!(order(&current)["ids"].as_array().unwrap().len(), 18);
    db.execute("UPDATE os_schedules SET heartbeat=floor(extract(epoch FROM clock_timestamp())) WHERE id=$1",&[&show]).await.unwrap();
    let late = *ids(&current).last().unwrap();
    let queued = ok(
        &c,
        &url,
        op,
        act(json!({"kind":"answer","comment":late,"model":"synthetic"})),
    )
    .await;
    assert_eq!(queued["requests"][0]["state"], "queued");
    collector.page("pending_review");
    let pending = ok(&c, &url, owner, console()).await;
    assert_eq!(pending["turn"], 59);
    let approval = json!({"operation":"live_cue","id":show,"generation":3,"request_id":format!("{:032x}",809),"cue":{"kind":"review","turn":59,"text":"private-approved"}});
    let approved = ok(&c, &url, owner, approval).await;
    assert_eq!(approved["requests"][0]["state"], "queued");
    collector.page("withdraw_latest");
    collector.page("claim_review");
    let current = ok(&c, &url, owner, console()).await;
    assert_eq!(current["requests"][0]["state"], "cancelled");
    assert!(current["draft"].is_null());
    let redacted:i64=db.query_one("SELECT count(*) FROM os_chat_messages WHERE schedule=$1 AND state!='pending' AND (author IS NOT NULL OR body IS NOT NULL OR shortlist_rank IS NOT NULL)",&[&show]).await.unwrap().get(0);
    assert_eq!(redacted, 0);
    let audit=db.query("SELECT detail FROM os_events WHERE team=$1 AND subject=$2 AND action='comment_shortlist'",&[&team,&show]).await.unwrap();
    assert_eq!(audit.len(), 28);
    for r in &audit {
        let s: &str = r.get(0);
        assert!(!s.contains("private") && !s.contains("fixture"));
    }
    // With no running worker the older control snapshot cannot start a
    // manual review. A synthetic capability lets us test the queue before
    // dispatch without racing a real playout supervisor.
    let question = retained[2];
    let write = act(json!({"kind":"draft_reply","comment":question,"text":"private-answer"}));
    assert!(current["audience"]["replies"].is_null());
    assert_eq!(
        call(&c, &url, op, write.clone()).await.0,
        StatusCode::CONFLICT
    );
    db.execute("UPDATE os_schedules SET heartbeat=floor(extract(epoch FROM clock_timestamp())) WHERE id=$1",&[&show]).await.unwrap();
    let status = |state: &str, revision: i64| {
        json!({"team_replies":true,"state":state,"scene_control":{
        "revision":revision,"backup":false,"pending":false,"custom_backup":false,"sample_48k":0,"elapsed_ms":0,"receipt":null}}).to_string()
    };
    db.execute(
        "INSERT INTO os_control_status(schedule,generation,value) VALUES($1,3,$2::text::jsonb) ON CONFLICT(schedule) DO UPDATE SET value=excluded.value",
        &[&show, &status("speaking", 2)],
    )
    .await
    .unwrap();
    let draft = ok(&c, &url, op, write.clone()).await;
    assert_eq!(draft["audience"]["replies"]["can_approve"], false);
    let approve = |s: &Value| {
        act(json!({"kind":"review_reply","comment":question,
        "draft":s["audience"]["replies"]["draft"]["id"],"approve":true}))
    };
    assert_eq!(
        call(&c, &url, owner, approve(&draft)).await.0,
        StatusCode::CONFLICT
    );
    db.execute(
        "UPDATE os_control_status SET value=$2::text::jsonb WHERE schedule=$1",
        &[&show, &status("idle", 3)],
    )
    .await
    .unwrap();
    assert_eq!(
        call(&c, &url, owner, approve(&draft)).await.0,
        StatusCode::CONFLICT
    );
    let revised = ok(&c, &url, op, write).await;
    let waiting = ok(&c, &url, owner, approve(&revised)).await;
    assert_eq!(waiting["requests"][0]["kind"], "comment_reply");
    assert_eq!(waiting["requests"][0]["state"], "queued");
    assert!(waiting["audience"]["replies"]["draft"].is_null());
    assert_eq!(waiting["remaining_calls"], current["remaining_calls"]);
    let closed = ok(&c, &url, owner, act(json!({"kind":"forget"}))).await;
    assert_eq!(closed["requests"][0]["state"], "cancelled");
    let left: i64 = db
        .query_one(
            "SELECT count(*) FROM os_live_cues WHERE schedule=$1 AND payload IS NOT NULL",
            &[&show],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 0);
    assert!(closed["audience"].is_null());
    let remaining: i64 = db
        .query_one(
            "SELECT count(*) FROM os_chat_messages WHERE schedule=$1",
            &[&show],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(remaining, 0);
    let history = |generation: i32, before: Option<i64>| json!({"operation":"answer_history","id":show,"generation":generation,"before":before});
    assert_eq!(
        call(&c, &url, other, history(3, None)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&c, &url, owner, history(9, None)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&c, &url, owner, history(3, Some(-1))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    if prior == 22 {
        let old = ok(&c, &url, view, history(2, None)).await;
        assert_eq!(old["entries"].as_array().unwrap().len(), 1);
        let row = &old["entries"][0];
        assert_eq!(row["finished"], true);
        assert_eq!(row["method"], "operator");
        assert!(
            row["progress"].is_null() && row["selected_ms"].is_null() && row["comment"].is_null()
        );
    }
    let first = ok(&c, &url, view, history(3, None)).await;
    let rows = first["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|r| r["withdrawn"] == true && r["finished"] == false && r["selected_ms"].is_i64())
    );
    assert_eq!(rows[0]["dispatch"], "cancelled");
    assert_eq!(rows[1]["progress"]["stage"], "awaiting_review");
    assert!(rows[1]["reviewer"].is_null());
    assert_eq!(rows[2]["method"], "model");
    assert!(!first.to_string().contains("private"));
    let insert="INSERT INTO os_live_cues(schedule,generation,creator,request_id,hash,kind,state,answer_number,answer_selected_at)
        SELECT s.id,3,s.creator,'fixture-'||n,'fixture','ask','cancelled',1000+n,clock_timestamp()
        FROM os_schedules s CROSS JOIN generate_series($2::integer,$3::integer) n WHERE s.id=$1";
    db.execute(insert, &[&show, &1i32, &102i32]).await.unwrap();
    let mut cursor = None;
    let mut counts = vec![];
    let mut last = i64::MAX;
    loop {
        let page = ok(&c, &url, view, history(3, cursor)).await;
        let rows = page["entries"].as_array().unwrap();
        counts.push(rows.len());
        for item in rows {
            let receipt = item["receipt"].as_i64().unwrap();
            assert!(receipt < last);
            last = receipt;
        }
        if cursor.is_none() {
            db.execute(insert, &[&show, &103i32, &103i32])
                .await
                .unwrap();
        }
        if page["more"] != true {
            break;
        }
        cursor = Some(last);
        assert!(counts.len() < 4);
    }
    assert_eq!(counts, [50, 50, 5]);
    eprintln!(
        "Answer pagination evidence {}",
        json!({"prior":prior,"legacy_completion_checked":prior==22,"visible_after_forget":3,"pages":counts,"late_insert_excluded":true,"viewer_access":true,"tenant_blocked":true,"queued_review_cancelled":true,"wrong_generation_blocked":true})
    );
    eprintln!(
        "Shortlist team evidence {}",
        json!({"prior_schema":prior,"schema":version,"old_message_retained":true,"restart_order_retained":true,"no_worker_blocked":true,"busy_blocked":true,"changed_scene_blocked":true,"queued_manual_cancelled":true,
        "simultaneous_writers":2,"winners":1,"viewer_forbidden":true,"outsider_not_found":true,"generation_guard":true,"received":full["audience"]["received"],"pending_at_capacity":ids(&full).len(),
        "protected":3,"withdrawn_or_banned":2,"selected_once":true,"queued_answer_cancelled":true,"limit":20,"audit_edits":audit.len(),"expired_and_dismissed":2,"inactive_text_or_rank":redacted,"after_forget":remaining})
    );
    // Rebind the now-empty chat. A retry with an intact cursor must keep
    // the draft. A missing cursor invalidates it and all old row handles.
    collector.page("rebind");
    db.execute("UPDATE os_schedules SET heartbeat=floor(extract(epoch FROM clock_timestamp())) WHERE id=$1",&[&show]).await.unwrap();
    let fresh = ok(&c, &url, owner, console()).await;
    let old = ids(&fresh);
    assert_eq!(old.len(), 4);
    let picked = ok(&c, &url, op, act(decision(old[0], "add", &order(&fresh)))).await;
    let draft = |id: i64| act(json!({"kind":"draft_reply","comment":id,"text":"private-recheck"}));
    let before = ok(&c, &url, op, draft(old[0])).await;
    let prior_id = before["audience"]["replies"]["draft"]["id"]
        .as_i64()
        .unwrap();
    collector.page("rate_limit");
    let delayed = ok(&c, &url, owner, console()).await;
    assert_eq!(delayed["audience"]["replies"]["draft"]["id"], prior_id);
    assert_eq!(order(&delayed), order(&picked));
    collector.page("cursor_lost");
    let gap = ok(&c, &url, owner, console()).await;
    assert!(ids(&gap).is_empty());
    assert_eq!(order(&gap)["ids"], json!([]));
    assert!(gap["audience"]["replies"]["draft"].is_null());
    let clear:i64=db.query_one("SELECT count(*) FROM os_chat_messages WHERE schedule=$1 AND state='recheck' AND author IS NULL AND body IS NULL AND shortlist_rank IS NULL",&[&show]).await.unwrap().get(0);
    assert_eq!(clear, 4);
    collector.page("replacement");
    let page = ok(&c, &url, owner, console()).await;
    let new = ids(&page);
    assert_eq!(new.len(), 2);
    assert!(new.iter().all(|id| !old.contains(id)));
    assert_eq!(page["audience"]["received"], 5);
    assert_eq!(page["audience"]["gaps"], 1);
    assert_eq!(order(&page)["ids"], json!([]));
    let old_review =
        act(json!({"kind":"review_reply","comment":old[0],"draft":prior_id,"approve":true}));
    assert!(!call(&c, &url, owner, old_review).await.0.is_success());
    collector.page("late_replay");
    assert_eq!(ids(&ok(&c, &url, owner, console()).await), new);
    let new_draft = ok(&c, &url, op, draft(new[0])).await;
    let reviewed = act(json!({"kind":"review_reply","comment":new[0],
        "draft":new_draft["audience"]["replies"]["draft"]["id"],"approve":true}));
    let queued = ok(&c, &url, owner, reviewed).await;
    assert_eq!(queued["requests"][0]["state"], "queued");
    collector.page("cursor_lost");
    let stopped = ok(&c, &url, owner, console()).await;
    assert_eq!(stopped["requests"][0]["state"], "cancelled");
    let withdrawn:bool=db.query_one("SELECT answer_withdrawn AND payload IS NULL FROM os_live_cues WHERE schedule=$1 AND answer_number=$2",&[&show,&new[0]]).await.unwrap().get(0);
    assert!(withdrawn);
    ok(&c, &url, owner, act(json!({"kind":"forget"}))).await;
    eprintln!(
        "Cursor recovery evidence {}",
        json!({"intact_retry_kept_draft":true,"prior_rows":clear,
        "old_review_denied":true,"verified":1,"new":1,"old_ids_rejected":true,"late_replay_blocked":true,
        "queue_cancelled":true,"withdrawn":withdrawn,"raw_during_gap":0})
    );
    drop(db);
    job.await.unwrap().unwrap();
}
