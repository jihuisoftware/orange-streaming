//! Run with FFMPEG_BIN pointing at a directory containing ffmpeg and ffprobe.
#[cfg(windows)]
#[path = "interop/backup.rs"]
mod backup;
#[path = "interop/calibration.rs"]
mod calibration;
#[cfg(windows)]
#[path = "interop/captions.rs"]
mod captions;
#[cfg(windows)]
#[path = "interop/capture.rs"]
mod capture;
#[path = "interop/clean.rs"]
mod clean;
#[path = "interop/effects.rs"]
mod effects;
#[cfg(windows)]
#[path = "interop/endurance.rs"]
mod endurance;
#[path = "interop/gestures.rs"]
mod gestures;
#[path = "interop/host.rs"]
mod host;
#[cfg(windows)]
#[path = "interop/latency.rs"]
mod latency;
#[path = "interop/layer_mix.rs"]
mod layer_mix;
#[path = "interop/layouts.rs"]
mod layouts;
#[path = "interop/lease.rs"]
mod lease;
#[path = "interop/listening.rs"]
mod listening;
#[path = "interop/live_text.rs"]
mod live_text;
#[path = "interop/media.rs"]
mod media;
#[path = "interop/media_cue.rs"]
mod media_cue;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../../../tools/test-support/encoder-observation.rs"]
mod observation;
#[path = "interop/pattern.rs"]
mod pattern;
#[path = "interop/preflight.rs"]
mod preflight;
#[path = "interop/profiles.rs"]
mod profiles;
#[path = "interop/recording.rs"]
mod recording;
#[path = "interop/rooms.rs"]
mod rooms;
#[path = "interop/routing.rs"]
mod routing;
#[path = "interop/rtmps.rs"]
mod rtmps;
#[cfg(windows)]
#[path = "interop/rundown.rs"]
mod rundown;
#[path = "interop/slideshow.rs"]
mod slideshow;
#[path = "interop/standby.rs"]
mod standby;
#[path = "interop/timers.rs"]
mod timers;
#[path = "interop/transitions.rs"]
mod transitions;
#[cfg(windows)]
#[path = "interop/voice_backup.rs"]
mod voice_backup;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Match the media worker’s native user_data() for a synthetic HOME or
// LOCALAPPDATA. Every child must receive its own temporary base directory.
const WORKER_PROFILE: &str = if cfg!(target_os = "macos") {
    "Library/Application Support/Orange Streaming"
} else {
    "Orange Streaming"
};

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn tool(name: &str) -> Command {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("FFMPEG_BIN")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(name);
    Command::new(path)
}

fn receiver(url: &str, dir: &Path, name: &str) -> Process {
    receiver_with_log(
        url,
        dir,
        name,
        File::create(dir.join(format!("{name}.log")))
            .unwrap()
            .into(),
    )
}

fn receiver_with_log(url: &str, dir: &Path, name: &str, log: Stdio) -> Process {
    Process(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "warning",
                "-listen",
                "1",
                "-analyzeduration",
                "200000",
                "-probesize",
                "262144",
                "-i",
                url,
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
            .arg(dir.join(format!("{name}.flv")))
            .stderr(log)
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

fn wait_event(rx: &mpsc::Receiver<Value>, pred: impl Fn(&Value) -> bool, limit: Duration) -> Value {
    let end = Instant::now() + limit;
    loop {
        let event = rx
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .expect("worker event timed out");
        if pred(&event) {
            return event;
        }
    }
}

fn packets(file: &Path, track: &str) -> Vec<Value> {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            track,
            "-show_packets",
            "-show_entries",
            "packet=pts_time,dts_time,flags,data_hash",
            "-show_data_hash",
            "SHA256",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["packets"]
        .as_array()
        .unwrap()
        .clone()
}

fn seconds(packet: &Value) -> f64 {
    packet["dts_time"].as_str().unwrap().parse().unwrap()
}

const CONTROL_KEY: &str = "test-only-controller-1234567890123456789";

fn decode(file: &Path, args: &[&str]) -> Vec<u8> {
    let output = tool("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(args)
        .arg("-")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[cfg(windows)]
fn stop_test_renderer(pid: u32, expected: &Path) {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    use windows::core::PWSTR;
    unsafe {
        // Keep the same OS handle across identity verification and termination to avoid PID reuse.
        let handle = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            false,
            pid,
        )
        .unwrap();
        let mut path = vec![0; 32768];
        let mut len = path.len() as u32;
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
        .unwrap();
        let actual = PathBuf::from(String::from_utf16(&path[..len as usize]).unwrap())
            .canonicalize()
            .unwrap();
        assert_eq!(actual, expected.canonicalize().unwrap());
        TerminateProcess(handle, 1).unwrap();
        CloseHandle(handle).unwrap();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires Windows Mandarin synthesis, release avatar/media workers and independent FFmpeg receivers"]
fn character_programme_reaches_two_receivers_with_synchronized_real_speech() {
    check_native_programme(false);
}

#[cfg(windows)]
#[test]
#[ignore = "requires release workers, Windows Mandarin synthesis and independent local FFmpeg receivers"]
fn landscape_and_portrait_keep_the_same_spoken_programme() {
    check_native_programme(true);
}

#[cfg(windows)]
fn check_native_programme(mixed: bool) {
    let executable = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .expect("set ORANGE_TEST_PROGRAM_WORKER to the release media worker");
    let root = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = root.join(format!(
        "orange-native-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    eprintln!("Native programme evidence: {}", dir.display());
    let ports: Vec<_> = (0..if mixed { 3 } else { 2 })
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut a = receiver(&format!("{}/alpha", servers[0]), &dir, "native-a");
    let mut b = receiver(&format!("{}/beta", servers[1]), &dir, "native-b");
    let mut c = mixed.then(|| receiver(&format!("{}/gamma", servers[2]), &dir, "native-c"));
    let mut worker = Process(
        Command::new(&executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let character_id =
        std::env::var("ORANGE_TEST_CHARACTER").unwrap_or_else(|_| "orange-duck".into());
    let imported = std::env::var_os("ORANGE_TEST_VRM_FILE").map(PathBuf::from);
    let glb_pack = std::env::var_os("ORANGE_TEST_GLB_PACK").map(PathBuf::from);
    assert!(
        !(imported.is_some() && glb_pack.is_some()),
        "select one source asset"
    );
    let library = dir.join("versions");
    let asset = if let Some(path) = imported.as_ref().or(glb_pack.as_ref()) {
        let pack = orange_avatar::Pack::open(path, orange_avatar::Framing::UpperBody).unwrap();
        let digest = pack.install(&library).unwrap();
        orange_avatar::Asset::Directory {
            path: library.join(&digest),
            digest,
        }
    } else {
        orange_avatar::Asset::Builtin { id: character_id }
    };
    let grounded = std::env::var("ORANGE_TEST_GROUNDED").as_deref() == Ok("1");
    let review = std::env::var("ORANGE_TEST_REVIEW").as_deref() == Ok("1");
    let mut cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"test","control_token":CONTROL_KEY,
        "native":{"asset":asset,"name":"测试主播"},
        "destinations":[{"id":"a","server":servers[0],"stream_key":"alpha"},{"id":"b","server":servers[1],"stream_key":"beta"}]});
    if mixed {
        cfg["destinations"][1]["canvas"] = "portrait".into();
        cfg["destinations"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"c","server":servers[2],"stream_key":"gamma","canvas":"landscape"}));
    }
    if grounded {
        cfg["native"]["rundown"] = json!({"materials":{"cards":[
            {"code":"CUP-CHECK","kind":"product","title":"砂橘样杯","aliases":"砂橘杯","facts":"砂橘样杯的封签词是云杉九号，杯身是雾青色。","approved":true},
            {"code":"OTHER","kind":"product","title":"海蓝水壶","facts":"水壶为朱红色。","approved":true}
        ]}});
    }
    if mixed {
        cfg["native"]["rundown"]["show_captions"] = true.into();
    }
    if review {
        cfg["native"]["rundown"]["review_answers"] = true.into();
    }
    writeln!(worker.0.stdin.take().unwrap(), "{cfg}").unwrap();
    let (tx, rx) = mpsc::channel();
    let stdout = worker.0.stdout.take().unwrap();
    let mut log = File::create(dir.join("worker.ndjson")).unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            writeln!(log, "{line}").unwrap();
            if let Ok(e) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(e);
            }
        }
    });
    let listening = wait_event(&rx, |e| e["control"].is_string(), Duration::from_secs(10));
    let addr = listening["control"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut started = HashSet::new();
    while started.len() < servers.len() {
        let e = wait_event(
            &rx,
            |e| e["source"] == "failed" || e["state"] == "sending",
            deadline.saturating_duration_since(Instant::now()),
        );
        assert_ne!(e["source"], "failed", "{e}");
        started.insert(e["destination"].as_str().unwrap().to_owned());
    }
    std::thread::sleep(Duration::from_secs(1));
    let say = json!({"command":"speak","request_id":"test-turn-one","text":"欢迎来到动物主播工作室。今天让我们一起认识可爱的小伙伴。"});
    let sent = admin(addr, say.clone());
    let generation = sent["generation"].as_u64().unwrap();
    assert_eq!(admin(addr, say)["generation"], generation);
    let completed = wait_event(
        &rx,
        |e| e["cue"]["state"] == "finished" || e["cue"]["state"] == "failed",
        Duration::from_secs(30),
    );
    assert_eq!(completed["cue"]["state"], "finished", "{completed}");
    // Verify that an operator can reattach, monitor real programme pixels, and continue the same turn history.
    admin(addr, json!({"command":"snapshot","preview":true}));
    std::thread::sleep(Duration::from_millis(550));
    let watched = admin(addr, json!({"command":"snapshot","preview":true}));
    let jpeg = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        watched["preview"]["jpeg"].as_str().unwrap(),
    )
    .unwrap();
    let preview = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((preview.width(), preview.height()), (320, 180));
    assert_eq!(watched["programme"]["audio_encoders"], 1);
    assert_eq!(
        watched["programme"]["video_encoders"],
        if mixed { 2 } else { 1 }
    );
    if mixed {
        let vertical = admin(
            addr,
            json!({"command":"snapshot","preview":true,"canvas":"portrait"}),
        );
        let bytes = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            vertical["preview"]["jpeg"].as_str().unwrap(),
        )
        .unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (180, 320));
        assert_eq!(vertical["preview"]["canvas"], "portrait");
    }
    let mut answer_ranges = Vec::new();
    let mut review_silences = Vec::new();
    if let Ok(model) = std::env::var("ORANGE_TEST_NATIVE_MODEL") {
        let voice_input = std::env::var("ORANGE_TEST_VOICE_INPUT").as_deref() == Ok("1");
        if std::env::var("ORANGE_TEST_PREWARM").as_deref() == Ok("1") {
            let mut warm = orange_dialogue::Dialogue::open().unwrap();
            let start = Instant::now();
            warm.warm(&model);
            loop {
                match warm.poll() {
                    Some(orange_dialogue::Reply::Warmed(actual)) => {
                        assert_eq!(actual, model);
                        break;
                    }
                    Some(orange_dialogue::Reply::Error(err)) => panic!("preload: {err}"),
                    None => std::thread::sleep(Duration::from_millis(25)),
                    _ => panic!("unexpected prewarm response"),
                }
                assert!(start.elapsed() < Duration::from_secs(190));
            }
            eprintln!(
                "Operator model prewarm took {:.2}s before voice input",
                start.elapsed().as_secs_f64()
            );
        }
        let (questions, expected) = if grounded {
            (
                [
                    "砂橘杯的封签词是什么？只说封签词。",
                    "它的杯身是什么颜色？只说颜色。",
                ],
                "雾青",
            )
        } else if voice_input {
            (
                [
                    "我最喜欢的水果是苹果。请回答收到。",
                    "我最喜欢的水果是什么？",
                ],
                "苹果",
            )
        } else {
            (
                [
                    "请记住我今天的代号是蓝桃七号，只回答收到。",
                    "我刚才告诉你的代号是什么？只说代号。",
                ],
                "蓝桃七号",
            )
        };
        for (key, sentence) in ["qa-one", "qa-two"].into_iter().zip(questions) {
            let (question, submitted) = if voice_input {
                let audio = orange_voice::programme_pcm(sentence, &|| false)
                    .unwrap()
                    .unwrap();
                let input: Vec<_> = audio.into_iter().map(|s| f32::from(s) / 32768.).collect();
                let submitted = Instant::now();
                let pcm = orange_voice::recognition::resample(&input, 48000).unwrap();
                let transcript = orange_voice::recognition::transcribe(&pcm, || false)
                    .unwrap()
                    .unwrap();
                eprintln!(
                    "ASR {key} ({:.0} ms): {transcript}",
                    submitted.elapsed().as_secs_f64() * 1000.
                );
                (transcript, submitted)
            } else {
                (sentence.to_owned(), Instant::now())
            };
            let requested = admin(
                addr,
                json!({"command":"ask","request_id":key,"model":model,"question":question}),
            );
            let id = requested["generation"].as_u64().unwrap();
            let reviewed = if review {
                let draft = wait_event(
                    &rx,
                    |e| {
                        e["cue"]["generation"] == id
                            && matches!(
                                e["cue"]["state"].as_str(),
                                Some("awaiting_review" | "failed")
                            )
                    },
                    Duration::from_secs(205),
                );
                assert_eq!(draft["cue"]["state"], "awaiting_review", "{draft}");
                assert!(
                    draft["cue"].get("draft").is_none(),
                    "private draft appeared in diagnostic event"
                );
                let snapshot = admin(addr, json!({"command":"snapshot"}));
                let original = snapshot["cue"]["draft"].as_str().unwrap();
                if grounded {
                    assert!(
                        original.contains(if key == "qa-one" {
                            "云杉九号"
                        } else {
                            "雾青"
                        }),
                        "unexpected grounded draft: {original}"
                    );
                }
                assert!(snapshot["cue"].get("start_sample_48k").is_none());
                let mark = wait_event(
                    &rx,
                    |e| e["programme"]["rendering"] == true,
                    Duration::from_secs(4),
                )["programme"]["sample_48k"]
                    .as_u64()
                    .unwrap();
                wait_event(
                    &rx,
                    |e| {
                        e["programme"]["sample_48k"]
                            .as_u64()
                            .is_some_and(|s| s >= mark + 48000)
                    },
                    Duration::from_secs(4),
                );
                review_silences.push(mark);
                let edited = format!("经确认，{original}");
                let approval = json!({"command":"review","generation":id,"text":edited});
                assert_eq!(admin(addr, approval.clone())["reviewed"], id);
                assert_eq!(admin(addr, approval)["reviewed"], id);
                Some(edited)
            } else {
                None
            };
            let speaking = wait_event(
                &rx,
                |e| {
                    e["cue"]["generation"] == id
                        && matches!(e["cue"]["state"].as_str(), Some("speaking" | "failed"))
                },
                Duration::from_secs(210),
            );
            assert_eq!(speaking["cue"]["state"], "speaking", "{speaking}");
            eprintln!(
                "{key}: input ended to programme audio block {:.2}s",
                submitted.elapsed().as_secs_f64()
            );
            let done = wait_event(
                &rx,
                |e| {
                    e["cue"]["generation"] == id
                        && matches!(e["cue"]["state"].as_str(), Some("finished" | "failed"))
                },
                Duration::from_secs(210),
            );
            assert_eq!(done["cue"]["state"], "finished", "{done}");
            let live = admin(addr, json!({"command":"snapshot"}));
            let answer = live["cue"]["utterance"].as_str().unwrap();
            if let Some(expected) = reviewed {
                assert_eq!(answer, expected);
            }
            let cue = &live["cue"];
            if grounded {
                assert_eq!(cue["material_refs"], json!(["CUP-CHECK"]));
                if key == "qa-one" {
                    assert!(
                        answer.contains("云杉九号"),
                        "unverified product response: {answer}"
                    );
                }
            }
            answer_ranges.push((
                cue["start_sample_48k"].as_u64().unwrap(),
                cue["samples"].as_u64().unwrap(),
            ));
            if key == "qa-two" {
                assert!(
                    answer.contains(expected),
                    "unexpected live response: {answer}"
                );
            }
            eprintln!(
                "{model} {key} ({} spoken clauses): {answer}",
                cue["clauses"]
            );
        }
        if review {
            let id=admin(addr,json!({"command":"ask","request_id":"discarded","model":model,"question":"请说一句欢迎词"}))["generation"].as_u64().unwrap();
            wait_event(
                &rx,
                |e| e["cue"]["generation"] == id && e["cue"]["state"] == "awaiting_review",
                Duration::from_secs(190),
            );
            assert_eq!(
                admin(
                    addr,
                    json!({"command":"review","generation":id,"text":null})
                )["reviewed"],
                id
            );
            let state = admin(addr, json!({"command":"snapshot"}));
            assert_eq!(state["cue"]["state"], "rejected");
            assert!(state["cue"].get("start_sample_48k").is_none());
        }
        assert_eq!(
            admin(
                addr,
                json!({"command":"speak","request_id":"test-turn-one","text":"欢迎来到动物主播工作室。今天让我们一起认识可爱的小伙伴。"})
            )["generation"],
            generation
        );
    }
    std::thread::sleep(Duration::from_secs(1));
    let interrupted = admin(
        addr,
        json!({"command":"speak","request_id":"test-turn-two","text":"这是一段用来验证直播打断的播报。".repeat(5)}),
    );
    let speech = wait_event(
        &rx,
        |e| e["cue"]["state"] == "speaking",
        Duration::from_secs(10),
    );
    assert_eq!(speech["cue"]["generation"], interrupted["generation"]);
    std::thread::sleep(Duration::from_millis(550));
    assert_eq!(
        admin(addr, json!({"command":"interrupt"}))["interrupted"],
        true
    );
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        admin(addr, json!({"command":"snapshot"}))["cue"]["state"],
        "cancelled"
    );
    let next_frame = imported.as_ref().map(|path| {
        let next = orange_avatar::Pack::open(path, orange_avatar::Framing::Full).unwrap();
        let second = next.install(&library).unwrap();
        assert!(matches!(&asset,orange_avatar::Asset::Directory{digest,..} if digest!=&second));
        next.load()
            .unwrap()
            .render(Default::default(), 320, 180)
            .unwrap()
    });
    let previous_pid = admin(addr, json!({"command":"snapshot"}))["programme"]["renderer_pid"]
        .as_u64()
        .unwrap();
    stop_test_renderer(
        previous_pid as u32,
        &Path::new(&executable).with_file_name("orange-avatar-worker.exe"),
    );
    wait_event(
        &rx,
        |e| e["programme"]["state"] == "fallback",
        Duration::from_secs(2),
    );
    let restored = wait_event(
        &rx,
        |e| {
            e["programme"]["rendering"] == true
                && e["programme"]["renderer_pid"]
                    .as_u64()
                    .is_some_and(|p| p != previous_pid)
        },
        Duration::from_secs(8),
    );
    assert!(restored["programme"]["frame"].as_u64().unwrap() > 0);
    if let Some(next) = next_frame {
        let old = asset
            .read()
            .unwrap()
            .load()
            .unwrap()
            .render(Default::default(), 320, 180)
            .unwrap();
        let cutoff = restored["programme"]["sample_48k"].as_u64().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let bytes = loop {
            let snap = admin(addr, json!({"command":"snapshot","preview":true}));
            if snap["preview"]["sample_48k"]
                .as_u64()
                .is_some_and(|v| v > cutoff)
            {
                break base64::Engine::decode(
                    &base64::engine::general_purpose::STANDARD,
                    snap["preview"]["jpeg"].as_str().unwrap(),
                )
                .unwrap();
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(80));
        };
        let received = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let distance = |reference: &image::RgbaImage| -> u64 {
            received
                .pixels()
                .zip(reference.pixels())
                .map(|(r, p)| (0..3).map(|i| u64::from(r[i].abs_diff(p[i]))).sum::<u64>())
                .sum()
        };
        assert!(
            distance(&old) * 2 < distance(&next),
            "restarted renderer selected the newly published camera"
        );
        eprintln!(
            "Restored programme retained its frozen upper-body VRM after publication of a full-body revision"
        );
    }
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(admin(addr, json!({"command":"shutdown"}))["stopping"], true);
    let end = Instant::now() + Duration::from_secs(6);
    for p in [&mut worker, &mut a, &mut b]
        .into_iter()
        .chain(c.iter_mut())
    {
        while p.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let actor = asset.read().unwrap().load().unwrap();
    let mut reference_audio = std::collections::BTreeMap::new();
    let mut reference_video = std::collections::BTreeMap::new();
    for (output_index, name) in ["native-a", "native-b", "native-c"]
        .into_iter()
        .take(servers.len())
        .enumerate()
    {
        let portrait = mixed && output_index == 1;
        let (width, height) = if portrait { (180, 320) } else { (320, 180) };
        // The idle animation also moves the head. Compare jaw poses at the decoded
        // frame's programme time rather than classifying head motion as speech.
        let cycle = actor.idle_cycle_ms().unwrap_or(1);
        let phases = if actor.idle_cycle_ms().is_some() {
            24
        } else {
            1
        };
        let controls: Vec<_> = (0..phases)
            .map(|n| mouth_pixels(&actor, width, height, n * cycle / phases))
            .collect();
        let path = dir.join(format!("{name}.flv"));
        let probe = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let info: Value = serde_json::from_slice(&probe.stdout).unwrap();
        assert_eq!(info["streams"][0]["width"], width * 4);
        assert_eq!(info["streams"][0]["height"], height * 4);
        let vp = packets(&path, "v:0");
        let ap = packets(&path, "a:0");
        let offset_ms = watched["destinations"][output_index]["source_origin_ms"]
            .as_u64()
            .unwrap();
        for (pkts, archive, same) in [
            (&ap, &mut reference_audio, true),
            (&vp, &mut reference_video, !portrait),
        ] {
            let mut compared = 0;
            let mut different = 0;
            for packet in pkts {
                let stamp = (seconds(packet) * 1000.).round() as u64 + offset_ms;
                let digest = packet["data_hash"].as_str().unwrap();
                if output_index == 0 {
                    archive.insert(stamp, digest.to_owned());
                } else if let Some(expected) = archive.get(&stamp) {
                    if same {
                        assert_eq!(digest, expected);
                    } else if digest != expected {
                        different += 1;
                    }
                    compared += 1;
                }
            }
            if output_index > 0 {
                assert!(
                    compared > 125,
                    "insufficient packets on common clock: {compared}"
                );
            }
            if !same {
                assert!(different > 125);
            }
        }
        assert!(vp.len() > 125 && ap.len() > 250);
        assert!(vp[0]["flags"].as_str().unwrap().contains('K'));
        let rgb = decode(
            &path,
            &[
                "-map",
                "0:v:0",
                "-vf",
                &format!("scale={width}:{height}"),
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        let audio = decode(
            &path,
            &["-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "s16le"],
        );
        let pcm: Vec<i16> = audio
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes(*s))
            .collect();
        let frames = rgb.as_chunks::<{ 320 * 180 * 3 }>().0.iter();
        assert_eq!(frames.len(), vp.len());
        let mut first_mouth = None;
        let mut voiced_frames = 0;
        let mut slate_frames = 0;
        for (i, frame) in frames.enumerate() {
            let corner = &frame[..3];
            if corner.iter().all(|c| *c < 65) {
                slate_frames += 1;
                continue;
            }
            let mut distance = [0u64; 3];
            let source_ms = (seconds(&vp[i]) * 1000.).round() as u64 + offset_ms;
            let phase = ((source_ms % cycle) * phases + cycle / 2) / cycle % phases;
            for pixel in &controls[phase as usize] {
                for (sum, reference) in distance.iter_mut().zip(&pixel.rgb) {
                    for channel in 0..3 {
                        *sum +=
                            u64::from(frame[pixel.offset + channel].abs_diff(reference[channel]));
                    }
                }
            }
            if distance[0] > distance[1].min(distance[2]) {
                first_mouth.get_or_insert(seconds(&vp[i]));
                voiced_frames += 1;
            }
        }
        let rms = |block: &[i16]| {
            (block.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / block.len() as f64).sqrt()
        };
        let first_audio = pcm
            .chunks(960)
            .position(|p| rms(p) > 650.)
            .expect("no decoded speech") as f64
            * 0.020
            + seconds(&ap[0]);
        let origin = watched["destinations"][output_index]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        let audio_offset = (seconds(&ap[0]) * 48_000.).round() as u64;
        for mark in &review_silences {
            let start = (mark + 9600 - origin - audio_offset) as usize;
            assert!(
                rms(&pcm[start..start + 24000]) < 30.,
                "unapproved reply reached {name}"
            );
        }
        for &(start_sample, length) in &answer_ranges {
            let lo = (start_sample - origin - audio_offset) as usize;
            let hi = lo + length as usize;
            assert!(
                rms(&pcm[lo..hi]) > 300.,
                "model response missing from {name}"
            );
        }
        let onset_diff = (first_audio - first_mouth.expect("no decoded mouth motion")).abs();
        assert!(
            voiced_frames > 12 && onset_diff <= 0.100,
            "{name}: mouth frames {voiced_frames}, onset delta {onset_diff}"
        );
        assert!(
            pcm.len() > 48_000 && rms(&pcm[pcm.len() - 48_000..]) < 30.,
            "speech continued after interrupt"
        );
        assert!(slate_frames >= 20, "{name}: missing encoded fallback slate");
        assert!(
            vp.windows(2).all(|w| {
                let gap = seconds(&w[1]) - seconds(&w[0]);
                gap > 0. && gap < 0.041
            }),
            "video timestamp discontinuity"
        );
        eprintln!(
            "{name}: {} video / {} audio packets, {} voiced mouth frames, onset delta {:.1} ms, final second quiet",
            vp.len(),
            ap.len(),
            voiced_frames,
            onset_diff * 1000.
        );
    }
}
#[cfg(windows)]
struct MouthPixel {
    offset: usize,
    rgb: [[u8; 3]; 3],
}
#[cfg(windows)]
fn mouth_pixels(actor: &orange_avatar::Character, w: u32, h: u32, time_ms: u64) -> Vec<MouthPixel> {
    let refs = [0, 30, 100].map(|mouth| {
        actor
            .render(
                orange_avatar::Pose {
                    mouth,
                    time_ms,
                    ..Default::default()
                },
                w,
                h,
            )
            .unwrap()
    });
    let mut pixels = vec![];
    for (i, p) in refs[0].pixels().enumerate() {
        let open = &refs[2].as_raw()[i * 4..i * 4 + 3];
        if (0..3)
            .map(|c| u16::from(p[c].abs_diff(open[c])))
            .sum::<u16>()
            > 48
        {
            let rgb =
                std::array::from_fn(|n| refs[n].as_raw()[i * 4..i * 4 + 3].try_into().unwrap());
            pixels.push(MouthPixel { offset: i * 3, rgb });
        }
    }
    assert!(
        pixels.len() > 20,
        "insufficient visible mouth motion at {w}×{h} ({})",
        pixels.len()
    );
    pixels
}

fn admin(addr: &str, mut cmd: Value) -> Value {
    cmd["token"] = CONTROL_KEY.into();
    let mut conn = TcpStream::connect(addr).unwrap();
    let timeout = if matches!(
        cmd["command"].as_str(),
        Some("take_scene" | "arm_scene" | "preload_scene")
    ) {
        16
    } else {
        2
    };
    conn.set_read_timeout(Some(Duration::from_secs(timeout)))
        .unwrap();
    writeln!(conn, "{cmd}").unwrap();
    let mut line = String::new();
    BufReader::new(conn).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "independent FFmpeg network interop and 60-second outage"]
async fn healthy_destination_is_continuous_and_failed_destination_resumes() {
    let dir = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "orange-relay-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
    std::fs::create_dir(&dir).unwrap();
    eprintln!("Capture evidence: {}", dir.display());
    // Keep one address for the whole outage. On Windows the restarted
    // FFmpeg listener may fail to bind the previous port (WSAEACCES).
    // Each independent receiver instead listens on its own loopback port.
    let gate = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sockets = [(); 4].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [healthy, first, recovered, resumed] = sockets.map(|p| p.local_addr().unwrap());
    let servers = [healthy, gate.local_addr().unwrap()].map(|a| format!("rtmp://{a}/live"));
    let (route, mut changes) = tokio::sync::watch::channel(Some(first));
    let relay = tokio::spawn(async move {
        while let Ok((mut client, peer)) = gate.accept().await {
            assert!(peer.ip().is_loopback());
            let Some(addr) = *changes.borrow_and_update() else {
                // Actively reject every new session during the outage.
                continue;
            };
            assert!(addr.ip().is_loopback());
            if let Ok(mut backend) = tokio::net::TcpStream::connect(addr).await {
                tokio::select! {
                    _=changes.changed()=>{},
                    _=tokio::io::copy_bidirectional(&mut client,&mut backend)=>{}
                }
            }
        }
    });
    let mut a = receiver(&format!("{}/one", servers[0]), &dir, "healthy");
    let b = receiver(&format!("rtmp://{first}/live/two"), &dir, "before");
    let mut worker = Process(
        Command::new(profiles::worker())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let config = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"test","control_token":CONTROL_KEY,
        "destinations":[{"id":"a","server":servers[0],"stream_key":"one"},{"id":"b","server":servers[1],"stream_key":"two"}]});
    writeln!(worker.0.stdin.as_mut().unwrap(), "{config}").unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let mut log = File::create(dir.join("worker.ndjson")).unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            writeln!(log, "{line}").unwrap();
            if let Ok(event) = serde_json::from_str(&line) {
                let _ = tx.send(event);
            }
        }
    });
    let listening = wait_event(&rx, |e| e["listening"].is_string(), Duration::from_secs(5));
    let ingest = format!(
        "rtmp://{}/live/test",
        listening["listening"].as_str().unwrap()
    );
    let admin_addr = listening["control"].as_str().unwrap();
    let mut source = Process(
        tool("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "warning",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=997:sample_rate=48000",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-g",
                "25",
                "-keyint_min",
                "25",
                "-sc_threshold",
                "0",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-f",
                "flv",
                &ingest,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(dir.join("source.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    let sending = |e: &Value, id: &str| e["destination"] == id && e["state"] == "sending";
    let mut active = HashSet::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while active.len() < 2 {
        let e = wait_event(
            &rx,
            |e| sending(e, "a") || sending(e, "b"),
            deadline.saturating_duration_since(Instant::now()),
        );
        active.insert(e["destination"].as_str().unwrap().to_owned());
    }
    std::thread::sleep(Duration::from_secs(3));
    drop(worker.0.stdin.take());
    let snapshot = admin(admin_addr, json!({"command":"snapshot"}));
    assert_eq!(snapshot["source"], "publishing");
    assert_eq!(snapshot["destinations"].as_array().unwrap().len(), 2);
    route.send_replace(None);
    drop(b);
    wait_event(
        &rx,
        |e| e["destination"] == "b" && e["state"] == "retrying",
        Duration::from_secs(8),
    );
    std::thread::sleep(Duration::from_secs(60));
    let recovery = Instant::now();
    let mut b2 = receiver(&format!("rtmp://{recovered}/live/two"), &dir, "recovered");
    route.send_replace(Some(recovered));
    wait_event(&rx, |e| sending(e, "b"), Duration::from_secs(30));
    let recovered_in = recovery.elapsed();
    // Measure receiver recovery while publishing, not just the first write.
    // Read the flushed local FLV up to the first decoded test-pattern frame.
    loop {
        let frame = tool("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-probesize",
                "32768",
                "-analyzeduration",
                "100000",
                "-i",
            ])
            .arg(dir.join("recovered.flv"))
            .args([
                "-frames:v",
                "1",
                "-an",
                "-vf",
                "scale=16:16",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
        assert!(
            recovery.elapsed() < Duration::from_secs(30),
            "no decoded frame within 30 seconds"
        );
        if frame.status.success()
            && frame.stdout.len() == 256
            && frame.stdout.iter().min() != frame.stdout.iter().max()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let decoded_in = recovery.elapsed();
    let during = admin(admin_addr, json!({"command":"snapshot"}));
    let target = |s: &Value, id: &str| {
        s["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == id)
            .unwrap()
            .clone()
    };
    let healthy = target(&during, "a");
    assert_eq!(healthy["connection"], target(&snapshot, "a")["connection"]);
    assert_eq!(healthy["quality"]["skipped_frames"], 0);
    assert_eq!(healthy["quality"]["retries"], 0);
    let restored = target(&during, "b");
    assert_ne!(restored["connection"], target(&snapshot, "b")["connection"]);
    assert!(restored["retry_ticket"].is_null());
    std::thread::sleep(Duration::from_secs(3));
    let stopped = admin(
        admin_addr,
        json!({"command":"set_enabled","id":"b","enabled":false}),
    );
    assert_eq!(stopped["enabled"], false);
    wait_event(
        &rx,
        |e| e["state"] == "stopped" && e["destination"] == "b",
        Duration::from_secs(3),
    );
    let mut b3 = receiver(&format!("rtmp://{resumed}/live/two"), &dir, "resumed");
    route.send_replace(Some(resumed));
    admin(
        admin_addr,
        json!({"command":"set_enabled","id":"b","enabled":true}),
    );
    wait_event(&rx, |e| sending(e, "b"), Duration::from_secs(10));
    std::thread::sleep(Duration::from_secs(3));
    source.0.stdin.as_mut().unwrap().write_all(b"q\n").unwrap();
    let end = Instant::now() + Duration::from_secs(6);
    while source.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "source did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
    let end = Instant::now() + Duration::from_secs(8);
    for receiver in [&mut a, &mut b2, &mut b3] {
        while receiver.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "receiver did not finish");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    relay.abort();
    for capture in ["healthy", "before", "recovered", "resumed"] {
        let out = tool("ffmpeg")
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(dir.join(format!("{capture}.flv")))
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{capture}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let mut results = json!({"version":env!("CARGO_PKG_VERSION"),"outage_seconds":60,
        "send_ms":recovered_in.as_millis(),"decoded_ms":decoded_in.as_millis(),
        "healthy_retries":healthy["quality"]["retries"],"retries":restored["quality"]["retries"]});
    for (track, limit) in [("v:0", 0.041), ("a:0", 0.023)] {
        let main = packets(&dir.join("healthy.flv"), track);
        let span = seconds(main.last().unwrap()) - seconds(&main[0]);
        assert!(span > 65.0);
        let gaps = main.windows(2).map(|p| seconds(&p[1]) - seconds(&p[0]));
        let mut max_gap = f64::default();
        for gap in gaps {
            assert!(gap > 0.0 && gap < limit, "{track} gap {gap}");
            max_gap = max_gap.max(gap);
        }
        let hashes: HashSet<_> = main
            .iter()
            .map(|p| p["data_hash"].as_str().unwrap())
            .collect();
        let recovered = packets(&dir.join("recovered.flv"), track);
        assert!(recovered.len() > 45 && seconds(&recovered[0]) < 0.1);
        assert!(
            recovered
                .iter()
                .all(|p| hashes.contains(p["data_hash"].as_str().unwrap()))
        );
        if track == "v:0" {
            assert!(recovered[0]["flags"].as_str().unwrap().contains('K'));
        }
        results[track] = json!({"packets":main.len(),"recovered":recovered.len(),
            "span_ms":(span*1000.).round() as u64,"max_gap_ms":(max_gap*1000.).round() as u64});
        eprintln!(
            "{track}: {} healthy packets, span={span:.3}s max_gap={max_gap:.3}s, {} matching recovered packets, reconnect={recovered_in:?}",
            main.len(),
            recovered.len()
        );
    }
    println!("Receiver recovery {results}");
}
