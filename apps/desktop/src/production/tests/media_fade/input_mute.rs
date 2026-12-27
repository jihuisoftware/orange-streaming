//! Hotkey and pointer input in the actual studio, using a generated
//! programme bed instead of opening a physical device.
use super::*;
use orange_program::mix::input_mute::{Event as Mark, Input as Port, Outcome as ResultKind};

fn change(p: &Panel, revision: u64, expected: Port, muted: bool) -> Mark {
    let s = wait(active(p), |s| {
        s["mix"]["input_mute"]["last"]["revision"] == revision
    });
    let event: Mark = serde_json::from_value(s["mix"]["input_mute"]["last"].clone()).unwrap();
    assert!(event.valid());
    assert_eq!(event.input, expected);
    assert_eq!(
        event.outcome,
        if muted {
            ResultKind::Muted
        } else {
            ResultKind::Released
        }
    );
    assert!(event.sample_48k < s["mix"]["input_mute"]["through_48k"].as_u64().unwrap());
    event
}
fn verify(pcm: &[i16], origin: u64, events: &[Mark]) -> Value {
    let rms = events
        .iter()
        .map(|e| {
            let centre = (e.sample_48k - origin) as usize;
            let data = &pcm[centre - 1920..centre + 1920];
            let rms = (data.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / 3840.).sqrt();
            assert!(
                (2650.0..3100.0).contains(&rms),
                "programme bed changed near {}: {rms}",
                e.sample_48k
            );
            rms.round() as u32
        })
        .collect::<Vec<_>>();
    json!({"rms":rms,"samples":pcm.len()})
}
fn trial(rate: Rate) -> Value {
    let (dir, _, mut p) = prepare(&format!("input-lock-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let mut desk = PlacementDesk::with_deck(&background::root(), source(&dir));
    ready(&mut desk);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    p.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    p.profile.rate = rate;
    p.open = true;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut p, &desk.editor);
    let before = wait(active(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 850
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    let monitor = subscribe(active(&p), session);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
        preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"])
    };
    thread::sleep(Duration::from_millis(500));
    p.open = false;
    press(&mut p, &mut desk.editor, egui::Key::F3, true);
    assert!(p.open);
    let first = change(&p, 1, Port::Both, true);
    assert!(first.locks.holds(Port::Both));
    click(&mut p, &mut desk, "解除麦克风静音锁…");
    click(&mut p, &mut desk, "保持锁定");
    let stale = active(&p).state().snapshot;
    let mix = stale["mix"]["version"].as_u64().unwrap();
    let gate = stale["standby"]["revision"].as_u64().unwrap();
    let release = json!({"command":"input_mute","edit":{"action":"release","input":"microphone",
        "revision":1,"gate":gate,"mix":mix,"through_48k":stale["mix"]["input_mute"]["through_48k"]}});
    click(&mut p, &mut desk, "应用调音台参数");
    wait(active(&p), |s| s["mix"]["applied_version"] == mix + 1);
    assert!(active(&p).fixture_command(release.clone()).is_err());
    press(&mut p, &mut desk.editor, egui::Key::F6, true);
    let covered = wait(active(&p), |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false
    });
    let mut covered_edit = release.clone();
    covered_edit["edit"]["gate"] = covered["standby"]["revision"].clone();
    covered_edit["edit"]["mix"] = (mix + 1).into();
    assert!(active(&p).fixture_command(covered_edit).is_err());
    click(&mut p, &mut desk, "退出静音备用…");
    click(&mut p, &mut desk, "确认恢复画面和声音");
    let returned = wait(active(&p), |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    assert_eq!(returned["mix"]["input_mute"]["last"]["revision"], 1);
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut desk.editor);
    let attached = wait(active(&p), |s| {
        s["mix"]["input_mute"]["last"]["revision"] == 1
    });
    assert_eq!(attached["session_id"], session);
    assert_eq!(
        attached["mix"]["input_mute"]["last"]["locks"],
        json!({"microphone":true,"system":true})
    );
    thread::sleep(Duration::from_millis(600));
    let unlock = |p: &mut Panel, desk: &mut PlacementDesk, name: &str| {
        click(p, desk, &format!("解除{name}静音锁…"));
        click(p, desk, &format!("确认解除{name}静音锁"));
    };
    unlock(&mut p, &mut desk, "麦克风");
    let two = change(&p, 2, Port::Microphone, false);
    assert!(two.locks.system && !two.locks.microphone);
    click(&mut p, &mut desk, "锁定麦克风静音");
    let three = change(&p, 3, Port::Microphone, true);
    unlock(&mut p, &mut desk, "系统声");
    let four = change(&p, 4, Port::System, false);
    assert!(four.locks.microphone && !four.locks.system);
    press(&mut p, &mut desk.editor, egui::Key::F3, true);
    let five = change(&p, 5, Port::Both, true);
    assert!(five.locks.holds(Port::Both));
    let events = [first, two, three, four, five];
    let done = wait(active(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 7800
            && s["mix"]["input_mute"]["through_48k"]
                .as_u64()
                .is_some_and(|t| t > five.sample_48k + 28800)
    });
    assert_eq!(done["mix"]["levels"], before["mix"]["levels"]);
    assert_eq!(done["mix"]["version"], mix + 1);
    for i in 0..2 {
        assert_eq!(
            before["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let (start, pcm) = monitor.join().unwrap();
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        measure_file(&dir.join("wide.flv"), |v| verify(v, origin(0), &events)),
        measure_file(&dir.join("tall.flv"), |v| verify(v, origin(1), &events)),
        measure_file(&files[0], |v| verify(v, 0, &events)),
        verify(&pcm, start, &events),
    ];
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
    let saved = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|v| v.get("input_mute").cloned())
        .map(|v| serde_json::from_value::<Mark>(v).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(saved, events);
    json!({"fps":rate.fps(),"events":events,"outputs":outputs,"export_matches":true,
        "standby_rejected":true,"stale_mix_rejected":true,"reattached":true,"connections_kept":true,"levels_unchanged":true})
}
#[test]
#[ignore = "packaged worker and FFmpeg with two local receivers and a software listener"]
fn input_mute_buttons_and_shortcut_preserve_media_and_reattach() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Input mute desk evidence {}", trial(rate));
    }
}
