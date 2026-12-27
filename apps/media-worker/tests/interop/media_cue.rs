//! Verify the staged decoder swap against both RTMP receivers and an
//! independent recording. The fixture has a different colour and tone in
//! every section and a masked strip running through the entire excerpt.
use super::{
    clean::{compare, raw_video},
    media::amplitude,
    pattern::{start_local, wait_exit},
    profiles::{ID, wait, worker},
    *,
};
use orange_program::{
    scene::{
        ImageStore, Input, Rect, Scene,
        media::{Clip, Trim, cue::Event},
    },
    video::{Profile, Rate, Resolution},
};

fn fixture(store: &ImageStore, root: &Path) -> Scene {
    let file = root.join("private-cue-input.mp4");
    let status=tool("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i",
        "color=red:s=320x180:r=30:d=22,drawbox=color=lime:t=fill:enable='between(t,6,14)',drawbox=color=blue:t=fill:enable='gte(t,14)',drawbox=color=yellow:t=fill:enable='lt(t,1)+gte(t,20)'",
        "-f","lavfi","-i","aevalsrc='0.15*sin(2*PI*if(lt(t,6),700,if(lt(t,14),1100,1600))*t)':s=48000:d=22",
        "-pix_fmt","yuv420p","-c:v","libx264","-preset","ultrafast","-g","90","-c:a","aac","-b:a","160k"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.trim = Trim {
        start_ms: 1000,
        end_ms: Some(20000),
    };
    clip.stretch = true;
    let mut scene = Scene::new(1, "Live".into());
    scene.add(Input::Media { clip }).unwrap();
    scene.layers[0].masks.push(Rect {
        x: 0,
        y: 0,
        w: 200,
        h: 1000,
    });
    let mut bed = super::media::generate(store, root, "wav");
    bed.repeat = true;
    scene.add(Input::Media { clip: bed }).unwrap();
    scene
}

fn edit(revision: u64, media: u64, ms: u64, action: &str) -> Value {
    json!({"command":"media_cue","session_id":ID,"edit":{"target":{
        "layer":1,"gate":0,"version":0,"media_revision":media,"source_ms":ms},"revision":revision,"action":action}})
}
fn send(addr: &str, rev: u64, media: u64, ms: u64, action: &str) {
    let request = edit(rev, media, ms, action);
    let reply = admin(addr, request.clone());
    assert_eq!(reply["cue_revision"], rev + 1, "{reply}");
    assert_eq!(admin(addr, request)["error"], "media cue changed");
}
fn prepare(addr: &str, rev: u64, media: u64, ms: u64) {
    send(addr, rev, media, ms, "prepare");
    let ready = wait(addr, |s| {
        let cue = &s["scene"]["media_cue"];
        assert_ne!(cue["last"]["outcome"], "failed", "{cue}");
        cue["revision"] == rev + 1 && cue["slot"]["phase"] == "ready"
    });
    assert_eq!(ready["scene"]["media_revision"], media);
    assert_eq!(
        ready["scene"]["media_cue"]["slot"]["target"]["source_ms"],
        ms
    );
}
fn receipt(addr: &str, rev: u64, outcome: &str) -> Event {
    let state = wait(addr, |s| s["scene"]["media_cue"]["last"]["revision"] == rev);
    let cue = &state["scene"]["media_cue"];
    assert!(cue["slot"].is_null());
    assert_eq!(cue["last"]["outcome"], outcome, "{cue}");
    serde_json::from_value(cue["last"].clone()).unwrap()
}
fn control(addr: &str, rev: u64, op: Value) {
    let reply = admin(
        addr,
        json!({"command":"media_control","version":0,"revision":rev,"layer":1,"transport":op,"session_id":ID}),
    );
    assert_eq!(reply["media_revision"], rev + 1, "{reply}");
    wait(addr, |s| {
        s["scene"]["media_revision"] == rev + 1 && s["scene"]["media_pending"] == false
    });
}

fn check(path: &Path, rate: Rate, origin: u64, local: bool, held: u64, play: u64) -> Value {
    let step = rate.samples() as u64;
    let wrap = play + ((20000 - 18877) * 48u64).div_ceil(step) * step;
    let (video, raw) = raw_video(path);
    let mut last = None;
    let mut phases = [0; 4];
    let mut max_error = 0;
    for (packet, frame) in video.iter().zip(raw.as_chunks::<48000>().0) {
        let at =
            (((seconds(packet) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(prev) = last {
            assert_eq!(at, prev + step);
        }
        last = Some(at);
        let phase = [held, play, wrap].partition_point(|v| *v <= at);
        phases[phase] += 1;
        let rgb = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 0, 0]][phase];
        max_error = max_error
            .max(compare(frame, (84, 46), rgb, at))
            .max(compare(frame, (9, 46), [0; 3], at));
    }
    assert!(phases.iter().all(|n| *n >= 10), "{phases:?}");
    let audio = packets(path, "a");
    for pair in audio.windows(2) {
        assert!((0.019..0.024).contains(&(seconds(&pair[1]) - seconds(&pair[0]))));
    }
    let data = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<_> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v))
        .collect();
    let start = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let mut levels = vec![];
    for (i, at) in [held - 16800, held + 4800, play + 7200, wrap + 4800]
        .into_iter()
        .enumerate()
    {
        let values = [500., 700., 1100., 1600.]
            .map(|hz| amplitude(&pcm, (at - start) as usize, hz).round() as u32);
        for (band, value) in values.into_iter().enumerate() {
            let wanted = match band {
                0 => 3300..5000,
                1 if !local && (i == 0 || i == 3) => 1700..3100,
                3 if !local && i == 2 => 1700..3100,
                _ => 0..150,
            };
            assert!(
                wanted.contains(&value),
                "local {local}, phase {i}, {values:?}"
            );
        }
        levels.push(values);
    }
    let min_bed = (held - 4800..wrap + 4800)
        .step_by(2400)
        .map(|t| amplitude(&pcm, (t - start) as usize, 500.).round() as u32)
        .min()
        .unwrap();
    assert!(min_bed > 3000, "background interrupted {min_bed}");
    json!({"clean":local,"frames":video.len(),"audio_packets":audio.len(),"phases":phases,"max_rgb_error":max_error,"wrap_sample":wrap,"tone_levels":levels,"minimum_bed":min_bed})
}

fn trial(rate: Rate, studio: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut profile = root.join(crate::WORKER_PROFILE);
    if studio {
        profile.push("SceneStudio");
    }
    let scene = fixture(&ImageStore::new(&profile), root);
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
        json!([{"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},{"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}]),
        json!({"scene":scene,"video":Profile{rate,resolution:Resolution::P540,..Default::default()},
            "session":{"id":ID,"room_id":1,"revision":1,"title":"Cue","actor_key":""},
            "recording":{"canvas":"portrait","clean":true,"container":"mp4","directory":root,"segment_seconds":60}}),
        studio,
    );
    let initial = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 320
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    for ms in [999, 20000, u64::MAX] {
        assert_eq!(
            admin(&addr, edit(0, 0, ms, "prepare"))["error"],
            "media cue changed"
        );
    }
    let mut stale = edit(0, 0, 7023, "prepare");
    stale["session_id"] = "old".into();
    assert_eq!(admin(&addr, stale)["error"], "stale session");
    prepare(&addr, 0, 0, 7023);
    assert_eq!(
        admin(&addr, edit(1, 0, 7024, "play"))["error"],
        "media cue changed"
    );
    send(&addr, 1, 0, 7023, "discard");
    let discard = receipt(&addr, 2, "discarded");
    prepare(&addr, 2, 0, 12000);
    control(
        &addr,
        0,
        json!({"op":"volume","fader":{"percent":50,"muted":false}}),
    );
    let changed = receipt(&addr, 3, "changed");
    assert_eq!(
        admin(&addr, edit(3, 0, 12000, "play"))["error"],
        "media cue changed"
    );
    control(&addr, 1, json!({"op":"repeat","enabled":true}));
    control(
        &addr,
        2,
        json!({"op":"route","sends":{"stream":true,"recording":false,"monitor":false}}),
    );
    prepare(&addr, 3, 3, 7023);
    std::thread::sleep(Duration::from_millis(480));
    send(&addr, 4, 3, 7023, "hold");
    let hold = receipt(&addr, 5, "held");
    let state = wait(&addr, |s| s["scene"]["media"][0]["paused"] == true);
    assert_eq!(state["scene"]["media"][0]["position"], (7023 - 1000) * 48);
    prepare(&addr, 5, 4, 18877);
    std::thread::sleep(Duration::from_millis(520));
    send(&addr, 6, 4, 18877, "play");
    let play = receipt(&addr, 7, "playing");
    let end = wait(&addr, |s| {
        s["scene"]["media_sample"].as_u64().unwrap_or(0) >= play.sample_48k + 82000
    });
    let p = &end["scene"]["media"][0];
    assert_eq!(p["audio"]["percent"], 50);
    assert_eq!(p["sends"]["recording"], false);
    assert_eq!(p["loops"], 1);
    assert_eq!(end["scene"]["version"], 0);
    assert_eq!(end["scene"]["media_revision"], 5);
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut child);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(record.recordings[0].complete && record.recording_runs[0].clean);
    let mut log = vec![];
    orange_sessions::export(&profile, 1, ID, &mut log).unwrap();
    let export = std::str::from_utf8(&log).unwrap();
    assert!(!export.contains("private-cue-input"));
    for media in scene.media_files() {
        assert!(!export.contains(&media.digest) && !end.to_string().contains(&media.digest));
    }
    let events: Vec<Event> = export
        .lines()
        .filter_map(|l| {
            let row: Value = serde_json::from_str(l).unwrap();
            row.get("media_cue")
                .map(|v| serde_json::from_value(v.clone()).unwrap())
        })
        .collect();
    assert_eq!(events, [discard, changed, hold, play]);
    let mut outputs = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let dest = |s: &Value| {
            s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["destination"] == ["wide", "tall"][i])
                .unwrap()
                .clone()
        };
        let d = dest(&initial);
        assert_eq!(d["connection"], dest(&end)["connection"]);
        outputs.push(check(
            &root.join(format!("out{i}.flv")),
            rate,
            d["source_origin_ms"].as_u64().unwrap(),
            false,
            hold.sample_48k,
            play.sample_48k,
        ));
    }
    outputs.push(check(
        Path::new(&record.recordings[0].path),
        rate,
        0,
        true,
        hold.sample_48k,
        play.sample_48k,
    ));
    json!({"fps":rate.fps(),"studio":studio,"outputs":outputs,"events":events,"same_connections":true,"history_redacted":true,"volume_percent":50,"record_clip_audio":false})
}

#[test]
#[ignore = "packaged native worker, two local RTMP receivers, MP4 and synthetic FFmpeg clips"]
fn media_cue_holds_then_plays_and_loops_without_exposing_prepared_frames() {
    for (rate, studio) in [(Rate::Fps25, true), (Rate::Fps30, false)] {
        let report = trial(rate, studio);
        eprintln!("Media cue evidence {report}");
    }
}

#[test]
#[ignore = "local native file decoder and disposable FFmpeg inputs"]
fn media_cue_native_formats_keep_the_live_decoder_on_missing_files() {
    use orange_capture::player::{Cue, Players};
    use orange_program::monitor_feed::SAMPLES;
    use orange_program::scene::{capture::Frames, media::Transport};
    let root = tempfile::tempdir().unwrap();
    let store = ImageStore::new(root.path());
    let missing = ImageStore::new(&root.path().join("unavailable"));
    let mut results = vec![];
    for ext in ["mp4", "wav", "mp3", "m4a"] {
        let clip = super::media::generate(&store, root.path(), ext);
        let mut scene = Scene::new(1, "Local".into());
        scene.add(Input::Media { clip: clip.clone() }).unwrap();
        let mut players = Players::default();
        players.sync(&store, &scene).unwrap();
        players.prepare(Duration::from_secs(10)).unwrap();
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        let initial = players.statuses().remove(0);
        let seek = |folder: &ImageStore| {
            let mut cue =
                Cue::prepare(folder, &clip, &Profile::default(), &initial, 575 * 48).unwrap();
            let stop = Instant::now() + Duration::from_secs(10);
            while !cue.ready()? {
                assert!(Instant::now() < stop);
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok::<_, &'static str>(cue)
        };
        assert!(seek(&missing).is_err());
        let cue = seek(&store).unwrap();
        pcm.fill(0);
        players.sample(1920, &mut frames, &mut pcm);
        assert_eq!(players.statuses()[0].position, 1920);
        assert!(pcm.iter().any(|v| v.unsigned_abs() > 500));
        cue.activate(&mut players, true).unwrap();
        pcm.fill(0);
        players.sample(3840, &mut frames, &mut pcm);
        assert_eq!(players.statuses()[0].position, 575 * 48);
        assert_eq!(frames.contains_key(&1), ext == "mp4");
        assert_eq!(pcm, [0; SAMPLES]);
        players.control(1, Transport::Play);
        players.sample(5760, &mut frames, &mut pcm);
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 500, "{ext} {peak}");
        assert_eq!(players.statuses()[0].position, 575 * 48);
        results.push(json!({"format":ext,"position":575*48,"first_block_peak":peak,"missing_kept_original":true,"held_silently":true}));
    }
    eprintln!("Cue formats evidence {}", json!({"results":results}));
}
