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
pub(super) async fn pricing(c: &Client, url: &str, f: &Fixture, p: Value) {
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
pub(super) async fn details(c: &Client, url: &str, f: &Fixture, id: &Value) -> Vec<Value> {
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
    assert_eq!(v[0]["rejected"], 0);
    assert!(v[0]["node"].as_i64().is_some_and(|n| n > 0));
    assert!(v[0]["began_utc"].is_string() && v[0]["ended_utc"].is_string());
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
    trial: Capture<'_>,
) {
    let Capture {
        tools,
        dir,
        servers,
        dsn,
    } = trial;
    let generations = details(c, url, a, failover).await;
    assert_eq!(generations.len(), 2);
    for run in &generations {
        assert_eq!(
            run["rejected"], 0,
            "normal playout readings rejected: {run}"
        );
        assert!(
            run["node"].is_number() && run["began_utc"].is_string() && run["ended_utc"].is_string()
        );
    }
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
    // A selected viewer must still require approval if continuous operator
    // questions would normally stream straight to speech.
    let review_operator = std::env::var_os("ORANGE_TEST_CHAT_COLLECTOR").is_none();
    let mut draft = json!({"title":"月账单验证","opening":"","rundown":{"review_answers":review_operator,"materials":{"cards":[{
        "code":"LIVE-CUP","kind":"product","title":"试播杯","facts":"试播杯的封签词是苹果。","approved":true
    }]}}});
    let current = ok(c, url, &a.token, json!({"operation":"room","id":a.room})).await;
    let digest = current["asset"]["digest"].as_str().unwrap();
    let fleet = nodes::inventory(c, url, a).await;
    let installed = &nodes::named(&fleet, "spare-1")["hardware"]["voices"][0];
    let voice = orange_program::presenter::Voice {
        id: installed["id"]
            .as_str()
            .expect("Mandarin voice on playout node")
            .into(),
        rate_percent: 70,
        pitch_percent: 115,
    };
    draft["rundown"]["presenters"][digest] = json!({"persona":"你是一名星图讲解员。被问到职务时回答星图讲解员。","background":"你工作的天文台叫银杏天文台。","voice":voice});
    let updated = ok(
        c,
        url,
        &a.token,
        json!({"operation":"update_room","id":a.room,"change":{"revision":current["revision"],"draft":draft}}),
    )
    .await;
    let mut book = booking(a, 0, 190, 990);
    book["booking"]["revision"] = updated["revision"].clone();
    let show = ok(c, url, &a.token, book).await;
    assert_eq!(show["asset_digest"], current["asset"]["digest"]);
    draft["rundown"]["presenters"][digest] = json!({"persona":"你是一名售票员。","background":"你工作在桦树影院。","voice":{"rate_percent":150}});
    ok(c,url,&a.token,json!({"operation":"update_room","id":a.room,"change":{"revision":updated["revision"],"draft":draft}})).await;
    let id = show["id"].clone();
    wait_state(c, url, a, &id, "sending").await;
    let ready = wait_outputs(c, url, a, &id, None).await;
    let first_connection = ready["delivery"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["destination"] == "out0")
        .unwrap()["connection"]
        .as_i64()
        .unwrap();
    pricing(c, url, a, policy(7500, 0, false)).await;
    let boundary = std::env::var("ORANGE_TEST_TEAM_CROSS_MINUTE").as_deref() == Ok("1");
    if boundary {
        let stop = Instant::now() + Duration::from_secs(65);
        loop {
            let status = desk(c, url, a, &id).await;
            let m = &status["output_quality"]["current"];
            assert_eq!(m["minute"], 0);
            if m["duration_ms"].as_u64().unwrap() >= 54_000 {
                break;
            }
            assert!(Instant::now() < stop);
            sleep(Duration::from_millis(300)).await;
        }
    } else {
        sleep(Duration::from_secs(3)).await;
    }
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
    let mut pending = None;
    if boundary {
        let until = Instant::now() + Duration::from_secs(18);
        loop {
            let status = desk(c, url, a, &id).await;
            let current = &status["output_quality"]["current"];
            if current["minute"] == 1 && current["duration_ms"].as_u64().unwrap() >= 2200 {
                assert_eq!(current["lanes"][0]["frames"], 0);
                let video = &status["video_progress"];
                let quiet = video[0]["quiet_ms"].as_u64().unwrap();
                assert!(quiet > 5000 && quiet > current["duration_ms"].as_u64().unwrap());
                assert!(video[0]["longest_boundary"].is_null());
                assert!(video[1]["quiet_ms"].as_u64().unwrap() < 1000);
                pending = Some(quiet);
                break;
            }
            assert!(Instant::now() < until);
            sleep(Duration::from_millis(200)).await;
        }
    } else {
        sleep(Duration::from_secs(2)).await;
    }
    let recovery_start = Instant::now();
    let mut recovered = receivers(tools, dir, &servers[..1], "billing-recovered");
    let resumed_status = wait_outputs(c, url, a, &id, Some(first_connection)).await;
    let mut first_frame_ms = None;
    if boundary {
        let slots = &resumed_status["video_progress"];
        assert!(slots[0]["quiet_ms"].as_u64().unwrap() < 1000);
        assert!(
            slots[0]["longest_boundary"]["duration_ms"]
                .as_u64()
                .unwrap()
                >= pending.unwrap()
        );
        assert!(slots[1]["max_gap_ms"].as_u64().unwrap() < 1000);
        loop {
            let image = Command::new(tools.join("ffmpeg"))
                .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                .arg(dir.join("billing-recovered-0.flv"))
                .args([
                    "-map",
                    "0:v:0",
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=64:36",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            let elapsed = recovery_start.elapsed();
            assert!(
                elapsed < Duration::from_secs(30),
                "no decodable video within 30 s"
            );
            if image.status.success()
                && image.stdout.len() == 64 * 36 * 3
                && image.stdout.iter().min() != image.stdout.iter().max()
            {
                first_frame_ms = Some(elapsed.as_millis());
                break;
            }
            sleep(Duration::from_millis(180)).await;
        }
    }
    let model = std::env::var("ORANGE_TEST_TEAM_MODEL").ok();
    let mut quiet_frames = 0;
    if let Some(name) = &model {
        let ask = if let Some(exe) = std::env::var_os("ORANGE_TEST_CHAT_COLLECTOR") {
            audience_selection(&exe, dsn, c, url, a, b, &id).await
        } else {
            cue(
                &id,
                991,
                json!({"kind":"ask","model":name,"question":"请告诉我你的职务、你工作的天文台名称和试播杯的封签词。请分别说出三个名称。"}),
            )
        };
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
                let answer = state["draft"].as_str().unwrap();
                for fact in ["星图讲解员", "银杏天文台", "苹果"] {
                    assert!(answer.contains(fact), "frozen role answer: {answer}");
                }
                assert!(!answer.contains("桦树影院"));
                if std::env::var_os("ORANGE_TEST_CHAT_COLLECTOR").is_some() {
                    let feed = &state["audience"];
                    assert_eq!(feed["selected"].as_array().unwrap().len(), 1);
                    assert_eq!(feed["pending"].as_array().unwrap().len(), 0);
                    std::fs::write(dir.join("audience.json"),serde_json::to_vec_pretty(&json!({
                        "source":"local YouTube HTTP contract fixture","official_account_verified":false,
                        "distinct_texts":feed["received"],"cursor_gaps":feed["gaps"],"model":name,
                        "question":"请告诉我你的职务、你工作的天文台名称和试播杯的封签词。请分别说出三个名称。","model_draft":state["draft"],
                        "approved_script":"这是一条经过人工审核的苹果介绍。","selected_cue":feed["selected"][0]["cue"]
                    })).unwrap()).unwrap();
                }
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
    if let Some(exe) = std::env::var_os("ORANGE_TEST_CHAT_COLLECTOR")
        && model.is_some()
    {
        assert!(desk(c, url, a, &id).await["audience"].is_null());
        run_collector(&exe, dsn, a.team, &id, "clean");
    }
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
    let response = c
        .post(format!("{url}/quality.csv"))
        .bearer_auth(&a.token)
        .json(&json!({"show":id}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let audit = orange_program::output_minutes::audit::verify(response.as_ref()).unwrap();
    assert_eq!(audit.video_frames, (intermittent + healthy) as u64);
    let run = ok(c, url, &a.token, json!({"operation":"runs","id":id})).await;
    let summary = &run["attempts"][0]["output_quality"];
    assert_eq!(json!(audit.final_video), summary["video"]);
    assert_eq!(json!(audit.max_video_gap_ms), summary["max_video_gap_ms"]);
    assert!(audit.max_video_gap_ms.unwrap() >= 2000);
    if let Some(quiet) = pending {
        let gap = audit.longest_boundary.unwrap();
        assert_eq!((gap.generation, gap.destination), (1, 1));
        assert!(gap.from_ms < 60000 && gap.to_ms > 60000 && gap.duration_ms >= quiet);
        assert_eq!(
            json!(gap),
            resumed_status["video_progress"][0]["longest_boundary"]
        );
        assert_eq!(Some(gap.duration_ms), audit.max_video_gap_ms);
        assert!(audit.final_video[1].max_gap_ms.unwrap() < 1000);
        assert_eq!(audit.missing_minutes + audit.open_minutes, 0);
    }
    let proof = json!({"cross_minute":boundary,"pending_video_ms":pending,
        "listener_start_to_decode_ms":first_frame_ms,"network_recovered_frames":resumed,
        "healthy_frames":healthy,"worker_frames":intermittent,"quality":audit});
    std::fs::write(dir.join("video-gap.csv"), response).unwrap();
    std::fs::write(
        dir.join("video-gap.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    eprintln!("Video gap {proof}");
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
    #[cfg(windows)]
    {
        let spoken = if model.is_some() {
            "这是一条经过人工审核的苹果介绍。"
        } else {
            "这是一条用量测试播报。"
        };
        let reference = |settings: &orange_program::presenter::Voice| {
            voiced_span(
                &orange_voice::programme_pcm_with(spoken, settings, &|| false)
                    .unwrap()
                    .unwrap(),
            )
        };
        let selected = reference(&voice);
        let default = reference(&Default::default());
        let received = voiced_span(
            &pcm.stdout
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| i16::from_le_bytes(*v))
                .collect::<Vec<_>>(),
        );
        assert!(
            received.abs_diff(selected) < 4800
                && received.abs_diff(selected) * 3 < received.abs_diff(default),
            "48 kHz spans {received}/{selected}/{default}"
        );
        std::fs::write(dir.join("presenter.json"),serde_json::to_vec_pretty(&json!({
            "show":id,"frozen_character":digest,"voice":installed,"settings":voice,"received_span_samples":received,
            "selected_reference_samples":selected,"default_reference_samples":default,"rate_hz":48000,
            "capture":"billing-1.flv","spoken":spoken
        })).unwrap()).unwrap();
    }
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
    assert_eq!(row["rejected"], 0);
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
    let check = orange_program::usage::audit::verify(csv.as_bytes()).unwrap();
    assert_eq!(check.cost_fen, show_total as u64);
    assert_eq!(check.rejected_checkpoints, 0);
    assert!(check.partial >= 1);
    std::fs::write(dir.join("usage.csv"), csv).unwrap();
    std::fs::write(dir.join("billing.json"),serde_json::to_vec_pretty(&json!({"settled_show":row,"generation":s,"partial_show":partial,"surviving_frames":healthy,"reconnected_file_frames":resumed})).unwrap()).unwrap();
    eprintln!(
        "Billed {} programme ms, {} destination ms, {} model calls, {} fen. Healthy receiver {healthy} frames, reconnected file {resumed} frames.",
        row["programme_ms"], row["output_ms"], row["model_calls"], row["cost_fen"]
    );
}
#[cfg(windows)]
fn voiced_span(pcm: &[i16]) -> usize {
    let voiced = |s: &i16| s.unsigned_abs() > 600;
    pcm.iter().rposition(voiced).unwrap() - pcm.iter().position(voiced).unwrap() + 1
}
pub(super) struct Capture<'a> {
    pub tools: &'a Path,
    pub dir: &'a Path,
    pub servers: &'a [String],
    pub dsn: &'a str,
}

fn run_collector(exe: &OsStr, dsn: &str, team: i64, id: &Value, phase: &str) {
    let status = Command::new(exe)
        .args(["youtube_contract_collector", "--ignored", "--nocapture"])
        .env("ORANGE_DATABASE_URL", dsn)
        .env("ORANGE_CHAT_TEAM", team.to_string())
        .env("ORANGE_CHAT_SHOW", id.to_string())
        .env("ORANGE_CHAT_PHASE", phase)
        .status()
        .unwrap();
    assert!(status.success(), "local YouTube contract helper failed");
}
async fn audience_selection(
    exe: &OsStr,
    dsn: &str,
    c: &Client,
    url: &str,
    a: &Fixture,
    b: &Fixture,
    id: &Value,
) -> Value {
    run_collector(exe, dsn, a.team, id, "first");
    let page = desk(c, url, a, id).await;
    assert_eq!(page["audience"]["pending"].as_array().unwrap().len(), 3);
    run_collector(exe, dsn, a.team, id, "second");
    let page = desk(c, url, a, id).await;
    let feed = &page["audience"];
    assert_eq!(feed["received"], 4);
    assert_eq!(feed["gaps"], 1);
    let pending = feed["pending"].as_array().unwrap();
    assert_eq!(pending.len(), 2);
    let question = pending
        .iter()
        .find(|m| m["body"].as_str().unwrap().contains("封签词"))
        .unwrap();
    let skip = pending
        .iter()
        .find(|m| m["body"] == "跳过这个问题")
        .unwrap();
    let act = |decision: Value| json!({"operation":"audience","show":id,"generation":1,"decision":decision});
    ok(
        c,
        url,
        &a.token,
        act(json!({"kind":"dismiss","comment":skip["id"]})),
    )
    .await;
    let model = std::env::var("ORANGE_TEST_TEAM_MODEL").unwrap();
    let answer = act(json!({"kind":"answer","comment":question["id"],"model":model}));
    assert_eq!(
        call(c, url, &b.token, answer.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let viewer = ok(
        c,
        url,
        &a.token,
        json!({"operation":"invite","invite":{"name":"评论验收只读","role":"viewer"}}),
    )
    .await;
    assert_eq!(
        call(c, url, viewer["token"].as_str().unwrap(), answer.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let mut stale = answer.clone();
    stale["generation"] = 9.into();
    assert_eq!(call(c, url, &a.token, stale).await.0, StatusCode::CONFLICT);
    if let Some(desktop) = std::env::var_os("ORANGE_TEST_DESKTOP_PANEL") {
        let operator = ok(
            c,
            url,
            &a.token,
            json!({"operation":"invite","invite":{"name":"评论验收运营","role":"operator"}}),
        )
        .await;
        let status = Command::new(desktop)
            .args([
                "native_operator_selects_visible_question",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env(
                "ORANGE_TEST_TEAM_MEMBER",
                operator["token"].as_str().unwrap(),
            )
            .env("ORANGE_CHAT_ROOM", a.room.to_string())
            .env("ORANGE_CHAT_SHOW", id.to_string())
            .status()
            .unwrap();
        assert!(
            status.success(),
            "native operator did not select the question"
        );
    }
    eprintln!(
        "Local HTTP contract: four distinct texts, two pending after withdrawal/ban, one selected question; OAuth renewal, rate limit, persisted cursor and replay checked."
    );
    answer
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
