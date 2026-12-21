use super::{
    pattern::{start_executable, wait_exit},
    profiles::{ID, config, finish, wait, worker},
    *,
};
use orange_program::{
    monitor_feed::Block,
    scene::{ImageStore, Input, Scene},
    video::{Profile, Rate, Resolution},
};
pub(super) fn switch(addr: &str, expected: u64, active: bool, scene: Option<u64>) -> Value {
    let cmd = json!({"command":"set_standby","session_id":ID,"active":active,"expected":expected,"scene_version":scene});
    for _ in 0..2 {
        let reply = admin(addr, cmd.clone());
        assert_eq!(reply["revision"], expected + 1, "{reply}");
    }
    let s = wait(addr, |s| {
        s["standby"]["revision"] == expected + 1 && s["standby"]["pending"] == false
    });
    assert_eq!(s["standby"]["active"], active);
    s
}
pub(super) fn evidence(name: &str) -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        let dir = PathBuf::from(base).join(format!(
            "standby-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        eprintln!("Standby evidence: {}", dir.display());
        dir
    })
}
fn sound(file: &Path) -> Vec<i16> {
    decode(file, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"])
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect()
}
pub(super) fn check(file: &Path, duration: u64) -> Value {
    check_cover(file, duration, false)
}
pub(super) fn check_cover(file: &Path, duration: u64, custom: bool) -> Value {
    let frames = packets(file, "v");
    let audio = packets(file, "a");
    assert!(
        frames
            .windows(2)
            .all(|w| (0.032..0.035).contains(&(seconds(&w[1]) - seconds(&w[0]))))
    );
    assert!(
        audio
            .windows(2)
            .all(|w| (0.020..0.023).contains(&(seconds(&w[1]) - seconds(&w[0]))))
    );
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            "scale=256:256:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pics = raw.as_chunks::<196608>().0;
    let start = pics.iter().position(|f| f[0] < 80).unwrap();
    let end = pics.iter().position(|f| f[1] > 110).unwrap();
    assert!(
        start > 20 && pics.len() - end > 20,
        "{} {start} {end}",
        pics.len()
    );
    assert_eq!((end - start) as u64, duration / 1600);
    assert!(pics[..start].iter().all(|p| p[0] > 160 && p[1] < 65));
    assert!(pics[end..].iter().all(|p| p[1] > 145 && p[0] < 80));
    if custom {
        // The centre of the synthetic clip goes red, green, red again
        // across its three-second loop. The blue surround must stay visible.
        assert!(end - start > 104);
        for (n, pic) in pics[start..end].iter().enumerate() {
            assert!(
                pic[0] < 50 && pic[1] < 65 && pic[2] > 130,
                "custom background at {n}: {:?}",
                &pic[..3]
            );
            let pos = (256 * 84 + 128) * 3;
            let rgb = &pic[pos..pos + 3];
            if (5..24).contains(&n) || (96..104).contains(&n) {
                assert!(rgb[0] > 160 && rgb[1] < 60, "loop red at {n}: {rgb:?}");
            } else if (42..83).contains(&n) {
                assert!(rgb[1] > 80 && rgb[0] < 70, "loop green at {n}: {rgb:?}");
            }
        }
    } else {
        for pic in &pics[start..end] {
            assert!(pic[0] < 40 && pic[1] < 50 && pic[2] < 65);
            let pixels = pic.as_chunks::<3>().0;
            assert!(pixels.iter().any(|p| p[0] > 185 && p[1] > 75 && p[2] < 115));
            assert!(pixels.iter().any(|p| p[2] > 140 && p[1] > 140));
        }
    }
    let pcm = sound(file);
    let peak = pcm[(start + 5) * 1600..(end - 5) * 1600]
        .iter()
        .map(|x| x.unsigned_abs())
        .max()
        .unwrap();
    assert!(peak <= 2, "{peak}");
    assert!(super::media::amplitude(&pcm, 9600, 500.) > 3400.);
    assert!(super::media::amplitude(&pcm, pcm.len() - 14400, 500.) > 3400.);
    json!({"frames":frames.len(),"aac":audio.len(),"start_frame":start,"end_frame":end,"middle_peak":peak})
}
#[test]
#[ignore = "Windows native encoders and two local FFmpeg receivers"]
fn emergency_covers_both_outputs_recording_and_monitor_until_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let data = root.join(crate::WORKER_PROFILE);
    let mut music = super::media::generate(&ImageStore::new(&data), root, "wav");
    music.repeat = true;
    let mut scene = Scene::new(1, "隐藏场景名".into());
    scene.background = [224, 30, 28];
    scene.add(Input::Media { clip: music }).unwrap();
    let spec = Profile {
        resolution: Resolution::P540,
        rate: Rate::Fps30,
        bitrate_kbps: 1450,
        encoder: None,
    };
    let mut cfg = config(root, &spec);
    cfg["mix"] = json!({});
    cfg["recording"]["container"] = "mp4".into();
    cfg["recording"]["canvas"] = "portrait".into();
    cfg["scene"] = json!(scene);
    cfg["standby"] = json!({"message":"节目稍后恢复"});
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("net{i}")));
    let (mut process, addr) = start_executable(
        &worker(),
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let (_, mut feed) = super::listening::subscribe(&addr, CONTROL_KEY, ID);
    let first = Block::read(&mut feed).unwrap().sample;
    let read = |i: u64, feed: &mut BufReader<TcpStream>| {
        let b = Block::read(feed).unwrap();
        assert_eq!(b.sample, first + 1920 * i);
        b
    };
    for i in 1..32 {
        assert!(
            read(i, &mut feed)
                .pcm
                .iter()
                .any(|v| v.unsigned_abs() > 1000)
        );
    }
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_standby","session_id":"old","expected":0,"active":true})
        )["error"],
        "stale session"
    );
    let on = switch(&addr, 0, true, None);
    let start = on["standby"]["sample_48k"].as_u64().unwrap();
    assert_eq!(on["mix"]["levels"]["mute_all"], false);
    for bus in ["stream", "recording", "monitor"] {
        assert_eq!(on["mix"]["outputs"][bus]["output"], 0);
    }
    scene.id = 2;
    scene.background = [26, 180, 74];
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":0,"scene":scene})
        )["accepted"],
        1
    );
    wait(&addr, |s| s["scene"]["version"] == 1);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_standby","expected":1,"active":false,"session_id":ID,"scene_version":0})
        )["error"],
        "standby scene changed"
    );
    let mut silent = 0;
    for i in 32..85 {
        let b = read(i, &mut feed);
        if b.sample + 1920 > start {
            assert!(b.pcm.iter().all(|v| *v == 0));
            silent += 1;
        }
    }
    assert!(silent >= 45);
    let off = switch(&addr, 1, false, Some(1));
    let end = off["standby"]["sample_48k"].as_u64().unwrap();
    for i in 85..118 {
        let b = read(i, &mut feed);
        if b.sample > end {
            assert!(b.pcm.iter().any(|v| v.unsigned_abs() > 1000));
        }
    }
    drop(feed);
    let path = finish(&mut process, &addr, root, &spec);
    let proof = evidence("dual");
    let mut report =
        json!({"enter":on["standby"],"exit":off["standby"],"silent_monitor_blocks":silent});
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let net = root.join(format!("net{i}.flv"));
        let name = ["landscape", "portrait"][i];
        report[name] = check(&net, end - start);
        if let Some(out) = &proof {
            std::fs::copy(net, out.join(format!("{name}.flv"))).unwrap();
        }
    }
    report["recording"] = check(&path, end - start);
    let mut diag = vec![];
    orange_sessions::export(&data, 1, ID, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for private in [
        "节目稍后恢复",
        "隐藏场景名",
        "127.0.0.1",
        "portrait.mp4",
        "rtmp://",
        root.to_str().unwrap(),
    ] {
        assert!(!diag.contains(private));
    }
    assert!(diag.contains("紧急备用") && diag.contains("恢复节目") && diag.contains("queue_peak"));
    eprintln!("{report}");
    if let Some(out) = proof {
        std::fs::write(out.join("diagnostics.jsonl"), diag).unwrap();
        std::fs::write(
            out.join("result.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        std::fs::copy(path, out.join("portrait.mp4")).unwrap();
    }
}
#[test]
#[ignore = "Windows native encoders and local Mandarin speech"]
fn mixed_speech_pauses_script_and_blocks_stale_host_commands() {
    let dir = tempfile::tempdir().unwrap();
    let spec = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let mut cfg = config(dir.path(), &spec);
    cfg["session"]["actor_key"] = "orange-duck".into();
    cfg["native"] = json!({"asset":{"source":"builtin","id":"orange-duck"},"name":"小橙","rundown":{"show_captions":true,"items":[{"kind":"product","title":"测试","text":"欢迎来到橙子直播间。今天我们一起看看如何制作一场简单的直播节目。"}]}});
    let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
    let cursor = |s: &Value| s["rundown"]["cursor_samples"].as_u64().unwrap_or(0);
    wait(&addr, |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > 76000
    });
    let on = switch(&addr, 0, true, None);
    let start = on["standby"]["sample_48k"].as_u64().unwrap();
    let old = json!({"command":"speak","session_id":ID,"request_id":"late","text":"过期播报"});
    assert_eq!(admin(&addr, old.clone())["error"], "on standby");
    let held = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() * 48 > start + 60000
    });
    assert_eq!(cursor(&held), cursor(&on));
    let off = switch(&addr, 1, false, None);
    assert_eq!(admin(&addr, old)["error"], "handoff changed");
    let end = off["standby"]["sample_48k"].as_u64().unwrap();
    wait(&addr, |s| cursor(s) > cursor(&on) + 67200);
    let path = finish(&mut process, &addr, dir.path(), &spec);
    let pcm = sound(&path);
    let silent = |slice: &[i16]| slice.iter().all(|v| v.unsigned_abs() <= 2);
    assert!(silent(&pcm[start as usize + 9600..end as usize - 9600]));
    assert!(!silent(&pcm[..start as usize]));
    assert!(!silent(&pcm[end as usize + 9600..]));
    if let Some(out) = evidence("speech") {
        std::fs::copy(path, out.join("speech.flv")).unwrap();
        std::fs::write(
            out.join("result.json"),
            serde_json::to_vec_pretty(
                &json!({"on":on["standby"],"off":off["standby"],"held_cursor":cursor(&held)}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "release avatar and media workers, independent FFmpeg decoder"]
fn renderer_restart_cannot_clear_manual_standby_handoff_or_mute() {
    restart_renderer(false);
}
#[cfg(windows)]
#[test]
#[ignore = "release avatar and media workers, custom cover and independent FFmpeg decode"]
fn renderer_restart_uses_frozen_scene_and_preserves_manual_cover() {
    restart_renderer(true);
}
#[cfg(windows)]
fn restart_renderer(custom: bool) {
    let dir = tempfile::tempdir().unwrap();
    let spec = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let mut cfg = config(dir.path(), &spec);
    if custom {
        let mut scene = Scene::new(3, "本地备用卡".into());
        scene.background = [26, 38, 185];
        cfg["local_backup"] = json!(scene);
    }
    cfg["mix"] = json!({});
    cfg["session"]["actor_key"] = "orange-duck".into();
    cfg["native"] = json!({"asset":{"source":"builtin","id":"orange-duck"},"name":"小橙"});
    let exe = worker();
    let (mut process, addr) = start_executable(&exe, dir.path(), json!([]), cfg);
    let live = wait(&addr, |s| {
        s["programme"]["renderer_pid"].is_number()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 800
    });
    let pid = live["programme"]["renderer_pid"].as_u64().unwrap();
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_handoff","session_id":ID,"expected":0,"human":true})
        )["revision"],
        1
    );
    wait(&addr, |s| s["handoff"]["pending"] == false);
    stop_test_renderer(pid as u32, &exe.with_file_name("orange-avatar-worker.exe"));
    let lost = wait(&addr, |s| s["standby"]["fallback"] == true);
    assert_eq!(lost["standby"]["active"], false);
    let held = switch(&addr, 0, true, None);
    assert_eq!(held["standby"]["fallback"], true);
    let levels = orange_program::mix::Levels {
        mute_all: true,
        ..Default::default()
    };
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_levels","session_id":ID,"expected":0,"levels":levels})
        )["version"],
        1
    );
    let back = wait(&addr, |s| {
        s["standby"]["fallback"] == false
            && s["programme"]["renderer_pid"]
                .as_u64()
                .is_some_and(|v| v != pid)
    });
    assert_eq!(back["standby"]["active"], true);
    let at = back["standby"]["sample_48k"].as_u64().unwrap();
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48 > at + 24000
    });
    let off = switch(&addr, 1, false, None);
    assert_eq!(off["handoff"]["human"], true);
    assert_eq!(off["mix"]["levels"]["mute_all"], true);
    let start = lost["standby"]["sample_48k"].as_u64().unwrap();
    let end = off["standby"]["sample_48k"].as_u64().unwrap();
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) * 48 > end + 34000
    });
    let file = finish(&mut process, &addr, dir.path(), &spec);
    let raw = decode(
        &file,
        &[
            "-an",
            "-vf",
            "scale=128:128:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pics = raw.as_chunks::<49152>().0;
    let begin = (start / 1920) as usize;
    let finish = (end / 1920) as usize;
    let paused = |frame: &[u8; 49152]| {
        if custom {
            return frame
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] < 60 && p[1] < 70 && p[2] > 140);
        }
        frame[0] < 40
            && frame[1] < 50
            && frame[2] < 65
            && frame
                .as_chunks::<3>()
                .0
                .iter()
                .any(|p| p[0] > 200 && p[1] > 100 && p[2] < 110)
    };
    assert!(pics[begin..finish].iter().all(paused));
    assert!(!paused(&pics[begin - 1]) && !paused(&pics[finish]));
    if let Some(out) = evidence(if custom { "custom-restart" } else { "restart" }) {
        std::fs::copy(file, out.join("restart.flv")).unwrap();
        std::fs::write(out.join("result.json"),serde_json::to_vec_pretty(&json!({"lost":lost["standby"],"locked":held["standby"],"recovered":back["standby"],"returned":off["standby"],"slate_frames":finish-begin,"human":off["handoff"]["human"],"mute_all":off["mix"]["levels"]["mute_all"]})).unwrap()).unwrap();
    }
}
