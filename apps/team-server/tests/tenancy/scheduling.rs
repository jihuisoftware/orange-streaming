use super::*;
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::time::sleep;
#[path = "alerts.rs"]
pub(super) mod alerts;
#[path = "answers.rs"]
pub(super) mod answers;
#[path = "billing.rs"]
mod billing;
#[path = "dispatch.rs"]
pub(super) mod dispatch;
#[path = "endurance.rs"]
pub(crate) mod endurance;
#[path = "../../../../tools/test-support/rtmps.rs"]
mod gateway;
#[path = "links.rs"]
mod links;
#[path = "media_fade.rs"]
pub(super) mod media_fade;
#[path = "multiview.rs"]
pub(super) mod multiview;
#[path = "nodes.rs"]
mod nodes;
#[path = "preview.rs"]
mod preview;
#[path = "programme.rs"]
pub(super) mod programme;
#[path = "recovery.rs"]
mod recovery;
#[path = "replies.rs"]
pub(super) mod replies;
#[path = "scenes.rs"]
pub(super) mod scenes;
#[path = "series_playout.rs"]
pub(super) mod series_playout;
#[path = "transfer.rs"]
pub(super) mod transfer;
#[path = "versions.rs"]
pub(super) mod versions;
#[path = "withdrawals.rs"]
pub(super) mod withdrawals;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
fn playout(dsn: &str, file: &Path) -> (Service, i64) {
    playout_with(dsn, file, server())
}
pub(super) fn playout_with(dsn: &str, file: &Path, mut command: Command) -> (Service, i64) {
    let mut child = command
        .args(["playout"])
        .arg(file)
        .env("ORANGE_DATABASE_URL", dsn)
        .env("ORANGE_OUTPUT_TEST", "schedule-test")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let route = serde_json::from_str::<Value>(&line).unwrap()["route"]
        .as_i64()
        .unwrap();
    (Service(child), route)
}
pub(super) async fn legacy(
    dsn: &str,
    c: &Client,
    dir: &Path,
    old: &OsStr,
) -> (String, i64, String) {
    let owner = bootstrap(dsn, "旧版排期", Command::new(old));
    let key = owner["token"].as_str().unwrap();
    let (_service, url) = start_with(dsn, Command::new(old));
    let team = ok(c, &url, key, json!({"operation":"workspace"})).await["id"].clone();
    let room=ok(c,&url,key,json!({"operation":"create_room","request_id":format!("{:032x}",1),"draft":{"title":"历史报价","opening":"","rundown":{}}})).await["id"].as_i64().unwrap();
    let path = dir.join("legacy.json");
    std::fs::write(&path,serde_json::to_vec(&json!({"team":team,"room":room,"name":"历史试播","actor":"orange-duck","destinations":[{"id":"demo","server":"rtmp://127.0.0.1:1/live","key_env":"ORANGE_OUTPUT_TEST"}]})).unwrap()).unwrap();
    let (_agent, route) = playout_with(dsn, &path, Command::new(old));
    let start = now() + 3600;
    let show=ok(c,&url,key,json!({"operation":"book","booking":{"room":room,"revision":1,"route":route,"request_id":format!("{:032x}",2),"start":start,"duration_secs":60}})).await;
    ok(
        c,
        &url,
        key,
        json!({"operation":"stop_booking","id":show["id"]}),
    )
    .await;
    (
        key.into(),
        room,
        chrono::DateTime::from_timestamp(start, 0)
            .unwrap()
            .format("%Y-%m")
            .to_string(),
    )
}
struct Fixture {
    token: String,
    room: i64,
    route: i64,
    team: i64,
    _agents: Vec<Service>,
}
async fn fixture(
    dsn: &str,
    client: &Client,
    url: &str,
    dir: &Path,
    idx: usize,
    servers: &[String],
) -> Fixture {
    fixture_with_nodes(dsn, client, url, dir, idx, servers, server).await
}
async fn fixture_with_nodes(
    dsn: &str,
    client: &Client,
    url: &str,
    dir: &Path,
    idx: usize,
    servers: &[String],
    node_command: impl Fn() -> Command,
) -> Fixture {
    let token = bootstrap(dsn, &format!("排期组{idx}"), node_command())["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let ws = ok(client, url, &token, json!({"operation":"workspace"})).await;
    let team = ws["id"].as_i64().unwrap();
    let draft = json!({"title":format!("冻结节目{idx}"),"opening":"欢迎来到动物直播间。今天我们一起看看可爱的小动物。","rundown":{}});
    let room = ok(
        client,
        url,
        &token,
        json!({"operation":"create_room","request_id":format!("{idx:032x}"),"draft":draft}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let path = dir.join(format!("room-{idx}.json"));
    let destinations: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut target = json!({"id":format!("out{i}"),"server":s,
                "key_env":"ORANGE_OUTPUT_TEST","canvas":if i==0{"landscape"}else{"portrait"}});
            if s.starts_with("rtmps://") {
                target["ca_file"] = "team-root.pem".into();
            }
            target
        })
        .collect();
    let mut profile =
        json!({"team":team,"room":room,"name":"试播线路","destinations":destinations});
    if idx != 19 {
        profile["actor"] = if matches!(idx, 1 | 71) {
            "orange-duck"
        } else {
            "copper-fox"
        }
        .into();
    }
    std::fs::write(&path, serde_json::to_vec(&profile).unwrap()).unwrap();
    let node = |n| nodes::start_worker_with(dsn, dir, idx, n, node_command());
    let (agent, route) = node(0);
    let (competitor, same_route) = node(1);
    assert_eq!(route, same_route);
    Fixture {
        token,
        room,
        team,
        route,
        _agents: vec![agent, competitor],
    }
}
fn booking(f: &Fixture, start: i64, secs: i64, nonce: u64) -> Value {
    json!({"operation":"book","booking":{"room":f.room,"route":f.route,"revision":1,"start":start,"duration_secs":secs,"request_id":format!("{nonce:032x}")}})
}
async fn admission(dsn: &str, client: &Client, url: &str, dir: &Path, a: &Fixture, b: &Fixture) {
    let new_room=ok(client,url,&a.token,json!({"operation":"create_room","request_id":format!("{:032x}",900),"draft":{"title":"展厅","opening":"","rundown":{}}})).await;
    let room = new_room["id"].as_i64().unwrap();
    let original: Value =
        serde_json::from_slice(&std::fs::read(dir.join("room-2.json")).unwrap()).unwrap();
    let mut profile = original;
    profile["team"] = a.team.into();
    profile["room"] = room.into();
    let path = dir.join("shared-output.json");
    std::fs::write(&path, serde_json::to_vec(&profile).unwrap()).unwrap();
    let (_agent, route) = playout(dsn, &path);
    let when = now() + 3600;
    let mut extra = booking(a, when, 60, 410);
    extra["booking"]["room"] = room.into();
    extra["booking"]["route"] = route.into();
    let set_limit = |limit| json!({"operation":"set_capacity","room":room,"limit":limit});
    ok(client, url, &a.token, set_limit(1)).await;
    let scheduled = ok(client, url, &a.token, booking(a, when, 60, 411)).await;
    nodes::legacy_assignment(dsn, scheduled["id"].as_i64().unwrap()).await;
    assert_eq!(
        call(client, url, &a.token, extra.clone()).await.0,
        StatusCode::CONFLICT
    );
    let mut adjacent = extra.clone();
    adjacent["booking"]["start"] = (when + 60).into();
    adjacent["booking"]["request_id"] = format!("{:032x}", 412).into();
    let later = ok(client, url, &a.token, adjacent).await;
    ok(client, url, &a.token, set_limit(2)).await;
    let next = ok(client, url, &a.token, extra.clone()).await;
    assert_eq!(
        call(client, url, &a.token, set_limit(1)).await.0,
        StatusCode::CONFLICT
    );
    // Another team has spare quota but both route profiles point to the same credentials.
    assert_eq!(
        call(client, url, &b.token, booking(b, when, 60, 413))
            .await
            .0,
        StatusCode::CONFLICT
    );
    extra["booking"]["duration_secs"] = 59.into();
    assert_eq!(
        call(client, url, &a.token, extra).await.0,
        StatusCode::CONFLICT
    );
    for booked in [scheduled, later, next] {
        let cancel = json!({"operation":"stop_booking","id":booked["id"]});
        assert_eq!(
            ok(client, url, &a.token, cancel.clone()).await["state"],
            "cancelled"
        );
        assert_eq!(ok(client, url, &a.token, cancel).await["attempts"], 0);
    }
    let cal = json!({"operation":"calendar","room":room});
    let page = ok(client, url, &a.token, cal.clone()).await;
    let key = page["routes"][0]["actor_digest"].as_str().unwrap();
    let mut draft = new_room["draft"].clone();
    draft["rundown"]["presenters"][key] =
        json!({"voice":{"id":"deliberately-uninstalled-test-voice"}});
    let updated = ok(
        client,
        url,
        &a.token,
        json!({"operation":"update_room","id":room,"change":{"revision":1,"draft":draft}}),
    )
    .await;
    let mut unavailable = booking(a, 0, 60, 414);
    unavailable["booking"]["revision"] = updated["revision"].clone();
    unavailable["booking"]["room"] = room.into();
    unavailable["booking"]["route"] = route.into();
    let waiting = ok(client, url, &a.token, unavailable).await;
    assert_eq!(
        waiting["required_voice"],
        "deliberately-uninstalled-test-voice"
    );
    let observed = page["nodes"][0]["last_seen"].as_i64().unwrap();
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        let page = ok(client, url, &a.token, cal.clone()).await;
        let show = page["shows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == waiting["id"])
            .unwrap();
        assert_eq!(show["state"], "queued");
        assert_eq!(show["attempts"], 0);
        if page["nodes"][0]["last_seen"].as_i64().unwrap() >= observed + 2 {
            std::fs::write(dir.join("voice-admission.json"),serde_json::to_vec_pretty(&json!({
                "show":show["id"],"required_voice":show["required_voice"],"state":show["state"],"attempts":show["attempts"],
                "first_heartbeat":observed,"last_heartbeat":page["nodes"][0]["last_seen"],
                "reported_voices":page["nodes"][0]["hardware"]["voices"]
            })).unwrap()).unwrap();
            break;
        }
        assert!(Instant::now() < limit);
        sleep(Duration::from_millis(150)).await;
    }
    ok(
        client,
        url,
        &a.token,
        json!({"operation":"stop_booking","id":waiting["id"]}),
    )
    .await;
}
async fn wait_state(client: &Client, url: &str, f: &Fixture, id: &Value, state: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let body = ok(
            client,
            url,
            &f.token,
            json!({"operation":"calendar","room":f.room}),
        )
        .await;
        let show = body["shows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| &v["id"] == id)
            .unwrap();
        if show["state"] == state {
            return show.clone();
        }
        assert!(
            !matches!(
                show["state"].as_str(),
                Some("failed" | "interrupted" | "missed")
            ) && Instant::now() < deadline,
            "expected {state}, got {show}"
        );
        sleep(Duration::from_millis(250)).await;
    }
}
async fn wait_outputs(
    c: &Client,
    url: &str,
    f: &Fixture,
    id: &Value,
    previous: Option<i64>,
) -> Value {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let desk = ok(c, url, &f.token, json!({"operation":"console","id":id})).await;
        let targets = desk["delivery"].as_array().unwrap();
        if targets.len() == 2
            && targets
                .iter()
                .all(|d| d["state"] == "sending" && d["connection"].as_i64().is_some_and(|n| n > 0))
            && previous.is_none_or(|old| {
                targets
                    .iter()
                    .any(|d| d["destination"] == "out0" && d["connection"] != old)
            })
        {
            return desk;
        }
        assert!(
            Instant::now() < until,
            "destinations did not finish connecting: {targets:?}"
        );
        sleep(Duration::from_millis(200)).await;
    }
}
fn receivers(tools: &Path, dir: &Path, servers: &[String], prefix: &str) -> Vec<Service> {
    servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let log = std::fs::File::create(dir.join(format!("{prefix}-{i}.log"))).unwrap();
            Service(
                Command::new(tools.join("ffmpeg"))
                    .args([
                        "-nostdin",
                        "-v",
                        "warning",
                        "-listen",
                        "1",
                        "-i",
                        &format!("{s}/schedule-test"),
                        "-map",
                        "0:v:0",
                        "-map",
                        "0:a:0",
                        "-c",
                        "copy",
                        "-flush_packets",
                        "1",
                        "-f",
                        "flv",
                    ])
                    .arg(dir.join(format!("{prefix}-{i}.flv")))
                    .stderr(log)
                    .spawn()
                    .unwrap(),
            )
        })
        .collect()
}
pub(super) async fn verify(dsn: &str, tools: &Path, dir: &Path) {
    let evidence = std::env::var_os("ORANGE_TEST_SCHEDULE_EVIDENCE")
        .map(|p| PathBuf::from(p).join(format!("schedule-{}-{}", now(), std::process::id())));
    let dir = evidence.as_deref().unwrap_or(dir);
    if evidence.is_some() {
        std::fs::create_dir_all(dir).unwrap();
        eprintln!("Schedule captures: {}", dir.display());
    }
    let mut metrics = Vec::new();
    let (api, url) = start(dsn);
    let client = Client::builder().no_proxy().build().unwrap();
    let ports: Vec<_> = (0..4)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect();
    let backends: Vec<_> = ports.iter().map(|p| p.local_addr().unwrap()).collect();
    drop(ports);
    let mut sinks = receivers(tools, dir, &servers, "out");
    let mut meters = vec![];
    for addr in backends {
        meters.push(links::Link::new(addr).await);
    }
    let mut publish = meters
        .iter()
        .map(|m| format!("rtmp://{}/live", m.addr))
        .collect::<Vec<_>>();
    let mut gateways = vec![];
    if std::env::var_os("ORANGE_TEST_OPENSSL").is_some() {
        let private = tempfile::tempdir().unwrap();
        gateway::authority(private.path(), "team-root");
        let identity =
            gateway::identity(private.path(), "receiver", "localhost", "team-root", "91");
        let certs = std::sync::Arc::new([identity.clone(), identity.clone(), identity]);
        std::fs::copy(
            private.path().join("team-root.pem"),
            dir.join("team-root.pem"),
        )
        .unwrap();
        for i in [0, 2] {
            let proxy = gateway::Listener::open(&certs, meters[i].addr).await;
            publish[i] = proxy.server.clone();
            gateways.push(proxy);
        }
    }
    let mut a = fixture(dsn, &client, &url, dir, 1, &publish[..2]).await;
    let b = fixture(dsn, &client, &url, dir, 2, &publish[2..]).await;
    admission(dsn, &client, &url, dir, &a, &b).await;
    billing::budget(&client, &url, &a).await;
    let start_at = now() + 5;
    let book = booking(&a, start_at, 28, 1);
    let (s, replay) = tokio::join!(
        ok(&client, &url, &a.token, book.clone()),
        ok(&client, &url, &a.token, book.clone())
    );
    assert_eq!(s["id"], replay["id"]);
    assert_eq!(
        call(&client, &url, &a.token, booking(&a, start_at + 1, 6, 2))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let sb = ok(&client, &url, &b.token, booking(&b, start_at, 16, 3)).await;
    let outsider = json!({"operation":"stop_booking","id":s["id"]});
    assert_eq!(
        call(&client, &url, &b.token, outsider).await.0,
        StatusCode::NOT_FOUND
    );
    let silent = json!({"title":"下一场静音草稿","opening":"","rundown":{}});
    ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"update_room","id":a.room,"change":{"revision":1,"draft":silent}}),
    )
    .await;
    drop(api);
    let (_restored, url) = start(dsn);
    assert_eq!(ok(&client, &url, &a.token, book).await["id"], s["id"]);
    let (live_a, live_b) = tokio::join!(
        wait_state(&client, &url, &a, &s["id"], "sending"),
        wait_state(&client, &url, &b, &sb["id"], "sending")
    );
    assert_eq!(live_a["title"], "冻结节目1");
    assert_eq!(live_a["attempts"], 1);
    assert_eq!(live_b["attempts"], 1);
    tokio::join!(
        wait_outputs(&client, &url, &a, &s["id"], None),
        wait_outputs(&client, &url, &b, &sb["id"], None)
    );
    sleep(Duration::from_secs(5)).await;
    ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"stop_booking","id":s["id"]}),
    )
    .await;
    let (ended_a, ended_b) = tokio::join!(
        wait_state(&client, &url, &a, &s["id"], "ended"),
        wait_state(&client, &url, &b, &sb["id"], "ended")
    );
    assert_eq!(ended_a["sent"], true);
    assert_eq!(ended_b["sent"], true);
    for (i, sink) in sinks.iter_mut().enumerate() {
        let deadline = Instant::now() + Duration::from_secs(5);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "sender still connected");
            sleep(Duration::from_millis(60)).await;
        }
        let path = dir.join(format!("out-{i}.flv"));
        let probe = Command::new(tools.join("ffprobe"))
            .args([
                "-v",
                "error",
                "-count_packets",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let result: Value = serde_json::from_slice(&probe.stdout).unwrap();
        let streams = result["streams"].as_array().unwrap();
        let v = streams.iter().find(|s| s["codec_name"] == "h264").unwrap();
        assert_eq!(v["width"], if i % 2 == 0 { 1280 } else { 720 });
        assert!(
            v["nb_read_packets"]
                .as_str()
                .unwrap()
                .parse::<u32>()
                .unwrap()
                > 80
        );
        assert!(streams.iter().any(|s| s["codec_name"] == "aac"));
        let duration = result["format"]["duration"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        if i >= 2 {
            assert!(
                duration > 11. && duration < 19.,
                "scheduled stop: {duration}"
            );
        }
        let decoded = Command::new(tools.join("ffmpeg"))
            .args(["-v", "error", "-xerror", "-i"])
            .arg(&path)
            .args(["-map", "0:a:0", "-f", "s16le", "-"])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        let voiced = decoded
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|s| i16::from_le_bytes(**s).unsigned_abs() > 600)
            .count();
        assert!(voiced > 3000, "scheduled opening was silent");
        metrics.push(json!({"output":i,"video_packets":v["nb_read_packets"],"duration_secs":duration,"voiced_samples":voiced}));
        eprintln!(
            "RTMP {i}: {} video packets, {duration:.2}s, {voiced} decoded voiced samples",
            v["nb_read_packets"]
        );
    }
    assert_ne!(a.team, b.team);
    billing::normal(&client, &url, &a, &s["id"], &metrics[..2]).await;
    for meter in &meters {
        meter.reset();
    }
    let mut primary = receivers(tools, dir, &servers, "primary");
    let copy = json!({"title":"备用切换测试","opening":"这条开场消息只播一次。","rundown":{}});
    ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"update_room","id":a.room,"change":{"revision":2,"draft":copy}}),
    )
    .await;
    let mut pick = booking(&a, 0, 110, 22);
    let fox = assets::edition("1", "studio-fox");
    let duck = assets::edition("2", "orange-duck");
    let select = |rev: i64, p: &orange_avatar::Pack| json!({"operation":"choose_asset","id":a.room,"revision":rev,"digest":p.digest()});
    assert_eq!(
        assets::post(&client, &url, &a.token, &fox).await.status(),
        StatusCode::OK
    );
    let selected = ok(&client, &url, &a.token, select(3, &fox)).await;
    pick["booking"]["revision"] = selected["revision"].clone();
    nodes::prepare(&client, &url, &a, &b, dsn, dir).await;
    let first = ok(&client, &url, &a.token, pick).await;
    assert_eq!(first["asset_digest"], fox.digest());
    let live = wait_state(&client, &url, &a, &first["id"], "sending").await;
    let other = ok(&client, &url, &b.token, booking(&b, 0, 110, 22)).await;
    let contention = nodes::occupied(&client, &url, &a, &b, &first["id"], &other["id"]).await;
    wait_state(&client, &url, &b, &other["id"], "sending").await;
    tokio::join!(
        wait_outputs(&client, &url, &a, &first["id"], None),
        wait_outputs(&client, &url, &b, &other["id"], None)
    );
    let runner = live["runner"].as_str().unwrap();
    assert_eq!(
        assets::post(&client, &url, &a.token, &duck).await.status(),
        StatusCode::OK
    );
    ok(&client, &url, &a.token, select(4, &duck)).await;
    ok(&client, &url, &a.token, select(5, &fox)).await;
    assert_eq!(
        call(&client, &url, &a.token, select(5, &duck)).await.0,
        StatusCode::CONFLICT
    );
    ok(&client, &url, &a.token, select(6, &duck)).await;
    let owner = a
        ._agents
        .iter()
        .position(|p| runner.contains(&format!("-{}-", p.0.id())))
        .unwrap();
    assert_eq!(owner, 0, "only the shared node was eligible at booking");
    // A TLS target can join after the short opening. Send a new audible cue once
    // both receivers are connected, just as a director would during a viewer check.
    ok(&client,&url,&a.token,json!({"operation":"live_cue","id":first["id"],"generation":1,"request_id":format!("{:032x}",350),
        "cue":{"kind":"speak","text":"两路观看端现在都可以听到这段试播声音。"}})).await;
    sleep(Duration::from_secs(3)).await;
    let public_check = |generation: i32, connection: i64, nonce: u64, hash: String, sound: bool| {
        json!({"operation":"viewer_check","id":first["id"],"generation":generation,"check":{
        "request_id":format!("{nonce:032x}"),"destination":"out0","connection":connection,"receiver":"controlled_receiver","picture":true,"sound":sound,"evidence_sha256":hash}})
    };
    let first_control = ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"console","id":first["id"]}),
    )
    .await;
    let q: orange_program::output_minutes::Report =
        serde_json::from_value(first_control["output_quality"].clone()).unwrap();
    assert!(q.valid_after(&["out0".into(), "out1".into()], None));
    assert!(
        q.current
            .lanes
            .iter()
            .all(|t| t.queue_reads > 0 && t.bytes > 0 && t.frames > 0)
    );
    assert!(q.previous.is_none());
    assert!(
        first_control["resources"]["rss_bytes"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    let connection = |control: &Value| {
        control["delivery"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == "out0" && d["state"] == "sending")
            .unwrap()["connection"]
            .as_i64()
            .unwrap()
    };
    let seen = public_check(
        1,
        connection(&first_control),
        351,
        view_sample(tools, dir, "primary-0", true),
        true,
    );
    assert_eq!(
        call(&client, &url, &b.token, seen.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let reviewer = ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"invite","invite":{"name":"观看端运营","role":"operator"}}),
    )
    .await;
    let read = ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"invite","invite":{"name":"观看端只读","role":"viewer"}}),
    )
    .await;
    assert_eq!(
        call(&client, &url, read["token"].as_str().unwrap(), seen.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let operator = reviewer["token"].as_str().unwrap();
    let viewer = read["token"].as_str().unwrap();
    assert_eq!(
        call(
            &client,
            &url,
            &b.token,
            preview::ask(&first["id"], 1, "landscape", None)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &client,
            &url,
            "invalid",
            preview::ask(&first["id"], 1, "landscape", None)
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let mut desktop = preview::desktop(&url, viewer, a.room, &first["id"], dir);
    let cold = ok(
        &client,
        &url,
        &b.token,
        preview::ask(&other["id"], 1, "portrait", None),
    )
    .await;
    assert!(cold["jpeg"].is_null() && cold["sample_48k"].is_null());
    let (first_previews, other_previews) = tokio::join!(
        preview::frames(&client, &url, viewer, &first["id"], 1),
        preview::frames(&client, &url, &b.token, &other["id"], 1)
    );
    preview::revocation(&client, &url, &a.token, &first["id"]).await;
    let other_console = ok(
        &client,
        &url,
        &b.token,
        json!({"operation":"console","id":other["id"]}),
    )
    .await;
    if let Some(p) = &mut desktop {
        preview::desktop_ready(dir, p).await;
    }
    let observed = ok(&client, &url, operator, seen.clone()).await;
    assert_eq!(observed["observations"].as_array().unwrap().len(), 1);
    assert_eq!(
        ok(&client, &url, operator, seen.clone()).await["observations"],
        observed["observations"]
    );
    let mut conflict = seen.clone();
    conflict["check"]["sound"] = false.into();
    assert_eq!(
        call(&client, &url, operator, conflict).await.0,
        StatusCode::CONFLICT
    );
    let lost = Instant::now();
    drop(a._agents.remove(owner)); // Terminate only the supervisor represented by our own OS handle.
    if desktop.is_some() {
        std::fs::write(dir.join("desktop-preview-fault"), b"stopped").unwrap();
    }
    for sink in &mut primary[..2] {
        while sink.0.try_wait().unwrap().is_none() {
            assert!(lost.elapsed() < Duration::from_secs(9), "orphan publisher");
            sleep(Duration::from_millis(70)).await;
        }
    }
    let mut standby = receivers(tools, dir, &servers[..2], "standby");
    sleep(Duration::from_millis(3200)).await;
    let (status, expired) = call(
        &client,
        &url,
        viewer,
        preview::ask(&first["id"], 1, "landscape", None),
    )
    .await;
    assert!(
        status == StatusCode::CONFLICT
            || (status == StatusCode::OK && expired["data"]["sample_48k"].is_null())
    );
    loop {
        let cal = ok(
            &client,
            &url,
            &a.token,
            json!({"operation":"calendar","room":a.room}),
        )
        .await;
        let item = cal["shows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == first["id"])
            .unwrap();
        if item["attempts"] == 2 && item["state"] == "sending" {
            assert_ne!(item["runner"], runner);
            break;
        }
        assert!(
            lost.elapsed() < Duration::from_secs(65),
            "takeover timed out: {item}"
        );
        sleep(Duration::from_millis(220)).await;
    }
    let mut first_decode = None;
    while first_decode.is_none() {
        let frames = Command::new(tools.join("ffmpeg"))
            .args(["-v", "error", "-xerror", "-i"])
            .arg(dir.join("standby-0.flv"))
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
        if frames.status.success()
            && frames.stdout.len() == 64 * 36 * 3
            && frames.stdout.iter().max() > frames.stdout.iter().min()
        {
            first_decode = Some(lost.elapsed());
        }
        assert!(
            lost.elapsed() < Duration::from_secs(80),
            "backup not decodable"
        );
        sleep(Duration::from_millis(150)).await;
    }
    sleep(Duration::from_secs(2)).await;
    let next = ok(
        &client,
        &url,
        operator,
        json!({"operation":"console","id":first["id"]}),
    )
    .await;
    assert_eq!(next["generation"], 2);
    assert!(
        next["resources"]["rss_bytes"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    assert_eq!(
        call(
            &client,
            &url,
            viewer,
            preview::ask(&first["id"], 1, "landscape", None)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let standby_previews = preview::frames(&client, &url, viewer, &first["id"], 2).await;
    if let Some(mut p) = desktop {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(exit) = p.0.try_wait().unwrap() {
                assert!(exit.success(), "native preview failed: {exit}");
                break;
            }
            assert!(
                Instant::now() < end,
                "native viewer did not follow takeover"
            );
            sleep(Duration::from_millis(80)).await;
        }
    }
    assert!(next["observations"].as_array().unwrap().is_empty());
    let mut stale = seen;
    stale["check"]["request_id"] = format!("{:032x}", 352).into();
    assert_eq!(
        call(&client, &url, operator, stale).await.0,
        StatusCode::CONFLICT
    );
    let second = public_check(
        2,
        connection(&next),
        353,
        view_sample(tools, dir, "standby-0", false),
        false,
    );
    ok(&client, &url, operator, second).await;
    let takeover_nodes = nodes::inventory(&client, &url, &a).await;
    assert_eq!(
        nodes::named(&takeover_nodes, "spare-1")["active_show"],
        first["id"]
    );
    let restarted = nodes::start_worker(dsn, dir, 1, 0);
    assert_eq!(restarted.1, a.route);
    a._agents.push(restarted.0);
    let after_restart = nodes::inventory(&client, &url, &a).await;
    let rejoined = nodes::named(&after_restart, "shared-host");
    assert_eq!(rejoined["draining"], true);
    assert!(rejoined["active_show"].is_null());
    assert_eq!(rejoined["workers"].as_array().unwrap().len(), 1);
    assert_ne!(rejoined["workers"][0], live["runner"]);
    std::fs::write(
        dir.join("node-fleet.json"),
        serde_json::to_vec_pretty(&json!({
            "topology":"three logical node identities on one physical Windows machine",
            "capacity_check":contention,"takeover":takeover_nodes,"rejoined":after_restart,
            "takeover_decode_secs":first_decode.unwrap().as_secs_f64()
        }))
        .unwrap(),
    )
    .unwrap();
    let rollover = std::env::var("ORANGE_TEST_TEAM_ROLLOVER").as_deref() == Ok("1");
    for (f, id) in [(&a, &first["id"]), (&b, &other["id"])] {
        if f.team == b.team {
            // Keep the unaffected show under observation for at least
            // 31 seconds even when replacement takes much less time.
            let hold = if rollover { 65 } else { 31 };
            sleep(Duration::from_secs(hold).saturating_sub(lost.elapsed())).await;
            // Team B has stayed on air, but nobody has watched its programme for >30s.
            let idle = ok(
                &client,
                &url,
                &b.token,
                preview::ask(&other["id"], 1, "portrait", None),
            )
            .await;
            assert!(
                idle["sample_48k"].is_null() && idle["jpeg"].is_null(),
                "unwatched room kept producing thumbnails"
            );
        }
        ok(
            &client,
            &url,
            &f.token,
            json!({"operation":"stop_booking","id":id}),
        )
        .await;
        wait_state(&client, &url, f, id, "ended").await;
    }
    for process in standby.iter_mut().chain(primary[2..].iter_mut()) {
        let end = Instant::now() + Duration::from_secs(5);
        while process.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            sleep(Duration::from_millis(50)).await;
        }
    }
    assert_eq!(
        call(
            &client,
            &url,
            viewer,
            preview::ask(&first["id"], 2, "portrait", None)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let mut pictures = preview::compare(tools, dir, "primary", 0, &first_previews, &first_control);
    pictures.extend(preview::compare(
        tools,
        dir,
        "primary",
        2,
        &other_previews,
        &other_console,
    ));
    pictures.extend(preview::compare(
        tools,
        dir,
        "standby",
        0,
        &standby_previews,
        &next,
    ));
    std::fs::write(
        dir.join("remote-preview.json"),
        serde_json::to_vec_pretty(&json!({
            "topology":"single Windows machine, team API, independent workers and RTMP receivers",
            "show":first["id"],"receiver_comparisons":pictures
        }))
        .unwrap(),
    )
    .unwrap();
    let history = ok(
        &client,
        &url,
        &a.token,
        json!({"operation":"runs","id":first["id"]}),
    )
    .await;
    let legacy = history["attempts"].as_array().unwrap();
    assert!(legacy.iter().all(|run| {
        run["resources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m.get("graphics").is_none())
    }));
    let extended = client
        .post(&url)
        .bearer_auth(&a.token)
        .header(orange_program::resources::GRAPHICS_HEADER, "1")
        .json(&json!({"operation":"runs","id":first["id"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let runs = extended["data"]["attempts"].as_array().unwrap();
    assert_eq!(runs.len(), legacy.len());
    assert_eq!(
        call(
            &client,
            &url,
            &b.token,
            json!({"operation":"runs","id":first["id"]})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let mut resources = Vec::new();
    for run in runs {
        let values: Vec<orange_program::resources::Minute> =
            serde_json::from_value(run["resources"].clone()).unwrap();
        assert!(!values.is_empty() && values.iter().all(|v| v.valid() && v.samples > 0));
        assert!(
            values
                .iter()
                .any(|v| v.measured_ms > 0 && v.cpu_us > 0 && v.peak_rss_bytes.is_some())
        );
        assert!(values.windows(2).all(|m| m[0].minute < m[1].minute));
        resources.push(json!({"generation":run["generation"],"minutes":values}));
    }
    std::fs::write(
        dir.join("process-minutes.json"),
        serde_json::to_vec_pretty(&resources).unwrap(),
    )
    .unwrap();
    eprintln!("Team process minutes {}", json!(resources));
    for run in runs {
        let q = &run["output_quality"];
        assert!(q["minutes"].as_i64().unwrap() > 0);
        assert_eq!(q["missing"], 0);
        assert!(q["peak"].is_number());
    }
    assert_eq!(
        runs[1]["output_quality"]["open"], 1,
        "a killed runner cannot seal its minute"
    );
    assert_eq!(runs[0]["output_quality"]["open"], 0);
    let csv_url = format!("{url}/quality.csv");
    let fetch = |key: &str, show: &Value| {
        client
            .post(&csv_url)
            .bearer_auth(key)
            .header(orange_program::resources::GRAPHICS_HEADER, "1")
            .json(&json!({"show":show}))
            .send()
    };
    assert_eq!(
        fetch(&b.token, &first["id"]).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let mut quality_rows = vec![];
    for (team, show, name) in [
        (&a, &first["id"], "failed-over"),
        (&b, &other["id"], "healthy"),
    ] {
        let data = fetch(&team.token, show)
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let csv = String::from_utf8_lossy(&data);
        let audit = orange_program::output_minutes::audit::verify(data.as_ref()).unwrap();
        assert_eq!(audit.generations, if name == "healthy" { 1 } else { 2 });
        assert_eq!(audit.configured, 2);
        if rollover && name == "healthy" {
            assert!(audit.output_minutes >= 2 && audit.resource_minutes >= 2);
            assert_eq!(audit.missing_minutes, 0);
            assert_eq!(
                audit.skipped_frames + audit.lagged_packets + audit.retries,
                0
            );
        }
        assert_eq!(audit.open_minutes, if name == "healthy" { 0 } else { 1 });
        assert!(
            audit.min_send_fps.is_some()
                && audit.max_video_gap_ms.is_some()
                && audit.measured_ms > 0
        );
        for hidden in [
            "out0",
            "out1",
            "rtmp",
            "127.0.0.1",
            "试播",
            "private",
            &team.token,
        ] {
            assert!(!csv.contains(hidden));
        }
        std::fs::write(dir.join(format!("quality-{name}.csv")), &data).unwrap();
        let rows = csv::Reader::from_reader(data.as_ref())
            .deserialize::<std::collections::HashMap<String, String>>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        for generation in 1..=if name == "healthy" { 1 } else { 2 } {
            for target in 1..=2 {
                let mut frames = 0;
                let mut bytes = 0;
                let mut peak = 0;
                let mut reads = 0;
                for row in &rows {
                    assert_eq!(row["schedule"], show.to_string());
                    if row["generation"] == generation.to_string()
                        && row["destination"] == target.to_string()
                    {
                        frames += row["video_frames"].parse::<u64>().unwrap();
                        bytes += row["media_bytes"].parse::<u64>().unwrap();
                        reads += row["queue_reads"].parse::<u64>().unwrap();
                        peak = peak.max(row["queue_peak"].parse::<u64>().unwrap_or_default());
                    }
                }
                assert!(frames > 0 && bytes > 0 && reads >= frames);
                quality_rows.push(json!({"room":name,"generation":generation,"slot":target,"frames":frames,"bytes":bytes,"queue_peak":peak,"reads":reads}));
            }
        }
    }
    std::fs::write(
        dir.join("quality-samples.json"),
        serde_json::to_vec_pretty(&quality_rows).unwrap(),
    )
    .unwrap();
    eprintln!("Team output quality {}", json!(quality_rows));
    let seen = history["observations"].as_array().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0]["generation"], 2);
    assert_eq!(seen[0]["check"]["sound"], false);
    assert_eq!(seen[1]["generation"], 1);
    assert_eq!(seen[1]["check"]["sound"], true);
    assert_eq!(seen[1]["member"], reviewer["id"]);
    std::fs::write(
        dir.join("viewer-checks.json"),
        serde_json::to_vec_pretty(seen).unwrap(),
    )
    .unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1]["node_name"], "shared-host");
    assert_eq!(runs[0]["node_name"], "spare-1");
    assert_eq!(runs[1]["reason"], "lease_expired");
    let expiry = runs[1]["lease_wait_ms"].as_u64().unwrap();
    let startup = runs[0]["restart_ms"].as_u64().unwrap();
    assert!(
        (9000..20000).contains(&expiry),
        "unexpected lease expiry {expiry} ms"
    );
    assert!(startup < 20000, "unexpected startup {startup} ms");
    let links = meters
        .iter()
        .enumerate()
        .map(|(i, m)| m.summary(i))
        .collect::<Vec<_>>();
    eprintln!(
        "Lease wait {expiry} ms, restart report {startup} ms, links {}",
        json!(links)
    );
    assert_eq!(runs[0]["reason"], "ended");
    for i in 0..2 {
        let audio = Command::new(tools.join("ffmpeg"))
            .args(["-v", "error", "-xerror", "-i"])
            .arg(dir.join(format!("standby-{i}.flv")))
            .args(["-map", "0:a:0", "-f", "s16le", "-"])
            .output()
            .unwrap();
        assert!(audio.status.success() && audio.stdout.len() > 48000);
        assert!(
            audio
                .stdout
                .as_chunks::<2>()
                .0
                .iter()
                .all(|s| i16::from_le_bytes(*s).unsigned_abs() < 60),
            "standby replayed prior speech"
        );
    }
    for i in 2..4 {
        let probe = Command::new(tools.join("ffprobe"))
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=dts_time",
                "-of",
                "csv=p=0",
            ])
            .arg(dir.join(format!("primary-{i}.flv")))
            .output()
            .unwrap();
        let stamps: Vec<f64> = std::str::from_utf8(&probe.stdout)
            .unwrap()
            .lines()
            .map(|s| s.trim().parse().unwrap())
            .collect();
        assert!(
            probe.status.success() && stamps.len() > 750,
            "healthy receiver {i} decoded {} packets",
            stamps.len()
        );
        let row = quality_rows
            .iter()
            .find(|r| r["room"] == "healthy" && r["slot"] == i - 1)
            .unwrap();
        assert_eq!(
            row["frames"],
            stamps.len(),
            "minute totals differ from independent RTMP receiver {i}"
        );
        assert!(
            stamps
                .windows(2)
                .all(|s| (s[1] - s[0] - 0.040).abs() < 0.001)
        );
        eprintln!(
            "healthy receiver {i}: {} continuous video packets",
            stamps.len()
        );
    }
    std::fs::write(dir.join("result.json"),serde_json::to_vec_pretty(&json!({"publisher_links":links,"scheduled_outputs":metrics,
        "takeover_decode_secs":first_decode.unwrap().as_secs_f64(),"generations":runs,"topology":"two teams, two rooms, four loopback RTMP receivers, one Windows host"})).unwrap()).unwrap();
    eprintln!(
        "supervisor loss to first decoded standby frame: {:.2}s",
        first_decode.unwrap().as_secs_f64()
    );
    let mut pictures = vec![];
    for label in ["primary-0-observed.flv", "standby-0-observed.flv"] {
        pictures.push(assets::picture(
            tools,
            &dir.join(label),
            (320, 180),
            &fox,
            &duck,
        ));
    }
    for node in 0..2 {
        let cache = dir
            .join(format!("node-cache-1-{node}"))
            .join(a.team.to_string());
        assert_eq!(
            orange_avatar::Pack::from_directory(&cache.join(fox.digest()))
                .unwrap()
                .digest(),
            fox.digest()
        );
        let corrupt = cache.join(duck.digest());
        std::fs::create_dir_all(&corrupt).unwrap();
        std::fs::write(corrupt.join("character.json"), b"damaged entry").unwrap();
    }
    billing::reconcile(
        &client,
        &url,
        (&a, &b),
        &first["id"],
        billing::Capture {
            tools,
            dir,
            servers: &servers[..2],
            dsn,
        },
    )
    .await;
    pictures.push(assets::picture(
        tools,
        &dir.join("billing-1.flv"),
        (180, 320),
        &duck,
        &fox,
    ));
    std::fs::write(
        dir.join("asset-versions.json"),
        serde_json::to_vec_pretty(&json!({
            "topology":"two playout processes with separate caches on one Windows host",
            "frozen_show":first["id"],"next_revision":duck.digest(),"receiver_frames":pictures
        }))
        .unwrap(),
    )
    .unwrap();
    drop(_restored);
    billing::replay_checkpoints(dsn, dir).await;
    for gate in &gateways {
        use std::sync::atomic::Ordering;
        assert_eq!(*gate.mode.borrow(), 0);
        assert!(gate.media[0].load(Ordering::SeqCst) >= 2);
        assert!(gate.attempts[0].load(Ordering::SeqCst) >= gate.media[0].load(Ordering::SeqCst));
    }
    let (_restarted, url) = start(dsn);
    let csv = client
        .post(url.replace("/v1/team", "/v1/team/usage.csv"))
        .bearer_auth(&a.token)
        .json(&json!({"month":chrono::Utc::now().format("%Y-%m").to_string(),"room":a.room}))
        .send()
        .await
        .unwrap();
    assert!(csv.status().is_success());
    assert_eq!(
        csv.text().await.unwrap(),
        std::fs::read_to_string(dir.join("usage.csv")).unwrap()
    );
}
fn view_sample(tools: &Path, dir: &Path, receiver: &str, voiced: bool) -> String {
    use sha2::{Digest, Sha256};
    let sample = dir.join(format!("{receiver}-observed.flv"));
    let copied = Command::new(tools.join("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(dir.join(format!("{receiver}.flv")))
        .args(["-map", "0:v:0", "-map", "0:a:0", "-c", "copy", "-f", "flv"])
        .arg(&sample)
        .status()
        .unwrap();
    assert!(copied.success());
    let video = Command::new(tools.join("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(&sample)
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
    assert!(
        video.status.success()
            && video.stdout.len() == 64 * 36 * 3
            && video.stdout.iter().max() > video.stdout.iter().min()
    );
    let audio = Command::new(tools.join("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(&sample)
        .args(["-map", "0:a:0", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(audio.status.success() && audio.stdout.len() > 48000);
    assert_eq!(
        audio
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|v| i16::from_le_bytes(**v).unsigned_abs() > 600)
            .count()
            > 1000,
        voiced
    );
    format!("{:x}", Sha256::digest(std::fs::read(sample).unwrap()))
}
