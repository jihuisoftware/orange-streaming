//! Drive the independent desk and the real authenticated worker. No public
//! destination, camera, microphone, user draft or model is involved.
use super::*;
mod clock;
use orange_program::scene::{
    Input, Scene,
    automation::{Request, Trigger},
    media::{Clip, Transport},
    transition::Transition,
};
use orange_program::video::Rate;
use std::path::Path;

fn run(panel: &Panel) -> &worker::Run {
    panel.active.as_ref().unwrap()
}

fn arm(
    p: &Panel,
    s: &Value,
    scene: &Scene,
    trigger: Trigger,
    transition: Transition,
) -> (String, Value) {
    let r = run(p);
    let slot = nonce().unwrap();
    let live = &s["scene"];
    let request = Request {
        expected: live["version"].as_u64().unwrap(),
        gate: s["standby"]["revision"].as_u64().unwrap(),
        prior: live["automatic"]["event"]["revision"].as_u64().unwrap_or(0),
        trigger,
        transition,
    };
    let response = r
        .fixture_command(
            json!({"command":"preload_scene","slot":slot,"expected":request.expected,
        "gate":request.gate,"scene":scene,"captures":scene.bindings()}),
        )
        .unwrap();
    assert_eq!(response["preloaded"], slot);
    let cmd = json!({"command":"arm_scene","slot":slot,"plan":request,"scene":scene,"captures":scene.bindings()});
    let mut stale = cmd.clone();
    stale["scene"]["name"] = json!("unapproved");
    assert!(r.fixture_command(stale).is_err());
    let response = r.fixture_command(cmd.clone()).unwrap();
    assert_eq!(response["armed"], request.prior + 1);
    assert!(r.fixture_command(cmd).is_err());
    let staged = wait(r, |v| {
        v["scene"]["automatic"]["event"]["revision"] == request.prior + 1
    });
    assert_eq!(staged["scene"]["version"], request.expected);
    assert_eq!(staged["scene"]["automatic"]["event"]["phase"], "armed");
    assert!(staged["scene"]["preload"].is_null());
    (slot, staged)
}

fn events(id: &str, private: &[&str]) -> Vec<Value> {
    let record = orange_sessions::record(&background::root(), 1, id).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut bytes = vec![];
    orange_sessions::export(&background::root(), 1, id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for marker in private
        .iter()
        .copied()
        .chain(["127.0.0.1", "studio-check", "private-target"])
    {
        assert!(
            !text.contains(marker),
            "unexpected private value in diagnostics"
        );
    }
    text.lines()
        .filter_map(|l| {
            let row: Value = serde_json::from_str(l).unwrap();
            (row["kind"] == "auto_scene").then(|| row["auto_scene"].clone())
        })
        .collect()
}

fn choice(revision: u64, now: bool) -> Value {
    json!({"command":"automatic_scene","revision":revision,"take_now":now})
}

#[test]
#[ignore = "requires matching packaged workers and an isolated profile"]
fn control_release_cover_and_dormant_presenter() {
    let (dir, mut editor, mut p) = prepare("auto-operator");
    p.open = true;
    let mut cfg = p.config(&editor, &nonce().unwrap()).unwrap();
    let duck = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut next = Scene::new(8, "private-target".into());
    next.add(Input::Avatar {
        digest: duck.content_digest().unwrap().into(),
    })
    .unwrap();
    cfg["scene_host"] = json!({"asset":duck,"name":"自动主持"});
    p.active = Some(worker::Run::start(p.exe.clone(), cfg, Default::default()).unwrap());
    let initial = wait(run(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
    });
    let id = initial["session_id"].as_str().unwrap();
    let trigger = Trigger::After { seconds: 60 };
    let (a, first) = arm(&p, &initial, &next, trigger, Transition::default());
    assert!(
        run(&p)
            .fixture_command(
                json!({"command":"take_scene","expected":0,"scene":next,"captures":{}})
            )
            .is_err()
    );
    assert_eq!(first["scene"]["host_present"], false);
    preload::click(&mut p, &mut editor, "取消自动切场");
    let cancelled = wait(run(&p), |s| {
        s["scene"]["automatic"]["event"]["phase"] == "cancelled"
    });
    let (b, second) = arm(&p, &cancelled, &next, trigger, Transition::default());
    assert!(run(&p).fixture_command(choice(1, true)).is_err());
    run(&p)
        .fixture_command(cover_command(&second).unwrap())
        .unwrap();
    let covered = wait(run(&p), |s| {
        s["standby"]["active"] == true
            && s["standby"]["pending"] == false
            && s["scene"]["automatic"]["event"]["phase"] == "covered"
    });
    assert!(run(&p).fixture_command(choice(2, true)).is_err());
    run(&p).fixture_command(json!({"command":"set_standby","expected":covered["standby"]["revision"],"active":false,"scene_version":0})).unwrap();
    let on = wait(run(&p), |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    let (c, third) = arm(&p, &on, &next, trigger, Transition::default());
    assert_eq!(third["scene"]["version"], 0);
    thread::sleep(Duration::from_millis(1300));
    assert_eq!(run(&p).state().snapshot["scene"]["host_present"], false);
    preload::click(&mut p, &mut editor, "立即切入已安排场景");
    let after = wait(run(&p), |s| {
        s["scene"]["version"] == 1 && s["scene"]["renderer_pid"].is_number()
    });
    assert_eq!(after["scene"]["id"], 8);
    assert_eq!(after["recording"]["run"], initial["recording"]["run"]);
    assert!(run(&p).fixture_command(choice(3, false)).is_err());
    stop(&mut p);
    let audit = events(id, &[&a, &b, &c]);
    let states = audit
        .iter()
        .map(|e| e["phase"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        states,
        [
            "armed",
            "cancelled",
            "armed",
            "covered",
            "armed",
            "triggered",
            "applied"
        ]
    );
    assert_eq!(audit.last().unwrap()["early"], true);
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "events":audit,"one_recording":true,"stale_commands_rejected":true,"manual_while_waiting_rejected":true,
        "host_hidden_until_take":true,"host_visible_after_take":true});
    fs::write(dir.join("verified.json"), summary.to_string()).unwrap();
    println!("Auto operator {summary}");
}

fn colour(dir: &Path, id: u32, rgb: [u8; 3]) -> Editor {
    let mut deck = Deck::default();
    let mut target = Scene::new(id, format!("画面 {id}"));
    target.background = rgb;
    deck.selected = id;
    deck.scenes[(id - 1) as usize] = target;
    Editor::with_assets(deck, Ok(ImageStore::new(dir))).independent()
}

#[test]
#[ignore = "local studio, native worker and disposable output folder"]
fn visible_countdown_can_be_selected_after_it_has_started() {
    let (dir, _, mut panel) = prepare("scene-countdown");
    let blank = colour(&dir, 1, [0; 3]);
    let mut next = colour(&dir, 2, [50, 125, 20]);
    let mut opener = Scene::new(3, "Private opener".into());
    let timer = orange_program::scene::timer::Timer {
        countdown: Some(6),
        finish: orange_program::scene::timer::Finish::Message {
            text: "private-on-screen".into(),
        },
        ..Default::default()
    };
    opener.add(Input::Timer { timer }).unwrap();
    panel.open = true;
    begin(&mut panel, &blank);
    wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 450
    });
    run(&panel)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":opener}))
        .unwrap();
    let now = wait(run(&panel), |s| {
        s["scene"]["version"] == 1
            && s["scene"]["countdowns"][0]["remaining_ms"]
                .as_u64()
                .is_some_and(|n| n < 4700)
    });
    let start = now["scene"]["sample_48k"].as_u64().unwrap();
    assert!(!now.to_string().contains("private-on-screen"));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["private-on-screen"])
    };
    click(&mut panel, &mut next, "预载预览素材");
    preload::ready(run(&panel));
    click(&mut panel, &mut next, "计时器 #1 归零");
    click(&mut panel, &mut next, "安排切场…");
    assert!(panel.automatic.reviewing());
    click(&mut panel, &mut next, "确认自动切场");
    let armed = wait(run(&panel), |s| {
        s["scene"]["automatic"]["event"]["phase"] == "armed"
    });
    assert!(
        armed["scene"]["automatic"]["remaining_ms"]
            .as_u64()
            .is_some_and(|n| n < 4700)
    );
    let done = wait(run(&panel), |s| s["scene"]["version"] == 2);
    assert_eq!(done["scene"]["id"], 2);
    stop(&mut panel);
    let history = events(now["session_id"].as_str().unwrap(), &["private-on-screen"]);
    assert_eq!(history.len(), 3);
    assert_eq!(
        history[0]["trigger"],
        json!({"kind":"countdown","layer":1,"seconds":6})
    );
    assert_eq!(history[1]["triggered_48k"], start + 6 * 48000);
    assert_eq!(history[2]["phase"], "applied");
    println!(
        "Countdown controls evidence {}",
        json!({"start_48k":start,"events":history,
        "source_text_redacted":true,"recording_sealed":true})
    );
}

#[path = "live_text.rs"]
mod live_text;
#[path = "media_cue.rs"]
mod media_cue;
#[path = "scene_levels.rs"]
mod scene_levels;
#[path = "slideshow.rs"]
mod slideshow;

#[test]
#[ignore = "disposable studio recording, native worker and local background handoff"]
fn live_timer_panel_survives_reattachment_and_resumes_a_frozen_take() {
    let (dir, _, mut panel) = prepare("live-clock");
    let _cleanup = background::Cleanup;
    let blank = colour(&dir, 1, [0; 3]);
    let mut next = colour(&dir, 2, [25, 110, 70]);
    let mut opener = Scene::new(3, "Opening".into());
    opener
        .add(Input::Timer {
            timer: orange_program::scene::timer::Timer {
                countdown: Some(5),
                finish: orange_program::scene::timer::Finish::Message {
                    text: "private-clock".into(),
                },
                ..Default::default()
            },
        })
        .unwrap();
    panel.open = true;
    begin(&mut panel, &blank);
    wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 450
    });
    run(&panel)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":opener}))
        .unwrap();
    let before = wait(run(&panel), |s| s["scene"]["version"] == 1);
    let ctx = egui::Context::default();
    ctx.style_mut(|v| v.animation_time = 0.);
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["private-clock"])
    };
    let pending = |r: &worker::Run, n: u64| {
        wait(r, |s| {
            s["scene"]["timers"]["revision"] == n && s["scene"]["timers"]["pending"] == false
        })
    };
    click(&mut panel, &mut next, "暂停计时");
    assert_eq!(
        pending(run(&panel), 1)["scene"]["timers"]["items"][0]["paused"],
        true
    );
    click(&mut panel, &mut next, "重置…");
    click(&mut panel, &mut next, "取消调整");
    click(&mut panel, &mut next, "重置…");
    click(&mut panel, &mut next, "确认重置计时");
    assert_eq!(
        pending(run(&panel), 2)["scene"]["countdowns"][0]["remaining_ms"],
        5000
    );
    click(&mut panel, &mut next, "调整读数…");
    click(&mut panel, &mut next, "确认调整计时");
    pending(run(&panel), 3);
    click(&mut panel, &mut next, "预载预览素材");
    preload::ready(run(&panel));
    click(&mut panel, &mut next, "计时器 #1 归零");
    click(&mut panel, &mut next, "安排切场…");
    click(&mut panel, &mut next, "确认自动切场");
    let armed = wait(run(&panel), |s| {
        s["scene"]["automatic"]["timer_paused"] == true
    });
    assert_eq!(
        armed["scene"]["automatic"]["event"]["trigger"]["timer_revision"],
        3
    );
    background::detach(&mut panel);
    drop(panel);
    let mut panel = background::reopen(&mut next);
    panel.open = true;
    let held = wait(run(&panel), |s| {
        s["scene"]["automatic"]["timer_paused"] == true
    });
    assert_eq!(held["session_id"], before["session_id"]);
    assert_eq!(held["scene"]["automatic"]["remaining_ms"], 5000);
    click(&mut panel, &mut next, "继续计时");
    click(&mut panel, &mut next, "取消调整");
    assert_eq!(
        run(&panel).state().snapshot["scene"]["timers"]["revision"],
        3
    );
    click(&mut panel, &mut next, "继续计时");
    click(&mut panel, &mut next, "确认继续计时");
    pending(run(&panel), 4);
    let done = wait(run(&panel), |s| s["scene"]["version"] == 2);
    stop(&mut panel);
    let id = before["session_id"].as_str().unwrap();
    let history = events(id, &["private-clock"]);
    assert_eq!(history[2]["phase"], "applied");
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, id, &mut log).unwrap();
    let edits: Vec<_> = std::str::from_utf8(&log)
        .unwrap()
        .lines()
        .filter_map(|l| {
            serde_json::from_str::<Value>(l)
                .unwrap()
                .get("scene_timer")
                .cloned()
        })
        .collect();
    assert_eq!(edits.len(), 4);
    let resume = edits[3]["sample_48k"].as_u64().unwrap();
    assert_eq!(done["scene"]["sample_48k"], resume + 5 * 48000);
    println!(
        "Timer desk evidence {}",
        json!({"reattached":true,"held_ms":5000,"redacted":true,
        "cancelled_edits_excluded":true,"triggered_48k":history[1]["triggered_48k"],"edits":edits})
    );
}

fn tone(dir: &Path) -> Scene {
    let file = dir.join("fixture.wav");
    let tool = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new(tool)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=733:sample_rate=48000:duration=4.83",
            "-c:a",
            "pcm_s16le",
            "-n",
        ])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let asset = ImageStore::new(&background::root())
        .import_clip(&file)
        .unwrap();
    let mut next = Scene::new(5, "private-target".into());
    next.background = [15, 35, 215];
    next.add(Input::Media {
        clip: Clip::new(asset),
    })
    .unwrap();
    next
}

fn media(run: &worker::Run, live: &Value, transport: Transport) {
    run.fixture_command(
        json!({"command":"media_control","layer":1,"version":live["scene"]["version"],
        "revision":live["scene"]["media_revision"],"transport":transport}),
    )
    .unwrap();
}

#[test]
#[ignore = "requires FFmpeg, two local receivers and matching packaged workers"]
fn dual_outputs_follow_the_programme_clock_and_real_media_end() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, false, false);
    }
}

#[test]
#[ignore = "requires FFmpeg, two local receivers and matching packaged workers"]
fn media_end_honours_both_trim_points_after_pause_and_background_reopen() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, true, false)
    }
}

#[test]
#[ignore = "requires FFmpeg, two local receivers and matching packaged workers"]
fn automatic_mix_follows_a_trimmed_media_end_after_resume() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, true, true);
    }
}

fn exercise(rate: Rate, trimmed: bool, linked: bool) {
    let fps = rate.fps();
    let step = rate.samples() as u64;
    let prefix = if linked {
        "auto-mix-end"
    } else if trimmed {
        "trim"
    } else {
        "auto"
    };
    let (dir, _, mut panel) = prepare(&format!("{prefix}-{fps}"));
    let red = colour(&dir, 1, [215, 30, 15]);
    let mut blue = tone(&dir);
    if trimmed && let Input::Media { clip } = &mut blue.layers[0].input {
        clip.trim = orange_program::scene::media::Trim {
            start_ms: 500,
            end_ms: Some(3795),
        };
    }
    let mut green = colour(&dir, 2, [15, 215, 30]);
    let leases = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let addrs = leases
        .each_ref()
        .map(|x| x.local_addr().unwrap().to_string());
    drop(leases);
    let mut wide = listen(&dir, &addrs[0], "wide");
    let mut tall = listen(&dir, &addrs[1], "tall");
    panel.destinations = vec![
        destination(&addrs[0], Canvas::Landscape),
        destination(&addrs[1], Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    begin(&mut panel, &red);
    let first = wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = first["session_id"].as_str().unwrap();
    let transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 400,
    };
    let (slot, armed) = arm(
        &panel,
        &first,
        &blue,
        Trigger::After { seconds: 3 },
        transition,
    );
    let start = armed["scene"]["automatic"]["event"]["armed_48k"]
        .as_u64()
        .unwrap();
    let _cleanup = background::Cleanup;
    background::detach(&mut panel);
    drop(panel);
    thread::sleep(Duration::from_millis(3600));
    let mut panel = background::reopen(&mut green);
    let active = wait(run(&panel), |s| {
        s["scene"]["version"] == 1
            && s["scene"]["media"][0]["position"].as_u64().unwrap_or(0) > 36000
    });
    assert_eq!(active["session_id"], session);
    assert_eq!(
        active["scene"]["automatic"]["event"]["triggered_48k"],
        start + 144000
    );
    assert_eq!(
        active["scene"]["sample_48k"],
        start + 144000 + transition.samples()
    );
    media(run(&panel), &active, Transport::Pause);
    let held = wait(run(&panel), |s| s["scene"]["media"][0]["paused"] == true);
    let position = held["scene"]["media"][0]["position"].as_u64().unwrap();
    assert!(position > 0 && position < 160000);
    let ctx = egui::Context::default();
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &["studio-check"])
    };
    let version = held["mix"]["version"].as_u64().unwrap();
    if linked {
        // Save the full programme for the next scene. Keep the current
        // playback quieter until its actual, trimmed end.
        let mut low: orange_program::mix::Levels =
            serde_json::from_value(held["mix"]["levels"].clone()).unwrap();
        low.programme.percent = 35;
        run(&panel)
            .fixture_command(json!({"command":"mix_memory","edit":{
            "action":"store","slot":"B","mix":version,"revision":0,
            "gate":held["standby"]["revision"],"locks":0}}))
            .unwrap();
        run(&panel)
            .fixture_command(json!({"command":"set_levels","expected":version,"levels":low}))
            .unwrap();
        wait(run(&panel), |s| {
            s["mix"]["applied_version"] == version + 1 && s["mix"]["memory"]["ready"] == true
        });
    }
    click(&mut panel, &mut green, "预载预览素材");
    let cached = preload::ready(run(&panel));
    click(&mut panel, &mut green, "图层 #1 播完");
    click(
        &mut panel,
        &mut green,
        if linked {
            "安排并调用混音 B…"
        } else {
            "安排切场…"
        },
    );
    assert!(panel.automatic.reviewing());
    click(
        &mut panel,
        &mut green,
        if linked {
            "确认自动切场并调用 B"
        } else {
            "确认自动切场"
        },
    );
    let pending = wait(run(&panel), |s| {
        s["scene"]["automatic"]["event"]["revision"] == 2
    });
    assert_eq!(
        pending["scene"]["automatic"]["event"]["trigger"]["kind"],
        "media_end"
    );
    thread::sleep(Duration::from_millis(1250));
    let paused = run(&panel).state().snapshot;
    assert_eq!(paused["scene"]["media"][0]["position"], position);
    assert_eq!(paused["scene"]["automatic"]["event"]["phase"], "armed");
    if linked {
        assert_eq!(paused["mix"]["levels"]["programme"]["percent"], 35);
        assert_eq!(paused["scene"]["automatic"]["event"]["mix_slot"], "B");
    }
    media(run(&panel), &paused, Transport::Play);
    let resumed = wait(run(&panel), |s| {
        s["scene"]["media"][0]["position"]
            .as_u64()
            .is_some_and(|n| n > position)
    });
    let block = &resumed["scene"]["media"][0];
    let duration = block["duration"].as_u64().unwrap();
    if trimmed {
        assert_eq!(duration, 3295 * 48);
        assert_eq!(block["trim"]["start_ms"], 500);
        assert_eq!(block["trim"]["end_ms"], 3795);
    }
    let anchor =
        resumed["scene"]["media_sample"].as_u64().unwrap() - block["position"].as_u64().unwrap();
    let expected = (anchor + duration).div_ceil(step) * step;
    let done = wait(run(&panel), |s| s["scene"]["version"] == 2);
    assert_eq!(done["scene"]["id"], 2);
    assert_eq!(
        done["scene"]["automatic"]["event"]["triggered_48k"],
        expected
    );
    if linked {
        assert_eq!(done["mix"]["applied_version"], version + 2);
        assert_eq!(done["mix"]["applied_sample"], expected);
        assert_eq!(done["mix"]["levels"], held["mix"]["levels"]);
    }
    assert_eq!(done["scene"]["sample_48k"], expected);
    assert_eq!(done["recording"]["run"], first["recording"]["run"]);
    for i in 0..2 {
        assert_eq!(
            done["destinations"][i]["connection"],
            first["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
    }
    thread::sleep(Duration::from_millis(1600));
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let audit = events(
        session,
        &[
            &slot,
            cached["scene"]["preload"]["id"].as_str().unwrap(),
            "fixture.wav",
        ],
    );
    assert_eq!(audit.len(), 6);
    for (i, e) in audit.iter().enumerate() {
        assert_eq!(e["revision"], 1 + i / 3);
        assert_eq!(e["phase"], ["armed", "triggered", "applied"][i % 3]);
    }
    let mut summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"fps":fps,"events":audit,
        "background":true,"same_connections":true,"skipped_frames":[0,0],"media_samples":duration,
        "held_position":position,"resume_anchor":anchor,"expected_switch_48k":expected});
    if trimmed {
        summary["trim"] = block["trim"].clone();
        summary["file_samples"] = block["file_duration"].clone();
    }
    fs::write(dir.join("verified.json"), summary.to_string()).unwrap();
    if linked {
        assert!(audit[..3].iter().all(|e| e.get("mix_slot").is_none()));
        assert!(audit[3..].iter().all(|e| e["mix_slot"] == "B"));
        println!(
            "Media scheduled mix evidence {}",
            json!({"fps":fps,"held_position":position,"duration_48k":duration,
            "expected_48k":expected,"mix_applied_48k":done["mix"]["applied_sample"],
            "cut_48k":done["scene"]["sample_48k"],"slot":"B","same_connections":true,"skips":0})
        );
    } else if trimmed {
        println!("Trim automation {summary}");
    } else {
        println!("Automatic output {summary}");
    }
}
