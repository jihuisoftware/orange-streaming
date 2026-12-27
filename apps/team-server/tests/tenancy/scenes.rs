use super::*;
#[cfg(windows)]
#[path = "device.rs"]
mod device;
#[path = "orphan.rs"]
mod orphan;
#[path = "scene_resume.rs"]
pub(crate) mod resume;
use orange_program::{
    scene::{ImageStore, Input, Scene, capture::Kind, media::Clip},
    team::SCENE_MIME,
};
use sha2::{Digest, Sha256};
const SAMPLE: &[u8] = include_bytes!("../../../../assets/templates/OrangeLive.orange-scene");
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
async fn send(c: &Client, url: &str, key: &str, data: &[u8], hash: &str) -> reqwest::Response {
    c.post(format!("{url}/scenes/{hash}"))
        .bearer_auth(key)
        .header("content-type", SCENE_MIME)
        .body(data.to_vec())
        .send()
        .await
        .unwrap()
}
async fn get(c: &Client, url: &str, key: &str, hash: &str) -> reqwest::Response {
    c.get(format!("{url}/scenes/{hash}"))
        .bearer_auth(key)
        .send()
        .await
        .unwrap()
}
pub(super) async fn publish(c: &Client, url: &str, key: &str, data: &[u8]) -> String {
    let hash = digest(data);
    let r = send(c, url, key, data, &hash).await;
    assert_eq!(r.status(), StatusCode::OK);
    let metadata = r.json::<Value>().await.unwrap();
    assert_eq!(metadata["digest"], hash);
    assert_eq!(metadata["bytes"], data.len());
    hash
}
pub(super) fn pack(scene: &Scene, store: &ImageStore) -> Vec<u8> {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("demo.orange-scene");
    store.export_scene(scene, &file).unwrap();
    std::fs::read(file).unwrap()
}
pub(crate) async fn isolation(c: &Client, url: &str, op: &str, read: &str, other: &str) -> String {
    let root = tempfile::tempdir().unwrap();
    let store = ImageStore::new(root.path());
    let mut scene = Scene::new(1, "跨块校验".into());
    let wav = root.path().join("private-name.wav");
    let n = 48000u32 * 2 * 15;
    let mut data = b"RIFF".to_vec();
    data.extend((n + 36).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(48000u32.to_le_bytes());
    data.extend(96000u32.to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend(n.to_le_bytes());
    data.resize(n as usize + 44, 0);
    std::fs::write(&wav, data).unwrap();
    scene
        .add(Input::Media {
            clip: Clip::new(store.import_clip(&wav).unwrap()),
        })
        .unwrap();
    scene
        .add(Input::Capture {
            source: Kind::Camera,
            target: None,
            stretch: false,
            standby_on_loss: true,
        })
        .unwrap();
    let data = pack(&scene, &store);
    assert!(data.len() > 1024 * 1024);
    let hash = digest(&data);
    resume::transfer(c, url, op, read, other, &hash, &data).await;
    // Old full-body clients can still repeat the same publication.
    assert_eq!(publish(c, url, op, &data).await, hash);
    assert_eq!(
        send(c, url, read, b"invalid", &hash).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        get(c, url, other, &hash).await.status(),
        StatusCode::NOT_FOUND
    );
    let download = get(c, url, read, &hash).await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(download.bytes().await.unwrap().as_ref(), data.as_slice());
    let list = ok(c, url, read, json!({"operation":"scenes"})).await;
    assert_eq!(list["versions"].as_array().unwrap().len(), 1);
    assert_eq!(list["versions"][0]["needs_capture"], true);
    assert!(!list.to_string().contains("private-name"));
    let room = ok(c, url, read, json!({"operation":"workspace"})).await["rooms"][0].clone();
    let choose = json!({"operation":"choose_scenes","id":room["id"],"revision":room["revision"],"scene":hash,"backup":null});
    assert_eq!(
        call(c, url, read, choose.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, op, choose).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send(c, url, op, SAMPLE, &hash).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut damaged = SAMPLE.to_vec();
    damaged.pop();
    assert_eq!(
        send(c, url, op, &damaged, &digest(&damaged)).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    hash
}
pub(crate) async fn restored(c: &Client, url: &str, read: &str, revoked: &str, hash: &str) {
    let reply = get(c, url, read, hash).await;
    assert_eq!(reply.status(), StatusCode::OK);
    resume::after_restore(c, url, read, revoked, hash).await;
    assert_eq!(digest(&reply.bytes().await.unwrap()), hash);
    assert_eq!(
        get(c, url, revoked, hash).await.status(),
        StatusCode::UNAUTHORIZED
    );
}
pub(super) async fn end(receivers: &mut [Service]) {
    let until = Instant::now() + Duration::from_secs(12);
    for s in receivers {
        while s.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "receiver failed to exit");
            sleep(Duration::from_millis(100)).await;
        }
    }
}
pub(super) fn decode(tools: &Path, path: &Path, args: &[&str]) -> Vec<u8> {
    let result = Command::new(tools.join("ffmpeg"))
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(path)
        .args(args)
        .arg("-")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}
pub(super) async fn switch(
    c: &Client,
    url: &str,
    f: &Fixture,
    id: &Value,
    generation: i32,
    expected: u64,
    backup: bool,
) -> Value {
    let request = json!({"operation":"live_cue","generation":generation,"id":id,"request_id":format!("{:032x}",1000+generation as u64*100+expected),
        "cue":{"kind":"switch_scene","expected":expected,"backup":backup}});
    let first = ok(c, url, &f.token, request.clone()).await;
    let receipt = first["requests"][0]["id"].clone();
    assert_eq!(
        ok(c, url, &f.token, request.clone()).await["requests"][0]["id"],
        receipt
    );
    let mut stale = request;
    stale["request_id"] = json!(format!(
        "{:032x}",
        2000 + generation as u64 * 100 + expected
    ));
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let state = ok(c, url, &f.token, json!({"operation":"console","id":id})).await;
        let current = &state["scene_control"];
        if current["receipt"] == receipt && current["pending"] == false {
            assert_eq!(state["requests"][0]["state"], "accepted");
            assert_eq!(current["backup"], backup);
            assert_eq!(current["revision"], expected + 1);
            assert!(current["sample_48k"].as_u64().unwrap().is_multiple_of(1920));
            assert_eq!(call(c, url, &f.token, stale).await.0, StatusCode::CONFLICT);
            for d in state["delivery"].as_array().unwrap() {
                let old = first["delivery"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|a| a["destination"] == d["destination"])
                    .unwrap();
                assert_eq!(old["connection"], d["connection"]);
                assert_eq!(d["state"], "sending");
                assert_eq!(d["source_origin_ms"], 0);
            }
            return current.clone();
        }
        assert!(Instant::now() < until, "{state}");
        sleep(Duration::from_millis(100)).await;
    }
}

fn frames(tools: &Path, file: &Path, mode: &str) -> usize {
    switched_frames(tools, file, mode, &[])
}
fn switched_frames(tools: &Path, file: &Path, mode: &str, changes: &[&Value]) -> usize {
    let stamps = Command::new(tools.join("ffprobe"))
        .args([
            "-v",
            "error",
            "-select_streams",
            "v",
            "-show_entries",
            "packet=dts_time",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(stamps.status.success());
    let pts = String::from_utf8(stamps.stdout)
        .unwrap()
        .lines()
        .map(|v| v.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert!(pts.windows(2).all(|w| (w[1] - w[0] - 0.04).abs() < 0.001));
    let bytes = decode(
        tools,
        file,
        &[
            "-an",
            "-vf",
            "scale=100:100:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pics = bytes.as_chunks::<30000>().0;
    assert!(pics.len() > 25, "{} {}", file.display(), pics.len());
    assert_eq!(pts.len(), pics.len());
    let mut covered = mode == "backup";
    let mut count = 0;
    for (i, pic) in pics.iter().enumerate() {
        if let Some(next) = changes.get(count)
            && i as u64 * 1920 == next["sample_48k"].as_u64().unwrap()
        {
            covered = next["backup"].as_bool().unwrap();
            count += 1;
        }
        let pixels = pic.as_chunks::<3>().0;
        if covered && mode == "default" {
            assert!(pixels[0][0] < 45 && pixels[0][1] < 65 && pixels[0][2] < 80);
            assert!(pixels.iter().any(|p| p[0] > 190 && p[1] > 85 && p[2] < 115));
        } else if covered {
            assert!(pixels.iter().all(|p| p[0] < 85 && p[1] > 150 && p[2] < 130));
        } else if matches!(mode, "primary" | "backup" | "default") {
            let orange = pixels
                .iter()
                .filter(|p| p[0] > 185 && p[1] > 100 && p[2] < 135)
                .count();
            assert!(orange > 150, "{orange}");
            assert!(pixels.iter().all(|p| p[1] < 190 || p[0] > 80 || p[2] > 80));
        } else {
            assert!(
                pixels
                    .iter()
                    .any(|p| p[0] > 210 && p[1] > 130 && p[2] < 140)
            );
        }
    }
    assert_eq!(count, changes.len());
    let sound = decode(
        tools,
        file,
        &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"],
    );
    let peak = sound
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p).unsigned_abs())
        .max()
        .unwrap();
    if mode == "host" {
        assert!(peak > 1000, "{peak}");
        if let [enter, exit] = changes {
            let pcm = sound.as_chunks::<2>().0;
            let at = enter["sample_48k"].as_u64().unwrap() as usize;
            let end = exit["sample_48k"].as_u64().unwrap() as usize;
            let power = |slice: &[[u8; 2]]| {
                slice
                    .iter()
                    .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                    .max()
                    .unwrap()
            };
            assert!(power(&pcm[..at]) > 500);
            assert!(power(&pcm[at + 9600..end - 9600]) <= 2);
            assert!(power(&pcm[end + 9600..]) > 500);
        }
    } else {
        assert!(peak <= 2, "{peak}");
    }
    pics.len()
}
pub(crate) async fn verify(dsn: &str, c: &Client, url: &str, tmp: &Path, tools: &Path) {
    let root = std::env::var_os("ORANGE_TEST_SCHEDULE_EVIDENCE")
        .map(|s| PathBuf::from(s).join(format!("team-scenes-{}-{}", now(), std::process::id())))
        .unwrap_or_else(|| tmp.join("proof"));
    std::fs::create_dir_all(&root).unwrap();
    eprintln!("Team scenes evidence: {}", root.display());
    orphan::verify(dsn, c, url, tmp, tools, &root).await;
    #[cfg(windows)]
    if let Some(binary) = std::env::var_os("ORANGE_TEST_CAPTURE_NODE") {
        device::check(dsn, c, url, tmp, tools, &root, &binary).await;
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks = receivers(tools, &root, &servers, "primary");
    let mut f = fixture(dsn, c, url, tmp, 19, &servers).await;
    let mut report = json!({});
    let cal = ok(
        c,
        url,
        &f.token,
        json!({"operation":"calendar","room":f.room}),
    )
    .await;
    assert_eq!(cal["routes"][0]["scene_ready"], true);
    assert_eq!(cal["routes"][0]["needs_source"], true);
    assert!(cal["routes"][0]["actor_digest"].is_null());
    assert_eq!(
        call(c, url, &f.token, booking(&f, 0, 15, 198)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    report["without_default_actor"] = true.into();
    let main = publish(c, url, &f.token, SAMPLE).await;
    let store = ImageStore::new(tmp);
    let mut scene = Scene::new(1, "静音备用".into());
    scene.add(Input::Pattern).unwrap();
    scene.tone = true;
    scene.add(Input::Solid { rgb: [34, 185, 72] }).unwrap();
    let backup = publish(c, url, &f.token, &pack(&scene, &store)).await;
    let choose = |revision, scene: Option<&str>, backup: Option<&str>| json!({"operation":"choose_scenes","id":f.room,"revision":revision,"scene":scene,"backup":backup});
    let chosen = ok(c, url, &f.token, choose(1, Some(&main), Some(&backup))).await;
    assert_eq!(chosen["revision"], 2);
    assert_eq!(chosen["scene"]["digest"], main);
    assert_eq!(
        call(c, url, &f.token, choose(1, None, None)).await.0,
        StatusCode::CONFLICT
    );
    let mut request = booking(&f, now() + 3, 105, 199);
    request["booking"]["revision"] = 2.into();
    let mut candidate = request["booking"].clone();
    candidate.as_object_mut().unwrap().remove("request_id");
    let check = json!({"operation":"check_booking","check":candidate});
    let before: orange_program::team::preflight::Report =
        serde_json::from_value(ok(c, url, &f.token, check.clone()).await).unwrap();
    assert!(before.issues.is_empty() && !before.presenter && before.ready_workers() > 0);
    assert_eq!(before.primary_complete, Some(true));
    assert_eq!(before.backup_complete, Some(true));
    assert_eq!(before.outputs, 2);
    report["preflight"] = json!({"idle_workers":before.ready_workers(),"logical_nodes":before.ready_nodes(),
        "primary_complete":before.primary_complete,"backup_complete":before.backup_complete,"outputs":before.outputs});
    let frozen = ok(c, url, &f.token, request.clone()).await;
    let id = &frozen["id"];
    assert_eq!(frozen["scene_digest"], main);
    assert_eq!(frozen["backup_digest"], backup);
    assert_eq!(frozen["required_voice"], Value::Null);
    // Simulate a previously registered worker whose protocol predates portable
    // scenes. The transaction is rolled back in this disposable database.
    let (mut db, driver) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let pump = tokio::spawn(driver);
    {
        let tx = db.transaction().await.unwrap();
        let registration = tx
            .query_one(
                "SELECT node,runner FROM os_node_workers WHERE route=$1 LIMIT 1",
                &[&f.route],
            )
            .await
            .unwrap();
        let node: i64 = registration.get(0);
        let runner: String = registration.get(1);
        tx.execute(
            "UPDATE os_node_workers SET scene_protocol=0 WHERE route=$1 AND node=$2 AND runner=$3",
            &[&f.route, &node, &runner],
        )
        .await
        .unwrap();
        let err = tx
            .execute(
                "UPDATE os_schedules SET attempts=attempts+1,node=$2,runner=$3 WHERE id=$1",
                &[&id.as_i64().unwrap(), &node, &runner],
            )
            .await
            .unwrap_err();
        assert_eq!(
            err.as_db_error().unwrap().message(),
            "playout worker requires scene support"
        );
        tx.rollback().await.unwrap();
        report["old_worker_blocked"] = true.into();
    }
    let cleared = ok(c, url, &f.token, choose(2, None, None)).await;
    assert_eq!(cleared["revision"], 3);
    assert_eq!(call(c, url, &f.token, check).await.0, StatusCode::CONFLICT);
    assert_eq!(ok(c, url, &f.token, request).await["id"], *id);
    let live = wait_state(c, url, &f, id, "sending").await;
    assert_eq!(live["scene_output"], "primary", "{live}");
    assert_eq!(live["scene_host"], false);
    assert_eq!(call(c,url,&f.token,json!({"operation":"live_cue","id":id,"generation":1,"request_id":"b".repeat(32),"cue":{"kind":"speak","text":"不能发给普通场景"}})).await.0,StatusCode::UNPROCESSABLE_ENTITY);
    wait_outputs(c, url, &f, id, None).await;
    let full = preview::frames(c, url, &f.token, id, 1).await;
    report["primary_preview_samples"] = json!(full.map(|p| p["sample_48k"].clone()));
    let to_backup = switch(c, url, &f, id, 1, 0, true).await;
    sleep(Duration::from_secs(1)).await;
    let to_main = switch(c, url, &f, id, 1, 1, false).await;
    sleep(Duration::from_secs(2)).await;
    report["manual"] = json!([to_backup, to_main]);
    let runner = live["runner"].as_str().unwrap();
    let owner = f
        ._agents
        .iter()
        .position(|a| runner.contains(&format!("-{}-", a.0.id())))
        .unwrap();
    let lost = Instant::now();
    drop(f._agents.remove(owner));
    end(&mut sinks).await;
    let (mut spare, pictures) = recovery::listeners(tools, &root, &servers, "backup");
    for i in 0..2 {
        report[format!("primary_{i}")] = switched_frames(
            tools,
            &root.join(format!("primary-{i}.flv")),
            "primary",
            &[&to_backup, &to_main],
        )
        .into();
    }
    let recovery = loop {
        let cal = ok(
            c,
            url,
            &f.token,
            json!({"operation":"calendar","room":f.room}),
        )
        .await;
        let current = &cal["shows"][0];
        if current["attempts"] == 2 && current["state"] == "sending" {
            break current.clone();
        }
        assert!(lost.elapsed() < Duration::from_secs(80), "{current}");
        sleep(Duration::from_millis(300)).await;
    };
    assert_eq!(recovery["scene_output"], "backup");
    assert_ne!(recovery["runner"], live["runner"]);
    assert_eq!(recovery["backup_digest"], backup);
    report["observed_sending_after_ms"] = json!(lost.elapsed().as_millis());
    report["owner_exit_to_decoded_ms"] = recovery::decoded(lost, pictures).await;
    let marks = recovery::recognize(c, url, &f.token, id, 2, "lease_expired").await;
    report["lease_expiry_to_report"] = marks.clone();
    let safety = preview::frames(c, url, &f.token, id, 2).await;
    report["backup_preview_samples"] = json!(safety.map(|p| p["sample_48k"].clone()));
    assert_ne!(
        call(c, url, &f.token, preview::ask(id, 1, "landscape", None))
            .await
            .0,
        StatusCode::OK
    );
    let late = json!({"operation":"live_cue","generation":1,"id":id,"request_id":"f".repeat(32),"cue":{"kind":"switch_scene","expected":0,"backup":false}});
    assert_eq!(call(c, url, &f.token, late).await.0, StatusCode::CONFLICT);
    let returned = switch(c, url, &f, id, 2, 0, false).await;
    report["return_after_takeover"] = returned.clone();
    sleep(Duration::from_secs(3)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":id}),
    )
    .await;
    wait_state(c, url, &f, id, "ended").await;
    end(&mut spare).await;
    let history = ok(c, url, &f.token, json!({"operation":"runs","id":id})).await;
    recovery::archived(&history["attempts"][0], "lease_expired", &marks);
    assert_eq!(
        history["attempts"][0]["scene_changes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        history["attempts"][1]["scene_changes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        history["attempts"][0]["scene_changes"][0]["sample_48k"],
        returned["sample_48k"]
    );
    for i in 0..2 {
        report[format!("backup_{i}")] = switched_frames(
            tools,
            &root.join(format!("backup-{i}.flv")),
            "backup",
            &[&returned],
        )
        .into();
    }
    let actor = assets::edition("19", "orange-duck");
    assert!(
        assets::post(c, url, &f.token, &actor)
            .await
            .status()
            .is_success()
    );
    let mut mixed = Scene::new(2, "透明形象".into());
    mixed.background = [32, 66, 140];
    mixed
        .add(Input::Avatar {
            digest: actor.digest(),
        })
        .unwrap();
    let hosted = publish(c, url, &f.token, &pack(&mixed, &store)).await;
    ok(c, url, &f.token, choose(3, Some(&hosted), Some(&backup))).await;
    let mut booking = booking(&f, 0, 25, 200);
    booking["booking"]["revision"] = 4.into();
    assert_eq!(
        call(c, url, &f.token, booking.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let updated = ok(
        c,
        url,
        &f.token,
        json!({"operation":"choose_asset","id":f.room,"revision":4,"digest":actor.digest()}),
    )
    .await;
    booking["booking"]["revision"] = updated["revision"].clone();
    let mut hosts = receivers(tools, &root, &servers, "host");
    let second = ok(c, url, &f.token, booking).await;
    let active = wait_state(c, url, &f, &second["id"], "sending").await;
    assert_eq!(active["scene_output"], "primary", "{active}");
    wait_outputs(c, url, &f, &second["id"], None).await;
    sleep(Duration::from_millis(2200)).await;
    let mute = switch(c, url, &f, &second["id"], 1, 0, true).await;
    let mut say = json!({"operation":"live_cue","generation":1,"id":second["id"],"request_id":"c".repeat(32),"cue":{"kind":"speak","text":"现在恢复主场景，欢迎回来。"}});
    assert_eq!(
        call(c, url, &f.token, say.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    sleep(Duration::from_millis(1200)).await;
    let resume = switch(c, url, &f, &second["id"], 1, 1, false).await;
    say["request_id"] = "d".repeat(32).into();
    ok(c, url, &f.token, say).await;
    report["host_switch"] = json!([mute, resume]);
    sleep(Duration::from_secs(4)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":second["id"]}),
    )
    .await;
    wait_state(c, url, &f, &second["id"], "ended").await;
    end(&mut hosts).await;
    for i in 0..2 {
        report[format!("host_{i}")] = switched_frames(
            tools,
            &root.join(format!("host-{i}.flv")),
            "host",
            &[&mute, &resume],
        )
        .into();
    }
    let simple = ok(
        c,
        url,
        &f.token,
        choose(updated["revision"].as_i64().unwrap(), Some(&main), None),
    )
    .await;
    let mut defaults = receivers(tools, &root, &servers, "default");
    let mut req = super::booking(&f, 0, 30, 202);
    req["booking"]["revision"] = simple["revision"].clone();
    let plain = ok(c, url, &f.token, req).await;
    let code = &plain["id"];
    wait_state(c, url, &f, code, "sending").await;
    wait_outputs(c, url, &f, code, None).await;
    let viewer = ok(
        c,
        url,
        &f.token,
        json!({"operation":"invite","invite":{"name":"场景审看","role":"viewer"}}),
    )
    .await;
    let deny = json!({"operation":"live_cue","id":code,"generation":1,"request_id":"1".repeat(32),"cue":{"kind":"switch_scene","expected":0,"backup":true}});
    assert_eq!(
        call(c, url, viewer["token"].as_str().unwrap(), deny)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    sleep(Duration::from_secs(1)).await;
    let slate = switch(c, url, &f, code, 1, 0, true).await;
    assert_eq!(slate["custom_backup"], false);
    assert_eq!(
        wait_state(c, url, &f, code, "sending").await["scene_output"],
        "slate"
    );
    sleep(Duration::from_secs(1)).await;
    let resume = switch(c, url, &f, code, 1, 1, false).await;
    report["default_switch"] = json!([slate, resume]);
    sleep(Duration::from_secs(2)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":code}),
    )
    .await;
    wait_state(c, url, &f, code, "ended").await;
    end(&mut defaults).await;
    for i in 0..2 {
        report[format!("default_{i}")] = switched_frames(
            tools,
            &root.join(format!("default-{i}.flv")),
            "default",
            &[&slate, &resume],
        )
        .into();
    }
    // Damage only the primary payload in the isolated, disposable test DB.
    let revision = simple["revision"].as_i64().unwrap();
    let selected = ok(
        c,
        url,
        &f.token,
        choose(revision, Some(&main), Some(&backup)),
    )
    .await;
    assert_eq!(db.execute("UPDATE os_scene_chunks SET payload=set_byte(payload,0,0) WHERE team=$1 AND digest=$2 AND part=0",&[&f.team,&main]).await.unwrap(),1);
    let mut safe = receivers(tools, &root, &servers, "damaged");
    let mut request = super::booking(&f, 0, 20, 201);
    request["booking"]["revision"] = selected["revision"].clone();
    let third = ok(c, url, &f.token, request).await;
    let output = wait_state(c, url, &f, &third["id"], "sending").await;
    assert_eq!(output["scene_output"], "backup");
    assert_eq!(output["attempts"], 1);
    let recover = json!({"operation":"live_cue","id":third["id"],"generation":1,"request_id":"1".repeat(32),"cue":{"kind":"switch_scene","expected":0,"backup":false}});
    assert_eq!(
        call(c, url, &f.token, recover).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    sleep(Duration::from_secs(3)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":third["id"]}),
    )
    .await;
    wait_state(c, url, &f, &third["id"], "ended").await;
    end(&mut safe).await;
    for i in 0..2 {
        report[format!("damaged_{i}")] =
            frames(tools, &root.join(format!("damaged-{i}.flv")), "backup").into();
    }
    let charge = ok(
        c,
        url,
        &f.token,
        json!({"operation":"usage_detail","id":id}),
    )
    .await;
    let generations = charge["generations"].as_array().unwrap();
    assert_eq!(generations.len(), 2, "{charge}");
    assert!(
        generations.iter().all(|g| g["sample"]["programme_frames"]
            .as_i64()
            .is_some_and(|n| n > 25)),
        "{generations:?}"
    );
    report["metered_frames"] = json!(
        generations
            .iter()
            .map(|g| g["sample"]["programme_frames"].clone())
            .collect::<Vec<_>>()
    );
    report["metered_generations"] = json!(generations.len());
    drop(db);
    pump.await.unwrap().unwrap();
    report["primary"] = main.into();
    report["backup"] = backup.into();
    report["hosted"] = hosted.into();
    report["generations"] = recovery["attempts"].clone();
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    eprintln!("Scene playout report: {report}");
}
