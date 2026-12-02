use super::*;
use chrono::Utc;
fn period() -> String {
    Utc::now().format("%Y-%m").to_string()
}
async fn bill(c: &Client, url: &str, f: &Fixture) -> Value {
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"usage","month":period(),"room":f.room}),
    )
    .await
}
fn policy(rate: i64, budget: i64, deny: bool) -> Value {
    json!({"programme_fen_hour":rate,"output_fen_hour":1800,"model_fen_call":17,"budget_fen":budget,"deny_over_budget":deny,"calls_per_show":1})
}
async fn pricing(c: &Client, url: &str, f: &Fixture, p: Value) {
    let rev = bill(c, url, f).await["revision"].clone();
    assert_eq!(
        call(
            c,
            url,
            &f.token,
            json!({"operation":"set_usage_policy","revision":rev,"policy":p})
        )
        .await
        .0,
        StatusCode::OK
    );
}
pub(super) async fn budget(c: &Client, url: &str, a: &Fixture) {
    pricing(c, url, a, policy(3600, 10, true)).await;
    let when = now() + 480;
    let request = booking(a, when, 60, 701);
    assert_eq!(
        call(c, url, &a.token, request.clone()).await.0,
        StatusCode::PAYMENT_REQUIRED
    );
    pricing(c, url, a, policy(3600, 10, false)).await;
    let ticket = ok(c, url, &a.token, request.clone()).await;
    assert!(ticket["budget_warning"].is_string());
    assert_eq!(ok(c, url, &a.token, request).await["id"], ticket["id"]);
    let report = bill(c, url, a).await;
    assert_eq!(report["committed_fen"], 137);
    assert_eq!(report["spent_fen"], 0);
    ok(
        c,
        url,
        &a.token,
        json!({"operation":"stop_booking","id":ticket["id"]}),
    )
    .await;
    assert_eq!(bill(c, url, a).await["committed_fen"], 0);
    pricing(c, url, a, policy(3600, 0, false)).await;
}
async fn details(c: &Client, url: &str, f: &Fixture, id: &Value) -> Vec<Value> {
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"usage_detail","id":id}),
    )
    .await["generations"]
        .as_array()
        .unwrap()
        .clone()
}
pub(super) async fn normal(c: &Client, url: &str, a: &Fixture, id: &Value, measured: &[Value]) {
    let v = details(c, url, a, id).await;
    let s = &v[0]["sample"];
    assert_eq!(s["sealed"], true, "missing final reading: {s}");
    let mut sum = 0;
    for (i, track) in measured.iter().enumerate() {
        let frames = track["video_packets"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap();
        assert_eq!(s["outputs"][format!("out{i}")]["frames"], frames);
        sum += frames;
    }
    let r = bill(c, url, a).await;
    let row = r["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["show"] == *id)
        .unwrap();
    assert_eq!(row["coverage"], "complete");
    assert_eq!(row["output_ms"], sum * 40);
    assert_eq!(
        row["programme_ms"],
        s["programme_frames"].as_i64().unwrap() * 40
    );
    assert_eq!(
        row["cost_fen"],
        (row["programme_ms"].as_i64().unwrap() * 3600 + sum * 40 * 1800 + 1_800_000) / 3_600_000
    );
}
async fn desk(c: &Client, url: &str, a: &Fixture, id: &Value) -> Value {
    ok(c, url, &a.token, json!({"operation":"console","id":id})).await
}
fn cue(id: &Value, key: u64, body: Value) -> Value {
    json!({"operation":"live_cue","id":id,"generation":1,"request_id":format!("{key:032x}"),"cue":body})
}
fn packets(tools: &Path, path: &Path) -> i64 {
    let output = Command::new(tools.join("ffprobe"))
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-count_packets",
            "-show_entries",
            "stream=nb_read_packets",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success());
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}
pub(super) async fn reconcile(
    c: &Client,
    url: &str,
    (a, b): (&Fixture, &Fixture),
    failover: &Value,
    tools: &Path,
    dir: &Path,
    servers: &[String],
) {
    let generations = details(c, url, a, failover).await;
    assert_eq!(generations.len(), 2);
    assert_eq!(generations[0]["sample"]["sealed"], false);
    assert_eq!(generations[1]["sample"]["sealed"], true);
    let partial = bill(c, url, a).await["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["show"] == *failover)
        .unwrap()
        .clone();
    assert_eq!(partial["coverage"], "partial");
    let measured: i64 = generations
        .iter()
        .map(|g| g["sample"]["programme_frames"].as_i64().unwrap() * 40)
        .sum();
    assert_eq!(partial["programme_ms"], measured);
    assert!(measured < 25_000, "lease wait was billed as a programme");
    let mut sinks = receivers(tools, dir, servers, "billing");
    let draft = json!({"title":"月账单验证","opening":"","rundown":{"review_answers":true}});
    ok(
        c,
        url,
        &a.token,
        json!({"operation":"update_room","id":a.room,"change":{"revision":3,"draft":draft}}),
    )
    .await;
    let mut book = booking(a, 0, 190, 990);
    book["booking"]["revision"] = 4.into();
    let id = ok(c, url, &a.token, book).await["id"].clone();
    wait_state(c, url, a, &id, "sending").await;
    pricing(c, url, a, policy(7500, 0, false)).await;
    sleep(Duration::from_secs(3)).await;
    // Receiver 0 is deliberately terminated; receiver 1 stays online until the show stops.
    drop(sinks.remove(0));
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let d = details(c, url, a, &id).await;
        if d[0]["sample"]["outputs"]["out0"]["retries"]
            .as_i64()
            .unwrap_or(0)
            > 0
        {
            break;
        }
        assert!(Instant::now() < until);
        sleep(Duration::from_millis(250)).await;
    }
    sleep(Duration::from_secs(2)).await;
    let mut recovered = receivers(tools, dir, &servers[..1], "billing-recovered");
    let model = std::env::var("ORANGE_TEST_TEAM_MODEL").ok();
    let mut quiet_frames = 0;
    if let Some(name) = &model {
        let ask = cue(
            &id,
            991,
            json!({"kind":"ask","model":name,"question":"请只回答两个汉字：苹果。"}),
        );
        let first = ok(c, url, &a.token, ask.clone()).await;
        assert_eq!(
            ok(c, url, &a.token, ask).await["requests"][0]["id"],
            first["requests"][0]["id"]
        );
        assert_eq!(
            call(
                c,
                url,
                &a.token,
                cue(
                    &id,
                    992,
                    json!({"kind":"ask","model":name,"question":"另一个问题"})
                )
            )
            .await
            .0,
            StatusCode::TOO_MANY_REQUESTS
        );
        let deadline = Instant::now() + Duration::from_secs(120);
        let turn = loop {
            let state = desk(c, url, a, &id).await;
            if state["state"] == "awaiting_review" {
                assert!(state["draft"].as_str().unwrap().contains("苹果"));
                break state["turn"].clone();
            }
            assert!(
                Instant::now() < deadline && state["state"] != "failed",
                "{state}"
            );
            sleep(Duration::from_millis(300)).await;
        };
        sleep(Duration::from_millis(800)).await;
        quiet_frames = details(c, url, a, &id).await[0]["sample"]["outputs"]["out1"]["frames"]
            .as_u64()
            .unwrap()
            .saturating_sub(10);
        ok(
            c,
            url,
            &a.token,
            cue(
                &id,
                993,
                json!({"kind":"review","turn":turn,"text":"这是一条经过人工审核的苹果介绍。"}),
            ),
        )
        .await;
    } else {
        ok(
            c,
            url,
            &a.token,
            cue(
                &id,
                993,
                json!({"kind":"speak","text":"这是一条用量测试播报。"}),
            ),
        )
        .await;
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if desk(c, url, a, &id).await["state"] == "finished" {
            break;
        }
        assert!(Instant::now() < deadline, "spoken insertion did not finish");
        sleep(Duration::from_millis(250)).await;
    }
    ok(c, url, &a.token, cue(&id, 994, json!({"kind":"interrupt"}))).await;
    assert_eq!(
        call(c, url, &b.token, cue(&id, 995, json!({"kind":"interrupt"})))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    ok(
        c,
        url,
        &a.token,
        json!({"operation":"stop_booking","id":id}),
    )
    .await;
    wait_state(c, url, a, &id, "ended").await;
    for proc in sinks.iter_mut().chain(&mut recovered) {
        let end = Instant::now() + Duration::from_secs(7);
        while proc.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            sleep(Duration::from_millis(100)).await;
        }
    }
    let s = details(c, url, a, &id).await[0]["sample"].clone();
    let healthy = packets(tools, &dir.join("billing-1.flv"));
    let resumed = packets(tools, &dir.join("billing-recovered-0.flv"));
    assert_eq!(s["sealed"], true);
    assert_eq!(s["outputs"]["out1"]["frames"], healthy);
    let intermittent = s["outputs"]["out0"]["frames"].as_i64().unwrap();
    assert!(resumed > 15 && intermittent >= resumed && intermittent + 25 < healthy);
    let pcm = Command::new(tools.join("ffmpeg"))
        .args(["-v", "error", "-xerror", "-i"])
        .arg(dir.join("billing-1.flv"))
        .args(["-map", "0:a:0", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(
        pcm.status.success()
            && pcm
                .stdout
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|v| i16::from_le_bytes(**v).unsigned_abs() > 600)
                .count()
                > 3000
    );
    let report = bill(c, url, a).await;
    if model.is_some() {
        assert!(quiet_frames > 50);
        let samples = pcm.stdout.as_chunks::<2>().0;
        assert!(
            samples[..quiet_frames as usize * 1920]
                .iter()
                .all(|v| i16::from_le_bytes(*v).unsigned_abs() < 60),
            "unapproved draft reached the receiver"
        );
    }
    let row = report["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["show"] == id)
        .unwrap();
    assert_eq!(row["programme_fen_hour"], 3600);
    let calls = i64::from(model.is_some());
    assert_eq!(row["model_calls"], calls);
    assert_eq!(row["reserved_fen"], 0);
    assert_eq!(
        row["cost_fen"],
        (s["programme_frames"].as_i64().unwrap() * 40 * 3600
            + (intermittent + healthy) * 40 * 1800
            + 1_800_000)
            / 3_600_000
            + calls * 17
    );
    let export = url.replace("/v1/team", "/v1/team/usage.csv");
    let filter = json!({"month":period(),"room":a.room});
    assert_eq!(
        c.post(&export)
            .bearer_auth(&b.token)
            .json(&filter)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = c
        .post(export)
        .bearer_auth(&a.token)
        .json(&filter)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let csv = response.text().await.unwrap();
    let rows: Vec<std::collections::HashMap<String, String>> =
        csv::Reader::from_reader(csv.as_bytes())
            .deserialize()
            .collect::<Result<_, _>>()
            .unwrap();
    let show_total: i64 = rows
        .iter()
        .filter(|r| r["row_kind"] == "show")
        .map(|r| r["cost_fen"].parse::<i64>().unwrap())
        .sum();
    assert_eq!(show_total, report["scope_fen"].as_i64().unwrap());
    assert!(
        rows.iter()
            .filter(|r| r["row_kind"] != "show")
            .all(|r| r["cost_fen"].is_empty())
    );
    assert!(
        csv.contains("output:out1")
            && csv.contains("checkpoint")
            && csv.contains("unavailable")
            && !csv.contains("苹果")
            && !csv.contains("schedule-test")
    );
    std::fs::write(dir.join("usage.csv"), csv).unwrap();
    std::fs::write(dir.join("billing.json"),serde_json::to_vec_pretty(&json!({"settled_show":row,"generation":s,"partial_show":partial,"surviving_frames":healthy,"reconnected_file_frames":resumed})).unwrap()).unwrap();
    eprintln!(
        "Billed {} programme ms, {} destination ms, {} model calls, {} fen. Healthy receiver {healthy} frames, reconnected file {resumed} frames.",
        row["programme_ms"], row["output_ms"], row["model_calls"], row["cost_fen"]
    );
}
pub(super) async fn replay_checkpoints(dsn: &str, dir: &Path) {
    let evidence: Value =
        serde_json::from_slice(&std::fs::read(dir.join("billing.json")).unwrap()).unwrap();
    let (client, connection) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let connection = tokio::spawn(connection);
    let sample: orange_program::usage::Sample =
        serde_json::from_value(evidence["generation"].clone()).unwrap();
    let final_show = evidence["settled_show"]["show"].as_i64().unwrap();
    let old_generation = evidence["partial_show"]["show"].as_i64().unwrap();
    let outputs = serde_json::to_string(&sample.outputs).unwrap();
    for (show, sequence) in [
        (final_show, sample.sequence),
        (final_show, sample.sequence - 1),
        (old_generation, sample.sequence + 10_000),
    ] {
        let changed = client
            .execute(
                include_str!("../../src/usage_checkpoint.sql"),
                &[
                    &show,
                    &1i32,
                    &sequence,
                    &sample.programme_frames,
                    &sample.model_calls,
                    &outputs,
                    &true,
                    &sample.gpu_engine_ms,
                    &sample.gpu_sample_ms,
                ],
            )
            .await
            .unwrap();
        assert_eq!(
            changed, 0,
            "late usage updated a sealed or superseded generation"
        );
    }
    drop(client);
    connection.await.unwrap().unwrap();
}
