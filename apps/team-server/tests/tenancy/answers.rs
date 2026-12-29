//! Generate two real local model drafts for synthetic chat comments. Only
//! the fixed, reviewed line may reach the two loopback receivers.
use super::super::shortlist::Collector;
use super::*;

struct Desk<'a> {
    c: &'a Client,
    url: &'a str,
    token: &'a str,
    show: i64,
}
impl Desk<'_> {
    async fn read(&self) -> Value {
        ok(
            self.c,
            self.url,
            self.token,
            json!({"operation":"console","id":self.show}),
        )
        .await
    }
    async fn stage(&self, name: &str, receipt: i64) -> Value {
        let limit = Instant::now() + Duration::from_secs(164);
        loop {
            let v = self.read().await;
            if v["state"] == name
                && v["requests"][0]["id"] == receipt
                && v["requests"][0]["state"] == "accepted"
            {
                return v;
            }
            assert!(
                !matches!(v["state"].as_str(), Some("expired" | "failed"))
                    && !matches!(
                        v["requests"][0]["state"].as_str(),
                        Some("expired" | "rejected" | "revoked")
                    )
                    && Instant::now() < limit,
                "expected {name} voice {} command {}",
                v["state"],
                v["requests"][0]["state"]
            );
            sleep(Duration::from_millis(220)).await;
        }
    }
}

pub(crate) async fn verify(dsn: &str, root: &Path) {
    let tools = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLY_TOOLS").unwrap());
    let helper = std::env::var_os("ORANGE_TEST_SHORTLIST_COLLECTOR").unwrap();
    let model = std::env::var("ORANGE_TEST_ANSWER_MODEL").unwrap();
    let dir = root.join("model-answers");
    std::fs::create_dir(&dir).unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let c = &client;
    let foreign = admin(dsn, "Second team");
    let (_service, url) = start(dsn);
    let url = &url;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks = receivers(&tools, &dir, &servers, "model");
    let f = fixture(dsn, c, url, &dir, 71, &servers).await;
    let owner = &f.token;
    billing::pricing(c,url,&f,json!({"budget_fen":1000,"deny_over_budget":true,"programme_fen_hour":10,"output_fen_hour":5,"model_fen_call":17,"calls_per_show":2})).await;
    ok(c,url,owner,json!({"operation":"update_room","id":f.room,"change":{"revision":1,
        "draft":{"title":"Studio","opening":"","rundown":{"insert_wait_secs":165,"review_answers":false}}}})).await;
    let operator = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"select","role":"operator"}}),
    )
    .await;
    let writer = operator["token"].as_str().unwrap();
    let mut book = booking(&f, 0, 360, 712);
    book["booking"]["revision"] = 2.into();
    let id = ok(c, url, owner, book).await["id"].clone();
    let show = id.as_i64().unwrap();
    wait_state(c, url, &f, &id, "sending").await;
    let live = wait_outputs(c, url, &f, &id, None).await;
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
    collector.page("questions");
    let desk = Desk {
        c,
        url,
        token: owner,
        show,
    };
    let first = desk.read().await;
    let select = |i: usize| json!({"operation":"audience","show":show,"generation":1,"decision":{"kind":"answer","comment":first["audience"]["pending"][i]["id"],"model":model}});
    let review = |turn: u64, n: u64, text: Option<&str>| json!({"operation":"live_cue","id":show,"generation":1,"request_id":format!("{n:032x}"),"cue":{"kind":"review","turn":turn,"text":text}});
    let receipt = |v: Value| v["requests"][0]["id"].as_i64().unwrap();
    let approved_line = "欢迎来到宠物街，一起看看小橘猫吧。";
    let mut turns = vec![];
    for i in 0..2 {
        let ask = receipt(ok(c, url, writer, select(i)).await);
        let stage = desk.stage("awaiting_review", ask).await;
        let turn = stage["turn"].as_u64().unwrap();
        turns.push(turn);
        assert!(
            stage["draft"]
                .as_str()
                .is_some_and(|v| !v.trim().is_empty())
        );
        if i == 0 {
            sleep(Duration::from_millis(1250)).await;
            let cue = receipt(ok(c, url, owner, review(turn, 921, Some(approved_line))).await);
            desk.stage("finished", cue).await;
        } else {
            collector.page("remove_one");
            let withdrawn = desk.read().await;
            assert!(withdrawn["draft"].is_null());
            assert_eq!(
                call(c, url, owner, review(turn, 922, Some("private-stale")))
                    .await
                    .0,
                StatusCode::CONFLICT
            );
            // The collector alone must release a pending model review.
            // There is no desktop discard or general interrupt in this path.
            let limit = Instant::now() + Duration::from_secs(8);
            loop {
                let s = desk.read().await;
                let stop = &s["audience"]["selected"][0]["silence"];
                if stop["receipt"] == ask {
                    assert_eq!(stop["turn"], turn);
                    assert_eq!(stop["had_audio"], false);
                    assert_eq!(s["state"], "cancelled");
                    break;
                }
                assert!(
                    Instant::now() < limit,
                    "missing automatic cancellation {:?}",
                    s["audience"]["selected"]
                );
                sleep(Duration::from_millis(100)).await;
            }
        }
    }
    let done = desk.read().await;
    assert_eq!(done["remaining_calls"], 0);
    for target in live["delivery"].as_array().unwrap() {
        assert!(
            done["delivery"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["destination"] == target["destination"]
                    && v["state"] == "sending"
                    && v["connection"] == target["connection"])
        );
    }
    ok(c, url, owner, json!({"operation":"stop_booking","id":show})).await;
    wait_state(c, url, &f, &id, "ended").await;
    for sink in &mut sinks {
        let deadline = Instant::now() + Duration::from_secs(12);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline);
            sleep(Duration::from_millis(80)).await;
        }
    }
    collector.page("maintain");
    let action = json!({"operation":"answer_history","id":show,"generation":1});
    assert_eq!(
        call(c, url, foreign["token"].as_str().unwrap(), action.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let archived = ok(c, url, owner, action).await;
    let rows = archived["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (i, r) in rows.iter().rev().enumerate() {
        assert_eq!(r["comment"], first["audience"]["pending"][i]["id"]);
        assert_eq!(r["method"], "model");
        assert_eq!(r["selector"], operator["id"]);
        if i == 0 {
            assert_ne!(r["reviewer"], operator["id"]);
            assert_eq!(r["approved"], true);
        } else {
            assert!(r["reviewer"].is_null() && r["approved"].is_null());
        }
        assert_eq!(r["withdrawn"], i == 1);
        assert_eq!(r["finished"], i == 0);
        assert_eq!(r["progress"]["turn"], turns[i]);
        assert_eq!(
            r["progress"]["stage"],
            if i == 0 { "finished" } else { "cancelled" }
        );
    }
    let raw = archived.to_string();
    assert!(!raw.contains("private") && !raw.contains("小橘猫") && !raw.contains(&model));
    let usage: i64 = db
        .query_one(
            "SELECT sum(model_calls)::bigint FROM os_usage_generations WHERE schedule=$1",
            &[&show],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(usage, 2);
    let mut outputs = vec![];
    for i in 0..2 {
        let file = dir.join(format!("model-{i}.flv"));
        let mut measures = replies::check(&tools, &file);
        let pcm = scenes::decode(
            &tools,
            &file,
            &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
        );
        let samples = pcm.as_chunks::<2>().0;
        let origin = live["delivery"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["destination"] == format!("out{i}"))
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        let at = rows[1]["progress"]["onset_48k"].as_u64().unwrap();
        let last = rows[1]["progress"]["start_48k"].as_u64().unwrap()
            + rows[1]["progress"]["samples"].as_u64().unwrap();
        let delta = (measures["first_speech"].as_u64().unwrap() + origin).abs_diff(at);
        assert!(delta < 9600, "onset delta {delta}");
        let tail = &samples[(last + 9600 - origin) as usize..];
        let peak = tail
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap();
        assert!(tail.len() > 9600 && peak < 140, "unapproved output {peak}");
        measures["onset_delta_samples"] = delta.into();
        measures["tail_peak"] = peak.into();
        outputs.push(measures);
    }
    eprintln!(
        "Model archive evidence {}",
        json!({"schema":orange_program::team::DATABASE_SCHEMA,"model_calls":usage,"turns":turns,"withdrawal_blocked":true,"approved":1,"auto_cancelled":1,"outputs":outputs,
        "after_cleanup":true,"connections_kept":true,"progress":[rows[1]["progress"],rows[0]["progress"]],"redacted":true})
    );
    drop(db);
    job.await.unwrap().unwrap();
}
