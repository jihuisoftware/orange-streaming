//! Use a real programme scene. The speech should stop without the
//! background tone stopping, the caption surviving or the publisher reconnecting.
use super::super::shortlist::Collector;
use super::*;
use orange_program::{
    scene::{ImageStore, Input, Rect, Scene, media::Clip},
    team::answers::{Page, SILENCE_HEADER, Silence},
};

async fn history(c: &Client, url: &str, token: &str, show: i64) -> Page {
    let raw = c
        .post(url)
        .bearer_auth(token)
        .header(SILENCE_HEADER, "1")
        .json(&json!({"operation":"answer_history","id":show,"generation":1}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(!raw.to_string().contains("private") && !raw.to_string().contains("小橘猫"));
    let page: Page = serde_json::from_value(raw["data"].clone()).unwrap();
    assert!(page.valid());
    page
}

async fn wait_for(
    c: &Client,
    url: &str,
    key: &str,
    show: i64,
    test: impl Fn(&Page) -> bool,
) -> Page {
    let end = Instant::now() + Duration::from_secs(14);
    loop {
        let page = history(c, url, key, show).await;
        if test(&page) {
            return page;
        }
        assert!(
            Instant::now() < end,
            "missing receipt {:?}",
            page.entries.first()
        );
        sleep(Duration::from_millis(55)).await;
    }
}

// Least-squares fit of the 500 Hz bed. Each 20 ms window has ten periods.
fn levels(pcm: &[[u8; 2]]) -> (u32, u32) {
    let (mut a, mut b, mut power) = (0., 0., 0.);
    let n = pcm.len() as f64;
    for (i, p) in pcm.iter().enumerate() {
        let x = f64::from(i16::from_le_bytes(*p));
        let angle = std::f64::consts::TAU * i as f64 / 96.;
        a += x * angle.sin();
        b += x * angle.cos();
        power += x * x;
    }
    let bed = a.hypot(b) * 2. / n;
    (
        bed.round() as u32,
        (power / n - bed * bed / 2.).max(0.).sqrt().round() as u32,
    )
}

fn decode(tools: &Path, file: &Path, origin: u64, stops: &[(u64, Silence)]) -> Value {
    let audio = scenes::decode(
        tools,
        file,
        &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
    );
    let samples = audio.as_chunks::<2>().0;
    let raw = scenes::decode(
        tools,
        file,
        &[
            "-an",
            "-vf",
            "scale=240:160:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<38400>().0;
    let mut weakest = u32::MAX;
    let mut loudest = 0;
    let mut quietest_speech = u32::MAX;
    let mut min_ink = usize::MAX;
    let mut max_after = 0;
    for &(onset, stop) in stops {
        let begin = (onset - origin) as usize;
        let end = (stop.sample_48k - origin - u64::from(stop.release_samples)) as usize;
        assert_eq!(end % 1920, 0);
        assert!(end > begin + 4800);
        let voice = samples[begin..end]
            .as_chunks::<960>()
            .0
            .iter()
            .map(|w| levels(w).1)
            .max()
            .unwrap();
        quietest_speech = quietest_speech.min(voice);
        assert!(voice > 550, "missing speech {voice}");
        for chunk in samples[end + 4800..end + 16320].as_chunks::<960>().0 {
            let (tone, residual) = levels(chunk);
            weakest = weakest.min(tone);
            loudest = loudest.max(residual);
            assert!(
                (1300..2400).contains(&tone) && residual < 180,
                "bed {tone} voice {residual} at {end}"
            );
        }
        let ink = |i: usize| {
            frames[i][240 * 66 / 100 * 160..240 * 92 / 100 * 160]
                .iter()
                .filter(|v| **v > 115)
                .count()
        };
        let off = end / 1920;
        let before = (begin / 1920..off).map(ink).max().unwrap();
        let after = (off..off + 8).map(ink).max().unwrap();
        min_ink = min_ink.min(before);
        max_after = max_after.max(after);
        assert!(
            before > 10 && after <= 2,
            "caption {before} -> {after}, frame {off}"
        );
    }
    json!({"frames":frames.len(),"samples":samples.len(),"checks":stops.len(),"minimum_bed":weakest,"max_residual_rms":loudest,
        "min_speech_rms":quietest_speech,"caption_min_before":min_ink,"caption_max_after":max_after})
}

pub(crate) async fn verify(dsn: &str, root: &Path) {
    let tools = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLY_TOOLS").unwrap());
    let helper = std::env::var_os("ORANGE_TEST_SHORTLIST_COLLECTOR").unwrap();
    let rounds = std::env::var("ORANGE_TEST_WITHDRAWAL_ROUNDS")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(23);
    assert!((4..=24).contains(&rounds));
    let check_gap = rounds == 24;
    let dir = root.join("stops");
    std::fs::create_dir(&dir).unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let c = &client;
    let outsider = admin(dsn, "Independent tenant");
    let (_service, url) = start(dsn);
    let url = &url;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks = receivers(&tools, &dir, &servers, "stop");
    let f = fixture(dsn, c, url, &dir, 74, &servers).await;
    let owner = &f.token;
    billing::pricing(c,url,&f,json!({"budget_fen":1000,"deny_over_budget":true,"programme_fen_hour":10,"output_fen_hour":5,"model_fen_call":17,"calls_per_show":0})).await;
    let actor = assets::edition("74", "orange-duck");
    assert!(
        assets::post(c, url, owner, &actor)
            .await
            .status()
            .is_success()
    );
    let store = ImageStore::new(&dir);
    let wave = dir.join("background.wav");
    run(Command::new(tools.join("ffmpeg"))
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:sample_rate=48000:duration=2",
        ])
        .arg(&wave));
    let mut music = Clip::new(store.import_clip(&wave).unwrap());
    music.repeat = true;
    music.audio.percent = 45;
    let mut scene = Scene::new(1, "Withdrawal test".into());
    scene.background = [12, 23, 43];
    scene.add(Input::Media { clip: music }).unwrap();
    scene
        .add(Input::Avatar {
            digest: actor.digest(),
        })
        .unwrap();
    scene.layers[1].landscape.bounds = Rect {
        x: 250,
        y: 10,
        w: 500,
        h: 550,
    };
    scene.layers[1].portrait = scene.layers[1].landscape;
    let digest = scenes::publish(c, url, owner, &scenes::pack(&scene, &store)).await;
    ok(
        c,
        url,
        owner,
        json!({"operation":"choose_asset","id":f.room,"revision":1,"digest":actor.digest()}),
    )
    .await;
    ok(
        c,
        url,
        owner,
        json!({"operation":"choose_scenes","id":f.room,"revision":2,"scene":digest,"backup":null}),
    )
    .await;
    ok(c,url,owner,json!({"operation":"update_room","id":f.room,"change":{"revision":3,"draft":{"title":"Stop one answer","opening":"","rundown":{"show_captions":true}}}})).await;
    let viewer = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"auditor","role":"viewer"}}),
    )
    .await;
    let view = viewer["token"].as_str().unwrap();
    let mut book = booking(&f, 0, 260, 741);
    book["booking"]["revision"] = 4.into();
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
    collector.page("withdrawal_set");
    let console = || json!({"operation":"console","id":show});
    let act = |decision: Value| json!({"operation":"audience","show":show,"generation":1,"decision":decision});
    let withdraw = |comment: i64, receipt: i64| {
        act(json!({"kind":"withdraw_answer","comment":comment,"receipt":receipt}))
    };
    let line = "小橘猫走在花园里，看到一只蝴蝶飞过。大家喜欢它吗？".repeat(2);
    let mut stops = vec![];
    let mut previous = None;
    let mut observed_ms = vec![];
    let mut encoded_ms = vec![];
    for i in 0..rounds {
        let state = ok(c, url, owner, console()).await;
        let comment = state["audience"]["pending"][0]["id"].as_i64().unwrap();
        let written = ok(
            c,
            url,
            owner,
            act(json!({"kind":"draft_reply","comment":comment,"text":line})),
        )
        .await;
        let draft = &written["audience"]["replies"]["draft"]["id"];
        let issued = ok(
            c,
            url,
            owner,
            act(json!({"kind":"review_reply","comment":comment,"draft":draft,"approve":true})),
        )
        .await;
        let receipt = issued["requests"][0]["id"].as_i64().unwrap();
        let page = wait_for(c, url, view, show, |p| {
            p.entries.first().is_some_and(|e| {
                e.receipt == receipt && e.progress.is_some_and(|r| r.onset_48k.is_some())
            })
        })
        .await;
        let onset = page.entries[0].progress.unwrap().onset_48k.unwrap();
        let selected = ok(c, url, owner, console()).await;
        assert_eq!(selected["audience"]["selected"][0]["can_withdraw"], true);
        if let Some((a, b)) = previous {
            assert_eq!(
                call(c, url, owner, withdraw(a, b)).await.0,
                StatusCode::CONFLICT
            );
        }
        if i == 0 {
            assert_eq!(
                call(c, url, view, withdraw(comment, receipt)).await.0,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                call(
                    c,
                    url,
                    outsider["token"].as_str().unwrap(),
                    withdraw(comment, receipt)
                )
                .await
                .0,
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                call(c, url, owner, withdraw(comment, receipt + 1)).await.0,
                StatusCode::CONFLICT
            );
            let mut stale = withdraw(comment, receipt);
            stale["generation"] = 2.into();
            assert_eq!(call(c, url, owner, stale).await.0, StatusCode::CONFLICT);
        }
        sleep(Duration::from_millis(270)).await;
        let sent = Instant::now();
        let sent_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let cursor_lost = check_gap && i + 2 == rounds;
        if i == 0 {
            collector.page("remove_zero");
        } else if i == 1 {
            collector.page("ban_one");
        } else if cursor_lost {
            collector.page("cursor_lost");
            let gap = ok(c, url, owner, console()).await;
            assert_eq!(gap["audience"]["gaps"], 1);
            assert_eq!(gap["audience"]["pending"], json!([]));
        } else if i + 1 == rounds {
            ok(c, url, owner, act(json!({"kind":"forget"}))).await;
        } else {
            ok(c, url, owner, withdraw(comment, receipt)).await;
        }
        let page = wait_for(c, url, view, show, |p| p.entries[0].silence.is_some()).await;
        observed_ms.push(sent.elapsed().as_millis() as u64);
        let row = &page.entries[0];
        let stop = row.silence.unwrap();
        // Both ends of this test run on this same Windows host. Measure
        // the HTTP request separately from the delayed archive readback.
        if (2..rounds - 1).contains(&i) && !cursor_lost {
            encoded_ms.push(
                stop.encoded_at_ms
                    .unwrap()
                    .checked_sub(sent_ms)
                    .expect("same clock"),
            );
        }
        assert!(
            row.withdrawn && !row.finished && stop.receipt == receipt && stop.sample_48k > onset
        );
        if cursor_lost {
            collector.page("withdrawal_set");
            let reloaded = ok(c, url, owner, console()).await;
            let remaining = reloaded["audience"]["pending"].as_array().unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0]["body"], "private-question-23");
            assert_eq!(reloaded["audience"]["received"], 24);
        }
        stops.push((onset, stop));
        previous = Some((comment, receipt));
    }
    sleep(Duration::from_millis(650)).await;
    let done = ok(c, url, owner, console()).await;
    for target in live["delivery"].as_array().unwrap() {
        assert!(
            done["delivery"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["destination"] == target["destination"]
                    && d["connection"] == target["connection"]
                    && d["state"] == "sending")
        );
    }
    ok(c, url, owner, json!({"operation":"stop_booking","id":show})).await;
    wait_state(c, url, &f, &id, "ended").await;
    for sink in &mut sinks {
        let deadline = Instant::now() + Duration::from_secs(12);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline);
            sleep(Duration::from_millis(75)).await;
        }
    }
    collector.page("maintain");
    let page = history(c, url, view, show).await;
    assert_eq!(page.entries.len(), rounds);
    assert!(page.entries.iter().all(|r| r.silence.is_some()));
    let old = ok(
        c,
        url,
        view,
        json!({"operation":"answer_history","id":show,"generation":1}),
    )
    .await;
    assert!(
        old["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r.get("silence").is_none())
    );
    let usage: i64 = db
        .query_one(
            "SELECT sum(model_calls)::bigint FROM os_usage_generations WHERE schedule=$1",
            &[&show],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(usage, 0);
    let outputs = [0, 1].map(|i| {
        let origin = live["delivery"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["destination"] == format!("out{i}"))
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        decode(&tools, &dir.join(format!("stop-{i}.flv")), origin, &stops)
    });
    let mut times = stops.iter().map(|(_, s)| s.stop_us).collect::<Vec<_>>();
    times.sort_unstable();
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    assert!(p95 <= 250000);
    let mut latencies = encoded_ms.clone();
    latencies.sort_unstable();
    let http_p95 = latencies[(latencies.len() * 95).div_ceil(100) - 1];
    if latencies.len() >= 20 {
        assert!(http_p95 <= 250, "slow requests {latencies:?}");
    }
    eprintln!(
        "Withdrawal evidence {}",
        json!({"rounds":rounds,"operator":latencies.len(),"cursor_lost":usize::from(check_gap),"provider_remove":1,"provider_ban":1,"forget":1,"connections_kept":true,"model_calls":usage,
        "worker_stop_p95_us":p95,"operator_to_encoded_ms":encoded_ms,"operator_p95_ms":http_p95,"request_to_observed_ms":observed_ms,"stops":stops,"outputs":outputs,"old_reader_compatible":true,"post_cleanup":true,"wrong_receipt_rejected":true,"outsider_denied":true,"viewer_denied":true})
    );
    drop(db);
    job.await.unwrap().unwrap();
}
