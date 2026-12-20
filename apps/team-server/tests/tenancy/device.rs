//! Real loopback playout using a single test-owned window on the bound node.
//! No user devices, API-supplied handles or alternate window enumeration.
use super::*;
use std::io::Write;

async fn observe(
    c: &Client,
    url: &str,
    f: &Fixture,
    id: &Value,
    revision: u64,
    blocked: bool,
) -> Value {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let desk = ok(c, url, &f.token, json!({"operation":"console","id":id})).await;
        assert!(!desk.to_string().contains("OrangeTestSurface"));
        let sc = &desk["scene_control"];
        if sc["pending"] == false
            && sc["revision"] == revision
            && sc["backup"] == true
            && sc["blocked_by"].is_object() == blocked
            && sc["sample_48k"].is_number()
        {
            return sc.clone();
        }
        assert!(
            Instant::now() < until,
            "waiting for revision {revision}, got {sc}"
        );
        sleep(Duration::from_millis(100)).await;
    }
}

fn verify_capture(tools: &Path, file: &Path, changes: &[u64]) -> usize {
    let raw = decode(
        tools,
        file,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=neighbor",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let (frames, rest) = raw.as_chunks::<768>();
    assert!(rest.is_empty() && frames.len() > 25);
    let mut live = false;
    let mut k = 0;
    for (i, frame) in frames.iter().enumerate() {
        if changes.get(k) == Some(&(i as u64 * 1920)) {
            live = !live;
            k += 1;
        }
        let [r, g, b] = frame.as_chunks::<3>().0[136];
        assert!(
            if live {
                r > 175 && g < 80 && b < 85
            } else {
                r < 85 && g > 148 && b < 120
            },
            "{} frame {i} live={live} rgb={r},{g},{b}",
            file.display()
        );
    }
    assert_eq!(k, changes.len());
    let bytes = decode(
        tools,
        file,
        &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"],
    );
    let sound = bytes.as_chunks::<2>().0;
    let peak = |from: u64, to: u64| {
        sound[from as usize..to as usize]
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .max()
            .unwrap()
    };
    let mut start = 0;
    for (i, at) in changes
        .iter()
        .copied()
        .chain([sound.len() as u64])
        .enumerate()
    {
        assert!(at > start + 19200);
        let n = peak(start + 9600, at - 9600);
        if i % 2 == 0 {
            assert!(n < 3, "backup leaked sound {n}");
        } else {
            assert!(n > 1000, "programme tone missing {n}");
        }
        start = at;
    }
    frames.len()
}

pub(super) async fn check(
    dsn: &str,
    c: &Client,
    url: &str,
    tmp: &Path,
    tools: &Path,
    root: &Path,
    binary: &OsStr,
) {
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let f = fixture(dsn, c, url, tmp, 31, &servers).await;
    let store = ImageStore::new(tmp);
    let mut scene = Scene::new(1, "本机测试窗口".into());
    scene.add(Input::Pattern).unwrap();
    scene.tone = true;
    let layer = scene
        .add(Input::Capture {
            source: Kind::Window,
            target: None,
            stretch: true,
            standby_on_loss: false,
        })
        .unwrap();
    let digest = publish(c, url, &f.token, &pack(&scene, &store)).await;
    let mut spare = Scene::new(2, "静音保护".into());
    spare.add(Input::Solid { rgb: [34, 185, 72] }).unwrap();
    let backup = publish(c, url, &f.token, &pack(&spare, &store)).await;
    let select = json!({"operation":"choose_scenes","id":f.room,"revision":1,"scene":digest,"backup":backup});
    assert_eq!(
        call(c, url, &f.token, select.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut local = Service(
        Command::new(binary)
            .args([
                "playout::binding::tests::fixture_worker",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env("ORANGE_DATABASE_URL", dsn)
            .env("ORANGE_TEST_NODE_SCENE", &digest)
            .env("ORANGE_TEST_NODE_PROFILE", tmp.join("room-31.json"))
            .env("ORANGE_NODE_ID", "capture-fixture")
            .env("ORANGE_OUTPUT_TEST", "schedule-test")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let cal_req = json!({"operation":"calendar","room":f.room});
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            local.0.try_wait().unwrap().is_none(),
            "fixture process ended"
        );
        let cal = ok(c, url, &f.token, cal_req.clone()).await;
        assert!(!cal.to_string().contains("OrangeTestSurface"));
        if cal["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["bound_scenes"][0] == digest)
        {
            break;
        }
        assert!(Instant::now() < until, "capture process did not register");
        sleep(Duration::from_millis(150)).await;
    }
    assert_eq!(ok(c, url, &f.token, select).await["revision"], 2);
    let invalid = json!({"operation":"choose_scenes","id":f.room,"revision":2,"scene":backup,"backup":digest});
    assert_eq!(
        call(c, url, &f.token, invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut sinks = receivers(tools, root, &servers, "bound");
    let mut request = booking(&f, 0, 150, 311);
    request["booking"]["revision"] = json!(2);
    let scheduled = ok(c, url, &f.token, request).await;
    let id = &scheduled["id"];
    let shown = wait_state(c, url, &f, id, "sending").await;
    assert!(
        shown["runner"]
            .as_str()
            .unwrap()
            .contains(&format!("-{}-", local.0.id()))
    );
    wait_outputs(c, url, &f, id, None).await;
    let standby = observe(c, url, &f, id, 0, false).await;
    assert_eq!(standby["custom_backup"], true);
    sleep(Duration::from_millis(1350)).await;
    let start = switch(c, url, &f, id, 1, 0, false).await;
    sleep(Duration::from_millis(1400)).await;
    writeln!(local.0.stdin.as_mut().unwrap(), "hide").unwrap();
    let loss = observe(c, url, &f, id, 2, true).await;
    assert_eq!(loss["blocked_by"]["layer"], layer);
    assert_eq!(loss["blocked_by"]["source"], "window");
    assert!(loss["receipt"].is_null());
    let premature = json!({"operation":"live_cue","generation":1,"id":id,"request_id":"a".repeat(32),"cue":{"kind":"switch_scene","expected":2,"backup":false}});
    assert_eq!(
        call(c, url, &f.token, premature).await.0,
        StatusCode::CONFLICT
    );
    writeln!(local.0.stdin.as_mut().unwrap(), "show").unwrap();
    let restored = observe(c, url, &f, id, 2, false).await;
    assert_eq!(restored["sample_48k"], loss["sample_48k"]);
    sleep(Duration::from_millis(900)).await;
    let resume = switch(c, url, &f, id, 1, 2, false).await;
    sleep(Duration::from_millis(1400)).await;
    // Lose the only worker which can access the dedicated window. An
    // ungranted replacement must only ever publish the frozen backup.
    let before = Instant::now();
    drop(local);
    end(&mut sinks).await;
    let mut next = receivers(tools, root, &servers, "unbound");
    let times = [&start, &loss, &resume].map(|s| s["sample_48k"].as_u64().unwrap());
    let counts =
        [0, 1].map(|i| verify_capture(tools, &root.join(format!("bound-{i}.flv")), &times));
    let takeover = loop {
        let cal = ok(c, url, &f.token, cal_req.clone()).await;
        let s = &cal["shows"][0];
        if s["state"] == "sending" && s["attempts"] == 2 {
            break s.clone();
        }
        assert!(
            before.elapsed() < Duration::from_secs(80),
            "no backup takeover {s}"
        );
        sleep(Duration::from_millis(250)).await;
    };
    let elapsed = before.elapsed().as_millis();
    assert_ne!(shown["runner"], takeover["runner"]);
    assert_eq!(takeover["scene_output"], "backup");
    let console = wait_outputs(c, url, &f, id, None).await;
    assert!(console["scene_control"].is_null());
    sleep(Duration::from_secs(2)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":id}),
    )
    .await;
    wait_state(c, url, &f, id, "ended").await;
    end(&mut next).await;
    let backups =
        [0, 1].map(|i| verify_capture(tools, &root.join(format!("unbound-{i}.flv")), &[]));
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"changes_48k":times,"bound_frames":counts,
        "unbound_frames":backups,"takeover_ms":elapsed,"blocked_early_return":true,"unbound_output":"backup"});
    eprintln!("Node capture {report}");
    std::fs::write(
        root.join("node-capture.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}
