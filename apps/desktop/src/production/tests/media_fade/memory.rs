//! Use a generated tone and a private on-air mix to distinguish a recalled
//! route change from a simple change in the source volume.
use super::*;
use orange_program::mix::{Levels, memory::Receipt};

fn verify(pcm: &[i16], origin: u64, marks: [u64; 3], recording: bool) -> Value {
    let mut rms = vec![];
    for (mark, audible) in marks.into_iter().zip([false, true, false]) {
        let start = (mark - origin) as usize + 12_000;
        let data = &pcm[start..start + 24_000];
        let value = (data.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / data.len() as f64)
            .sqrt()
            .round() as u64;
        let expected = if audible {
            2900
        } else if recording {
            1450
        } else {
            0
        };
        assert!(
            value.abs_diff(expected) < if expected == 0 { 4 } else { 180 },
            "unexpected RMS {value} at {mark}"
        );
        rms.push(value);
    }
    json!({"rms":rms,"samples":pcm.len()})
}

#[derive(Debug, PartialEq)]
pub(super) enum Mode {
    Standalone,
    Manual,
    Automatic,
}

pub(super) fn trial(rate: Rate, mode: Mode) -> Value {
    let linked = mode != Mode::Standalone;
    let (dir, _, mut p) = prepare(&format!("mix-memory-{mode:?}-{}", rate.fps()));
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
    let stable = |p: &Panel, revision: u64, mix: u64| {
        wait(active(p), |v| {
            v["mix"]["memory"]["revision"] == revision
                && v["mix"]["memory"]["ready"] == true
                && v["mix"]["applied_version"] == mix
        })
    };
    let gate = before["standby"]["revision"].as_u64().unwrap();
    let v = before["mix"]["version"].as_u64().unwrap();
    let initial: Levels = serde_json::from_value(before["mix"]["levels"].clone()).unwrap();
    click(&mut p, &mut desk, "本场混音记忆");
    click(&mut p, &mut desk, "保存到混音 A");
    stable(&p, 1, v);
    let mut alternate = initial;
    alternate.programme.percent = 50;
    alternate.routes.stream.programme = false;
    alternate.routes.monitor.programme = false;
    active(&p)
        .fixture_command(json!({"command":"set_levels","expected":v,"levels":alternate}))
        .unwrap();
    let first = stable(&p, 1, v + 1);
    click(&mut p, &mut desk, "保存到混音 B");
    stable(&p, 2, v + 1);
    let old = json!({"command":"mix_memory","edit":{"slot":"A","action":"recall","revision":2,"mix":v+1,"gate":gate,"locks":0}});
    click(&mut p, &mut desk, "调用 A…");
    press(&mut p, &mut desk.editor, egui::Key::F3, true);
    let locked = wait(active(&p), |s| {
        s["mix"]["input_mute"]["last"]["revision"] == 1
    });
    assert_eq!(locked["mix"]["levels"], json!(alternate));
    assert!(active(&p).fixture_command(old.clone()).is_err());
    thread::sleep(Duration::from_millis(1600));
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut desk.editor);
    let restored = stable(&p, 2, v + 1);
    assert_eq!(restored["session_id"], session);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
        preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"])
    };
    if mode == Mode::Automatic {
        automatic_mix::arm(&mut p, &mut desk, &ctx, "Stage 2", "A");
        background::detach(&mut p);
        drop(p);
        thread::sleep(Duration::from_millis(10400));
        p = background::reopen(&mut desk.editor);
    } else if linked {
        take_mix::switch(&mut p, &mut desk, &ctx, "Stage 2", "A");
    } else {
        for label in ["本场混音记忆", "调用 A…"] {
            click(&mut p, &mut desk, label);
        }
        assert_eq!(active(&p).state().snapshot["mix"]["version"], v + 1);
        click(&mut p, &mut desk, "确认调用 A");
    }
    let second = stable(&p, 3, v + 2);
    assert_eq!(second["mix"]["levels"], json!(initial));
    thread::sleep(Duration::from_millis(1650));
    if linked {
        if mode == Mode::Automatic {
            automatic_mix::arm(&mut p, &mut desk, &ctx, "Stage 1", "B");
            click(&mut p, &mut desk, "暂停切场倒计时");
            wait(active(&p), |s| {
                s["scene"]["automatic"]["event"]["delay_change"]["paused"] == true
            });
            click(&mut p, &mut desk, "立即切入已安排场景");
        } else {
            take_mix::switch(&mut p, &mut desk, &ctx, "Stage 1", "B");
        }
        click(&mut p, &mut desk, "本场混音记忆");
    } else {
        for label in ["调用 B…", "确认调用 B"] {
            click(&mut p, &mut desk, label);
        }
    }
    let third = stable(&p, 4, v + 3);
    assert_eq!(third["mix"]["levels"], json!(alternate));
    assert_eq!(
        third["mix"]["input_mute"]["last"]["locks"],
        json!({"microphone":true,"system":true})
    );
    for label in ["清除 A…", "确认清除 A"] {
        click(&mut p, &mut desk, label);
    }
    let done = stable(&p, 5, v + 3);
    assert!(done["mix"]["memory"]["slots"][0].is_null());
    assert_eq!(done["recording"]["run"], before["recording"]["run"]);
    let marks = [&first, &second, &third].map(|s| s["mix"]["applied_sample"].as_u64().unwrap());
    if linked {
        for (index, state) in [&second, &third].into_iter().enumerate() {
            assert_eq!(state["scene"]["version"], index + 1);
            assert_eq!(
                state["scene"]["mix_take"]["start_sample_48k"],
                marks[index + 1]
            );
            assert_eq!(state["scene"]["mix_take"]["slot"], ["A", "B"][index]);
        }
        wait(active(&p), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 7100
        });
    }
    thread::sleep(Duration::from_millis(1750));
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
        measure_file(&dir.join("wide.flv"), |v| {
            verify(v, origin(0), marks, false)
        }),
        measure_file(&dir.join("tall.flv"), |v| {
            verify(v, origin(1), marks, false)
        }),
        measure_file(&files[0], |v| verify(v, 0, marks, true)),
        verify(&pcm, start, marks, false),
    ];
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
    let records = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|v| v.get("mix_memory").cloned())
        .map(|v| serde_json::from_value::<Receipt>(v).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 5);
    for (i, e) in records.iter().enumerate() {
        assert!(e.valid());
        assert_eq!(e.revision, i as u64 + 1);
    }
    let schedules = (mode == Mode::Automatic).then(|| automatic_mix::history(&log, marks));
    let video = linked.then(|| {
        // The software monitor is not AAC encoded. Verify the raw samples
        // on both sides of the cut before checking the encoded files.
        let [on, off] = [marks[1], marks[2]].map(|t| (t - start) as usize);
        let peak = |block: &[i16]| block.iter().map(|x| x.unsigned_abs()).max().unwrap();
        assert_eq!(peak(&pcm[on - 512..on]), 0);
        assert!(peak(&pcm[on..on + 512]) > 3000);
        assert!(peak(&pcm[off - 512..off]) > 3000);
        assert_eq!(peak(&pcm[off..off + 512]), 0);
        assert_eq!(records[2].through_48k, marks[1]);
        assert_eq!(records[3].through_48k, marks[2]);
        [
            take_mix::check_frames(&dir.join("wide.flv"), rate, origin(0), marks),
            take_mix::check_frames(&dir.join("tall.flv"), rate, origin(1), marks),
            take_mix::check_frames(&files[0], rate, 0, marks),
        ]
    });
    json!({"schedules":schedules, "video":video, "fps":rate.fps(),"records":records,"marks":marks,"outputs":outputs,"reattached":true,"locks_preserved":true,"stale_edit_denied":true,"connections_kept":true})
}

#[test]
#[ignore = "packaged worker, local RTMP receivers, FFmpeg and software monitor"]
fn session_mix_memories_restore_three_buses_after_handoff() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Mix memory evidence {}", trial(rate, Mode::Standalone));
    }
}
