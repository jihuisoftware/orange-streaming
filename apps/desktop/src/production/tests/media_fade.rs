//! Drive the real desk, then measure separate stream, recording and monitor
//! levels. Only a generated tone and loopback endpoints are used.
use super::*;
mod automatic_mix;
mod input_mute;
mod memory;
mod playlist;
mod silence;
mod take_mix;
use crate::relay::scenes::PlacementDesk;
use orange_program::{
    mix::media_fade::{Event, FULL, Outcome},
    monitor_feed::{Block, VERSION},
    scene::{Input, Scene, media::Clip},
};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::Path,
};

fn active(p: &Panel) -> &worker::Run {
    p.active.as_ref().unwrap()
}

fn source(dir: &Path) -> Deck {
    let wav = dir.join("tone.wav");
    let status =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=750:sample_rate=48000:duration=24",
                "-c:a",
                "pcm_s16le",
                "-n",
            ])
            .arg(&wav)
            .status()
            .unwrap();
    assert!(status.success());
    let mut clip = Clip::new(
        ImageStore::new(&background::root())
            .import_clip(&wav)
            .unwrap(),
    );
    clip.repeat = true;
    let mut deck = Deck::default();
    for (index, scene) in deck.scenes.iter_mut().enumerate() {
        *scene = Scene::new(index as u32 + 1, format!("Stage {}", index + 1));
        scene.background = if index == 0 {
            [180, 40, 32]
        } else {
            [20, 170, 30]
        };
        scene.add(Input::Media { clip: clip.clone() }).unwrap();
    }
    deck
}

fn ready(desk: &mut PlacementDesk) {
    let until = Instant::now() + Duration::from_secs(12);
    while desk.editor.ready().is_none() {
        desk.draw(vec![]);
        assert!(Instant::now() < until, "media did not load");
        thread::sleep(Duration::from_millis(20));
    }
}

fn subscribe(run: &worker::Run, session: &str) -> thread::JoinHandle<(u64, Vec<i16>)> {
    let (addr, token) = run.listener(session).unwrap();
    let mut socket = TcpStream::connect(addr).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let req =
        json!({"command":"monitor_feed","session_id":session,"token":token,"canvas":"landscape"});
    writeln!(socket, "{req}").unwrap();
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let header: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(header["monitor"], VERSION);
    thread::spawn(move || {
        let mut data = vec![];
        let mut start = None;
        while let Ok(block) = Block::read(&mut reader) {
            assert_eq!(
                block.sample,
                *start.get_or_insert(block.sample) + data.len() as u64
            );
            data.extend_from_slice(&block.pcm);
            assert!(data.len() < 48000 * 45);
        }
        (start.unwrap(), data)
    })
}

fn received(p: &Panel, n: u64) -> Event {
    let s = wait(active(p), |s| s["media_fade"]["last"]["revision"] == n);
    let e: Event = serde_json::from_value(s["media_fade"]["last"].clone()).unwrap();
    assert!(e.valid());
    e
}
fn send(p: &Panel, rev: u64, gate: u64, ms: u16, targets: Value) -> Value {
    let cmd = json!({"command":"media_fade","edit":{"revision":rev,"gate":gate,"fade_ms":ms,"targets":targets}});
    let response = active(p).fixture_command(cmd.clone()).unwrap();
    assert_eq!(response["media_fade_revision"], rev + 1);
    assert_eq!(active(p).fixture_command(cmd.clone()).unwrap(), response);
    cmd
}

fn measure(samples: &[i16], origin: u64, lane: usize, events: &[Event], resume: u64) -> Value {
    let rms = |time: u64| {
        let mid = (time - origin) as usize;
        let frame = &samples[mid - 1920..mid + 1920];
        (frame.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / frame.len() as f64).sqrt()
    };
    let base = rms(events[0].sample_48k - 12000);
    assert!(base > 1200., "low reference {lane} {base}");
    let mut rows = vec![];
    let mut worst = 0_f64;
    let mut check = |time: u64, expected: f64| {
        let seen = rms(time) / base;
        let err = (expected - seen).abs();
        worst = worst.max(err);
        assert!(
            err < 0.085,
            "lane {lane}, at {time}, expected {expected} measured {seen}"
        );
        rows.push([
            time,
            (expected * 10000.).round() as u64,
            (seen * 10000.).round() as u64,
        ]);
    };
    for (n, offsets) in [
        (0, &[200, 500, 800, 1250][..]),
        (1, &[400, 1600, 2540, 3180]),
        (2, &[400]),
        (4, &[250, 850]),
    ] {
        let e = events[n];
        let a = e.from[lane] as f64;
        let b = e.to[lane].unwrap_or(e.from[lane]) as f64;
        for &ms in offsets {
            let progress = (ms as f64 / f64::from(e.fade_ms)).min(1.);
            check(
                e.sample_48k + ms * 48,
                (a + (b - a) * progress) / f64::from(FULL),
            );
        }
    }
    check(events[3].sample_48k + 12000, 0.);
    check(
        resume + 14400,
        f64::from(events[3].from[lane]) / f64::from(FULL),
    );
    json!({"lane":lane,"origin_48k":origin,"samples":samples.len(),"base_rms":base,"max_error":worst,"points":rows})
}

fn check_file(file: &Path, origin: u64, lane: usize, events: &[Event], resume: u64) -> Value {
    measure_file(file, |pcm| measure(pcm, origin, lane, events, resume))
}

fn measure_file(file: &Path, measure_pcm: impl FnOnce(&[i16]) -> Value) -> Value {
    let audio =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
            .output()
            .unwrap();
    assert!(audio.status.success());
    let pcm = audio
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v))
        .collect::<Vec<_>>();
    let mut result = measure_pcm(&pcm);
    let probe =
        Command::new(path("FFMPEG_BIN").join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX)))
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "packet=pts_time",
                "-of",
                "json",
            ])
            .arg(file)
            .output()
            .unwrap();
    assert!(probe.status.success());
    let values: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let times = values["packets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["pts_time"].as_str().unwrap().parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert!(times.len() > 300);
    let max = times
        .iter()
        .enumerate()
        .map(|(i, t)| (t - times[0] - i as f64 * 1024. / 48000.).abs())
        .fold(0., f64::max);
    assert!(max < 0.002);
    result["aac_packets"] = times.len().into();
    result["max_time_error_us"] = ((max * 1_000_000.).round() as u64).into();
    result
}

fn run(rate: Rate) -> Value {
    let (dir, _, mut p) = prepare(&format!("media-fade-{}", rate.fps()));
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
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 700
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    let gate = before["standby"]["revision"].as_u64().unwrap();
    let monitor = subscribe(active(&p), session);
    thread::sleep(Duration::from_millis(500));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
        preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"])
    };
    for button in ["素材淡变", "推流淡出", "录像降至 25%"] {
        click(&mut p, &mut desk, button);
    }
    assert_eq!(active(&p).state().snapshot["media_fade"]["revision"], 0);
    click(&mut p, &mut desk, "应用素材淡变");
    let one = received(&p, 1);
    assert_eq!(one.to, [Some(0), Some(FULL / 4), None]);
    assert_eq!(one.fade_ms, 1000);
    assert!(
        active(&p)
            .fixture_command(
                json!({"command":"media_fade","edit":{"revision":0,"gate":gate,
        "fade_ms":0,"targets":{"stream":100}}})
            )
            .is_err()
    );
    desk.click("Stage 2");
    ready(&mut desk);
    click(&mut p, &mut desk, "预载预览素材");
    preload::ready(active(&p));
    thread::sleep(Duration::from_millis(1470));
    let retry = send(
        &p,
        1,
        gate,
        3000,
        json!({"stream":100,"recording":0,"monitor":25}),
    );
    let two = received(&p, 2);
    assert_eq!(two.from, [0, FULL / 4, FULL]);
    thread::sleep(Duration::from_millis(740));
    press(&mut p, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(active(&p), |s| {
        s["scene"]["version"] == 1 && s["scene"]["pending"] == false
    });
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    assert!(at > two.sample_48k && at < two.sample_48k + 3 * 48000);
    wait(active(&p), |s| {
        s["media_fade"]["lanes"][0]["remaining_ms"] == 0
    });
    thread::sleep(Duration::from_millis(430));
    send(
        &p,
        2,
        gate,
        3000,
        json!({"stream":25,"recording":100,"monitor":0}),
    );
    let three = received(&p, 3);
    assert_eq!(three.from, [FULL, 0, FULL / 4]);
    assert!(active(&p).fixture_command(retry).is_err());
    thread::sleep(Duration::from_millis(820));
    press(&mut p, &mut desk.editor, egui::Key::F6, true);
    let held = received(&p, 4);
    assert_eq!(held.outcome, Outcome::Held);
    let covered = wait(active(&p), |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false
    });
    assert!(
        held.sample_48k > three.sample_48k + 24000
            && held.sample_48k < three.sample_48k + 3 * 48000
    );
    assert_eq!(covered["standby"]["sample_48k"], held.sample_48k);
    thread::sleep(Duration::from_millis(640));
    active(&p).fixture_command(json!({"command":"set_standby","active":false,"expected":covered["standby"]["revision"],"scene_version":1})).unwrap();
    let returned = wait(active(&p), |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    let resume = returned["standby"]["sample_48k"].as_u64().unwrap();
    assert!(
        active(&p)
            .fixture_command(
                json!({"command":"media_fade","edit":{"revision":4,"gate":gate,
        "fade_ms":0,"targets":{"stream":100}}})
            )
            .is_err()
    );
    thread::sleep(Duration::from_millis(750));
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut desk.editor);
    let attached = wait(active(&p), |s| s["media_fade"]["revision"] == 4);
    assert_eq!(attached["session_id"], session);
    for i in 0..3 {
        assert_eq!(attached["media_fade"]["lanes"][i]["current"], held.from[i]);
    }
    for button in ["素材淡变", "三路还原", "半秒", "应用素材淡变"] {
        click(&mut p, &mut desk, button);
    }
    let last = received(&p, 5);
    assert_eq!(last.from, held.from);
    assert_eq!(last.fade_ms, 500);
    assert_eq!(last.to, [Some(FULL); 3]);
    thread::sleep(Duration::from_millis(1300));
    let done = active(&p).state().snapshot;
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
    let events = [one, two, three, held, last];
    let origin = |i: usize| {
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        check_file(&dir.join("wide.flv"), origin(0), 0, &events, resume),
        check_file(&dir.join("tall.flv"), origin(1), 0, &events, resume),
        check_file(&files[0], 0, 1, &events, resume),
        measure(&pcm, start, 2, &events, resume),
    ];
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
    let saved = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|v| v.get("media_fade").cloned())
        .map(|v| serde_json::from_value::<Event>(v).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(saved, events);
    json!({"fps":rate.fps(),"events":events,"outputs":outputs,"cut_48k":at,"resume_48k":resume,
        "export_matches":true,"same_connections":true,"reattached":true,"retry_deduplicated":true,
        "stale_gate_rejected":true,"stale_revision_rejected":true})
}

#[test]
#[ignore = "packaged scene worker, FFmpeg and two local receivers with a software monitor"]
fn media_fade_is_independent_per_bus_and_survives_reattachment() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Media fade evidence {}", run(rate));
    }
}
