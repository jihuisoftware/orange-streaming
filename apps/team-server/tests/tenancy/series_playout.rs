//! Shorten the interval between the explicit instants for a real-time
//! test. Two local workers compete for each reservation on the same route.
use super::*;

fn inspect(tools: &Path, file: &Path, portrait: bool) -> Value {
    let probe = Command::new(tools.join("ffprobe"))
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,width,height,nb_read_frames",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let data: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let streams = data["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_name"] == "h264").unwrap();
    let frames = video["nb_read_frames"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(frames >= 50);
    assert_eq!(video["width"], if portrait { 720 } else { 1280 });
    assert_eq!(video["height"], if portrait { 1280 } else { 720 });
    assert!(streams.iter().any(|s| s["codec_name"] == "aac"));
    let pcm = Command::new(tools.join("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "pipe:1"])
        .output()
        .unwrap();
    assert!(pcm.status.success());
    let peak = pcm
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i16::from_le_bytes(*s).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 250, "the frozen opening was silent");
    json!({"portrait":portrait,"frames":frames,"peak":peak})
}

pub(crate) async fn verify(dsn: &str, tools: &Path, dir: &Path) {
    let (api, url) = start(dsn);
    let c = &Client::builder().no_proxy().build().unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let f = fixture(dsn, c, &url, dir, 1, &servers).await;
    let when = now() + 6;
    let plan = json!({"first":{"room":f.room,"route":f.route,"revision":1,"start":when,"duration_secs":10},
        "following":[when+10,when+20],"prefer_model":false});
    let op = json!({"operation":"book_series","plan":plan,"request_id":"7".repeat(32)});
    let batch = ok(c, &url, &f.token, op.clone()).await;
    let ids = batch["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 3);
    ok(
        c,
        &url,
        &f.token,
        json!({"operation":"stop_booking","id":ids[1]}),
    )
    .await;
    ok(
        c,
        &url,
        &f.token,
        json!({"operation":"update_room","id":f.room,"change":{"revision":1,
        "draft":{"title":"New silent room","opening":"","rundown":{}}}}),
    )
    .await;
    let moved = ok(
        c,
        &url,
        &f.token,
        json!({"operation":"reschedule","id":ids[2],"expected":0,"start":when+24}),
    )
    .await;
    assert_eq!(moved["id"], ids[2]);
    assert_eq!(moved["ends"], when + 34);
    drop(api);
    let (_restored, url) = start(dsn);
    assert_eq!(ok(c, &url, &f.token, op).await["ids"], batch["ids"]);
    let mut results = vec![];
    for i in [0, 2] {
        let prefix = format!("occurrence-{i}");
        let mut sinks = receivers(tools, dir, &servers, &prefix);
        let live = wait_state(c, &url, &f, &ids[i], "sending").await;
        assert_eq!(live["revision"], 1);
        assert_eq!(live["title"], "冻结节目1");
        assert_eq!(live["starts"], if i == 0 { when } else { when + 24 });
        assert!(now() >= live["starts"].as_i64().unwrap());
        assert_eq!(call(c,&url,&f.token,json!({"operation":"reschedule","id":ids[i],"expected":live["time_revision"],"start":when+180})).await.0,StatusCode::CONFLICT);
        assert_eq!(
            call(
                c,
                &url,
                &f.token,
                json!({"operation":"stop_booking","id":ids[i],"expected":live["time_revision"]})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        wait_outputs(c, &url, &f, &ids[i], None).await;
        let finished = wait_state(c, &url, &f, &ids[i], "ended").await;
        assert_eq!(finished["attempts"], 1);
        assert_eq!(finished["sent"], true);
        let deadline = Instant::now() + Duration::from_secs(8);
        for sink in &mut sinks {
            while sink.0.try_wait().unwrap().is_none() {
                assert!(Instant::now() < deadline);
                sleep(Duration::from_millis(70)).await;
            }
        }
        let outputs =
            [0, 1].map(|lane| inspect(tools, &dir.join(format!("{prefix}-{lane}.flv")), lane == 1));
        results.push(json!({"occurrence":i+1,"attempts":finished["attempts"],"state":finished["state"],"outputs":outputs}));
    }
    let cancelled = wait_state(c, &url, &f, &ids[1], "cancelled").await;
    assert_eq!(cancelled["attempts"], 0);
    assert_eq!(cancelled["sent"], false);
    eprintln!(
        "Series playout evidence {}",
        json!({"workers":2,"physical_hosts":1,"duration_secs":10,
        "restarted":true,"shifted_seconds":4,"stale_live_cancel_rejected":true,"cancelled_attempts":cancelled["attempts"],"aired":results})
    );
}
