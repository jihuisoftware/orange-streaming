//! End conditions are measured against decoded samples rather than the
//! worker's reported page. None of the page lengths are frame multiples.
use super::*;
use orange_program::scene::{
    playlist::{Event as PlaylistEvent, Phase},
    slideshow::Link,
};

const LENGTHS: [u64; 3] = [1234, 715, 617];
const TOTAL: u64 = 2566;
const DISSOLVE: u64 = 19200;

fn control(addr: &str, version: u64, revision: u64, link: Link, action: Action) -> u64 {
    let mut cmd = command(revision, action);
    cmd["edit"]["link"] = json!(link);
    cmd["edit"]["version"] = version.into();
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["slides_revision"], revision + 1, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "slideshow changed");
    let applied = wait(addr, |s| {
        s["scene"]["slideshows"]["revision"] == revision + 1
            && s["scene"]["slideshows"]["pending"] == false
    });
    let event = &applied["scene"]["slideshows"]["last"];
    assert_eq!(event["applied"], true);
    assert_eq!(event["action"], json!(action));
    event["sample_48k"].as_u64().unwrap()
}

#[derive(Clone, Copy, serde::Serialize)]
struct Times {
    start: u64,
    pause: u64,
    jump: u64,
    resume: u64,
    cut: u64,
    entry: u64,
    last: u64,
    manual: u64,
    restart: u64,
    freeze: u64,
    release: u64,
    stop: u64,
}
fn page(t: u64) -> usize {
    if t < LENGTHS[0] * 48 {
        0
    } else if t < (LENGTHS[0] + LENGTHS[1]) * 48 {
        1
    } else {
        2
    }
}

fn verify(file: &Path, origin: u64, portrait: bool, rate: Rate, trace: Times) -> Value {
    let (w, h) = if portrait { (90, 160) } else { (160, 90) };
    let video = packets(file, "v");
    let data = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(video.len() * w * h * 3, data.len());
    let step = rate.samples() as u64;
    let mut previous = None;
    let mut stages = [0usize; 8];
    let mut worst = 0;
    for (packet, pixels) in video.iter().zip(data.chunks_exact(w * h * 3)) {
        let at =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(at, last + step);
        }
        previous = Some(at);
        let fade = |elapsed: u64| {
            COLOURS[page(elapsed)]
                .map(|v| ((elapsed.min(DISSOLVE) * u64::from(v) + DISSOLVE / 2) / DISSOLVE) as u8)
        };
        let (stage, rgb) = if at < trace.start || (trace.cut..trace.entry).contains(&at) {
            (0, [0; 3])
        } else if at < trace.jump {
            (1, fade(at - trace.start))
        } else if at < trace.resume {
            (2, COLOURS[1])
        } else if at < trace.cut {
            (
                3,
                COLOURS[if at - trace.resume < LENGTHS[1] * 48 {
                    1
                } else {
                    2
                }],
            )
        } else if at < trace.last {
            (4, fade(at - trace.entry))
        } else if at < trace.manual {
            (5, COLOURS[0])
        } else if at < trace.restart {
            (6, COLOURS[2])
        } else {
            let paused = at.min(trace.release).saturating_sub(trace.freeze);
            (7, COLOURS[page(at - trace.restart - paused)])
        };
        stages[stage] += 1;
        let i = (h / 2 * w + w / 2) * 3;
        for (&v, expected) in pixels[i..i + 3].iter().zip(rgb) {
            let error = v.abs_diff(expected);
            assert!(
                error < 18,
                "at {at} stage {stage} decoded {:?}, expected {rgb:?}",
                &pixels[i..i + 3]
            );
            worst = worst.max(error);
        }
    }
    assert_eq!(previous, Some(trace.stop - step));
    assert!(stages.iter().all(|n| *n >= 5), "{stages:?}");
    let audio = packets(file, "a");
    assert!(audio.len() > 100);
    for pair in audio.windows(2) {
        let delta = seconds(&pair[1]) - seconds(&pair[0]);
        assert!(
            (0.019..0.024).contains(&delta),
            "unexpected AAC gap {delta}"
        );
    }
    json!({"portrait":portrait,"frames":video.len(),"stages":stages,"audio_packets":audio.len(),
        "last_sample":previous,"max_rgb_error":worst})
}

#[test]
#[ignore = "isolated local recording, generated images and FFmpeg"]
fn slideshow_end_can_be_disarmed_after_the_presentation_expires_during_a_playlist_pause() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let mut closing = gallery(&ImageStore::new(&profile), root);
    if let Input::Slideshow { show } = &mut closing.layers[0].input {
        show.end = End::Hold;
        show.slides.truncate(2);
        for slide in &mut show.slides {
            slide.duration_ms = 700;
        }
    }
    let blank = Scene::new(1, "Opening".into());
    let (mut worker, addr) = start_local(
        &worker(),
        root,
        json!([]),
        json!({
            "scene":blank,"session":{"id":ID,"room_id":1,"revision":1,"title":"Disarm","actor_key":""},
            "recording":{"directory":root,"canvas":"landscape","container":"mp4","segment_seconds":60}
        }),
        true,
    );
    wait(&addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|n| n >= 300)
    });
    let hold = json!({"kind":"slideshow_end","layer":1,"duration_ms":1400});
    let request = json!({"command":"start_playlist","session_id":ID,"playlist":{"expected":0,"gate":0,"prior":0,
        "automatic":0,"rounds":1,"finish_after":hold,"items":[{"scene":closing,"captures":{},"hold":hold,
        "transition":{"effect":"cut","duration_ms":0}}]}});
    assert_eq!(admin(&addr, request)["playlist_run"], 1);
    let waiting = wait(&addr, |s| s["scene"]["playlist"]["final_hold"] == true);
    let apply = |state: &Value, op: &str| {
        let event = &state["scene"]["playlist"]["event"];
        let change = json!({"command":"edit_playlist","session_id":ID,"operation":op,"run":event["run"],"revision":event["revision"]});
        assert_eq!(admin(&addr, change)["playlist_run"], 1);
    };
    apply(&waiting, "pause");
    let expired = wait(&addr, |s| {
        s["scene"]["playlist"]["paused"] == true && s["scene"]["playlist"]["remaining_ms"] == 0
    });
    assert_eq!(expired["scene"]["slideshows"]["items"][0]["finished"], true);
    assert_eq!(expired["recording"]["state"], "recording");
    apply(&expired, "keep_live");
    let disarmed = wait(&addr, |s| s["scene"]["playlist"]["active"] == false);
    assert_eq!(
        disarmed["scene"]["slideshows"]["items"][0]["link"]["kind"],
        "free"
    );
    let mut stale = command(0, Action::Restart);
    stale["edit"]["link"] = json!(Link::Playlist {
        run: 1,
        final_hold: true
    });
    assert_eq!(admin(&addr, stale)["error"], "slideshow changed");
    control(&addr, 1, 0, Link::Free, Action::Restart);
    let after = wait(&addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > expired["recording"]["duration_ms"].as_u64().unwrap() + 300)
    });
    assert_eq!(after["scene"]["version"], 1);
    assert_eq!(after["recording"]["state"], "recording");
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(record.recordings[0].complete);
    assert_ne!(
        orange_sessions::end_reason(&profile, ID)
            .unwrap()
            .as_deref(),
        Some("playlist_stop")
    );
    eprintln!(
        "Disarm evidence {}",
        json!({"expired_while_paused":true,"keep_live":true,"stale_edit_rejected":true,
        "recording_sealed":true,"continued_ms":after["recording"]["duration_ms"].as_u64().unwrap()-expired["recording"]["duration_ms"].as_u64().unwrap()})
    );
}

fn exercise(rate: Rate) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let profile = root.join(crate::WORKER_PROFILE).join("SceneStudio");
    let mut blank = Scene::new(1, "Blank".into());
    blank.background = [0; 3];
    let mut first = gallery(&ImageStore::new(&profile), root);
    if let Input::Slideshow { show } = &mut first.layers[0].input {
        for (s, d) in show.slides.iter_mut().zip(LENGTHS) {
            s.duration_ms = d as u32;
        }
        show.end = End::Hold;
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/test", servers[i]), root, &format!("out{i}")));
    let (mut child, addr) = start_local(
        &worker(),
        root,
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":blank,"video":Profile{rate,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Presentation","actor_key":""},
            "recording":{"directory":root,"canvas":"portrait","container":"mp4","segment_seconds":60}}),
        true,
    );
    let before = wait(&addr, |s| {
        s["recording"]["state"] == "recording"
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    let dissolve = json!({"effect":"dissolve","duration_ms":400});
    let direct = json!({"effect":"cut","duration_ms":0});
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":0,"scene":first,"transition":dissolve})
        )["accepted"],
        1
    );
    let active = wait(&addr, |s| s["scene"]["version"] == 1);
    let start = active["scene"]["sample_48k"].as_u64().unwrap() - DISSOLVE;
    sleep(230);
    let pause = control(&addr, 1, 0, Link::Free, Action::Pause);
    assert!(pause < start + LENGTHS[0] * 48);
    let slot = "6".repeat(32);
    let preload = json!({"command":"preload_scene","session_id":ID,"expected":1,"gate":0,"scene":blank,"slot":slot,"captures":{}});
    assert_eq!(admin(&addr, preload)["preloaded"], slot);
    let mut arm = json!({"command":"arm_scene","session_id":ID,"slot":slot,"scene":blank,"captures":{},
        "plan":{"expected":1,"prior":0,"gate":0,"transition":direct,
            "trigger":{"kind":"slideshow_end","layer":1,"duration_ms":TOTAL,"slides_revision":0}}});
    assert_eq!(
        admin(&addr, arm.clone())["error"],
        "automatic slideshow changed"
    );
    arm["plan"]["trigger"]["slides_revision"] = 1.into();
    let mut invalid = arm.clone();
    invalid["plan"]["trigger"]["duration_ms"] = (TOTAL + 1).into();
    assert_eq!(
        admin(&addr, invalid)["error"],
        "automatic slideshow changed"
    );
    assert_eq!(admin(&addr, arm)["armed"], 1);
    let armed = wait(&addr, |s| {
        s["scene"]["automatic"]["slideshow_paused"] == true
    });
    assert_eq!(
        armed["scene"]["automatic"]["remaining_ms"],
        (TOTAL * 48 - (pause - start)).div_ceil(48)
    );
    assert_eq!(
        admin(&addr, command(1, Action::Resume))["error"],
        "slideshow changed"
    );
    sleep(250);
    let link = Link::Automatic { revision: 1 };
    let jump = control(&addr, 1, 1, link, Action::Jump { page: 2 });
    sleep(430);
    let held = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(
        held["scene"]["automatic"]["remaining_ms"],
        TOTAL - LENGTHS[0]
    );
    let resume = control(&addr, 1, 2, link, Action::Resume);
    let changed = wait(&addr, |s| s["scene"]["version"] == 2);
    let cut = changed["scene"]["sample_48k"].as_u64().unwrap();
    let step = rate.samples() as u64;
    let rounded = |ms: u64| (ms * 48).div_ceil(step) * step;
    assert_eq!(cut, resume + rounded(TOTAL - LENGTHS[0]));
    assert_eq!(changed["scene"]["automatic"]["event"]["triggered_48k"], cut);
    assert_eq!(changed["scene"]["automatic"]["event"]["phase"], "applied");
    sleep(260);

    let mut middle = first.clone();
    middle.id = 3;
    if let Input::Slideshow { show } = &mut middle.layers[0].input {
        show.end = End::Hide;
    }
    let mut final_scene = middle.clone();
    final_scene.id = 4;
    if let Input::Slideshow { show } = &mut final_scene.layers[0].input {
        show.start_paused = true;
    }
    let hold = json!({"kind":"slideshow_end","layer":1,"duration_ms":TOTAL});
    let list = json!({"command":"start_playlist","session_id":ID,"playlist":{"expected":2,
        "gate":0,"prior":0,"automatic":1,"rounds":1,"finish_after":hold,
        "items":[{"scene":middle,"captures":{},"transition":dissolve,"hold":hold},
                 {"scene":final_scene,"captures":{},"transition":direct,"hold":hold}]}});
    let mut bad = list.clone();
    bad["playlist"]["finish_after"]["duration_ms"] = 1000.into();
    assert!(admin(&addr, bad)["error"].is_string());
    let mut bad = list.clone();
    bad["playlist"]["items"][0]["scene"]["layers"][0]["input"]["show"]["end"] = "loop".into();
    assert!(admin(&addr, bad)["error"].is_string());
    let run = admin(&addr, list);
    assert_eq!(run["playlist_run"], 1, "{run}");
    let first_item = wait(&addr, |s| s["scene"]["version"] == 3);
    let entry = first_item["scene"]["sample_48k"].as_u64().unwrap() - DISSOLVE;
    assert_eq!(
        first_item["scene"]["slideshows"]["items"][0]["link"]["final_hold"],
        false
    );
    let current = wait(&addr, |s| s["scene"]["playlist"]["final_hold"] == true);
    let last = current["scene"]["sample_48k"].as_u64().unwrap();
    assert_eq!(last, entry + rounded(TOTAL));
    assert_eq!(current["scene"]["playlist"]["remaining_ms"], TOTAL);
    assert_eq!(current["scene"]["playlist"]["slideshow_paused"], true);
    let mut stale = command(0, Action::Resume);
    stale["edit"]["version"] = 4.into();
    stale["edit"]["link"] = json!({"kind":"playlist","run":1,"final_hold":false});
    assert_eq!(admin(&addr, stale)["error"], "slideshow changed");
    let end = Link::Playlist {
        run: 1,
        final_hold: true,
    };
    sleep(310);
    let manual = control(&addr, 4, 0, end, Action::Jump { page: 3 });
    sleep(760);
    let still = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(still["scene"]["playlist"]["remaining_ms"], LENGTHS[2]);
    let restart = control(&addr, 4, 1, end, Action::Restart);
    sleep(350);
    let freeze = control(&addr, 4, 2, end, Action::Pause);
    sleep(590);
    let release = control(&addr, 4, 3, end, Action::Resume);
    let final_status = admin(&addr, json!({"command":"snapshot"}));
    wait_exit(&mut child);
    assert_eq!(
        orange_sessions::end_reason(&profile, ID).unwrap().unwrap(),
        "playlist_stop"
    );
    let mut log = vec![];
    orange_sessions::export(&profile, 1, ID, &mut log).unwrap();
    let raw = std::str::from_utf8(&log).unwrap();
    for key in first.layers[0].image_digests() {
        assert!(!raw.contains(key));
    }
    let events = raw
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    let slides = events
        .iter()
        .filter_map(|e| e.get("slideshow"))
        .map(|v| serde_json::from_value::<Event>(v.clone()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(slides.len(), 7);
    assert!(slides.iter().all(|e| e.valid() && e.applied));
    assert!(slides[1..3].iter().all(|e| e.link == link));
    assert!(slides[3..].iter().all(|e| e.link == end));
    let playlist = events
        .iter()
        .filter_map(|e| e.get("playlist"))
        .map(|v| serde_json::from_value::<PlaylistEvent>(v.clone()).unwrap())
        .collect::<Vec<_>>();
    assert!(playlist.iter().all(|e| e.valid()));
    let stop = playlist.last().unwrap();
    assert_eq!(stop.phase, Phase::Stopping);
    let stop = stop.sample_48k;
    assert_eq!(stop, restart + rounded(TOTAL) + release - freeze);
    let trace = Times {
        start,
        pause,
        jump,
        resume,
        cut,
        entry,
        last,
        manual,
        restart,
        freeze,
        release,
        stop,
    };
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut receivers = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let destination = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let d = destination(&before);
        assert_eq!(d["connection"], destination(&final_status)["connection"]);
        receivers.push(verify(
            &root.join(format!("out{i}.flv")),
            d["source_origin_ms"].as_u64().unwrap(),
            i == 1,
            rate,
            trace,
        ));
    }
    let recording = verify(Path::new(&record.recordings[0].path), 0, true, rate, trace);
    json!({"fps":rate.fps(),"times":trace,"receivers":receivers,"recording":recording,"same_connections":true,
        "stale_requests_rejected":true,"redacted":true,"accepted_transports":slides.len(),"reason":"playlist_stop"})
}

#[test]
#[ignore = "packaged worker, generated stills, two loopback receivers and FFmpeg"]
fn slideshow_end_drives_preloaded_take_playlist_advance_and_confirmed_stop() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let report = exercise(rate);
        eprintln!("Slide schedule evidence {report}");
    }
}
