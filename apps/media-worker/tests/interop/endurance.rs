//! Controlled receivers only. This never uses a configured room or a real service.
use super::{
    calibration::{evidence, independent},
    pattern::{start_executable, wait_exit},
    profiles::{ID, config, finish, worker},
    *,
};
use orange_program::{calibration::Span, mix::Levels, video::Profile};
use orange_sessions::timeline::Outcome;
use std::os::windows::io::AsRawHandle;
use windows::Win32::{
    Foundation::{FILETIME, HANDLE},
    System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetProcessTimes,
    },
};

fn usage(worker: &Process) -> Value {
    let h = HANDLE(worker.0.as_raw_handle());
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // The owned child keeps the process handle live while both counters are sampled.
    unsafe {
        GetProcessMemoryInfo(h, &mut counters, counters.cb).unwrap();
        GetProcessTimes(h, created, ended, kernel, user).unwrap();
    }
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    json!({"rss_bytes":counters.WorkingSetSize,"peak_rss_bytes":counters.PeakWorkingSetSize,
        "cpu_ms":(ticks(*kernel)+ticks(*user))/10000})
}
fn route<'a>(s: &'a Value, name: &str) -> &'a Value {
    s["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["destination"] == name)
        .unwrap()
}
fn inspect(path: &Path) -> Value {
    let video = packets(path, "v");
    let audio = packets(path, "a");
    assert!(video[0]["flags"].as_str().unwrap().contains('K'));
    assert!(
        video
            .windows(2)
            .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.040).abs() < 0.001)
    );
    assert!(
        audio
            .windows(2)
            .all(|w| (0.020..0.023).contains(&(seconds(&w[1]) - seconds(&w[0]))))
    );
    decode(path, &["-map", "0:v:0", "-map", "0:a:0", "-f", "null"]);
    json!({"video_packets":video.len(),"audio_packets":audio.len(),"last_video_s":seconds(video.last().unwrap())})
}
#[test]
#[ignore = "145 s real-time local 720p25 dual send with receiver interruption and independent decoding"]
fn timeline_observes_outage_while_healthy_receiver_keeps_clock() {
    let tmp = tempfile::tempdir().unwrap();
    let proof = evidence("timeline");
    let root = proof.as_deref().unwrap_or(tmp.path());
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut healthy = receiver(&format!("{}/check", servers[0]), root, "healthy");
    let mut flaky = receiver(&format!("{}/check", servers[1]), root, "before");
    let spec = Profile::default();
    let mut cfg = config(tmp.path(), &spec);
    cfg["test_pattern"] = json!({"tone":true});
    cfg["mix"] = json!({});
    cfg["recording"]["container"] = "mp4".into();
    cfg["recording"]["segment_seconds"] = json!(300);
    let (mut process, addr) = start_executable(
        &worker(),
        tmp.path(),
        json!([
            {"id":"stable","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"changing","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let mut log = File::create(root.join("metrics.jsonl")).unwrap();
    let started = Instant::now();
    let mut disconnected = false;
    let mut restored = None;
    let mut recovered = None;
    let mut changed = false;
    let mut original = None;
    let mut observed_retry = false;
    let mut n = 0;
    loop {
        let s = admin(&addr, json!({"command":"snapshot"}));
        let at = started.elapsed();
        assert!(at < Duration::from_secs(215), "{s}");
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        let a = route(&s, "stable");
        let b = route(&s, "changing");
        if at.as_secs() >= 4 {
            assert_eq!(a["state"], "sending", "{a}");
            assert_eq!(
                a["connection"],
                *original.get_or_insert(a["connection"].clone())
            );
        }
        if at.as_secs() >= n {
            writeln!(log,"{}",json!({"at_ms":at.as_millis(),"process":usage(&process),
                "recording_queue_bytes":s["recording"]["queued_bytes"],"frame":s["programme"]["frame"],"actual_fps":s["programme"]["actual_fps"],
                "healthy":a["quality"],"other":b["quality"],"other_state":b["state"]})).unwrap();
            log.flush().unwrap();
            n = at.as_secs() + 1;
        }
        if !disconnected && at.as_secs() >= 57 {
            assert_eq!(b["state"], "sending");
            // Terminate only the isolated FFmpeg receiver we spawned above.
            flaky.0.kill().unwrap();
            flaky.0.wait().unwrap();
            disconnected = true;
        }
        if disconnected && b["state"] == "retrying" {
            observed_retry = true;
        }
        if restored.is_none() && at.as_secs() >= 63 {
            assert!(observed_retry);
            restored = Some(Instant::now());
            flaky = receiver(&format!("{}/check", servers[1]), root, "after");
        }
        if let Some(back) = restored
            && recovered.is_none()
            && b["state"] == "sending"
            && root
                .join("after.flv")
                .metadata()
                .is_ok_and(|m| m.len() > 2048)
        {
            recovered = Some(back.elapsed().as_millis());
        }
        let position = s["recording"]["duration_ms"].as_u64().unwrap_or_default();
        if !changed && position >= 123300 {
            let mut levels = Levels::default();
            levels.effects.media_ms = 160;
            let ack = admin(
                &addr,
                json!({"session_id":ID,"command":"set_levels","expected":0,"levels":levels}),
            );
            assert_eq!(ack["version"], 1);
            changed = true;
        }
        if position >= 145000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let elapsed = started.elapsed();
    let file = finish(&mut process, &addr, tmp.path(), &spec);
    wait_exit(&mut healthy);
    wait_exit(&mut flaky);
    std::fs::copy(&file, root.join("programme.mp4")).unwrap();
    let profile = tmp.path().join("Orange Streaming");
    let result = orange_sessions::record(&profile, 1, ID).unwrap();
    let mut diag = vec![];
    orange_sessions::export(&profile, 1, ID, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert!(!text.contains("127.0.0.1") && !text.contains("changing") && !text.contains("stable"));
    std::fs::write(root.join("diagnostics.jsonl"), text).unwrap();
    assert_eq!(result.lost, 0);
    let a = result.outputs.iter().find(|o| o.id == "stable").unwrap();
    let b = result.outputs.iter().find(|o| o.id == "changing").unwrap();
    for o in [a, b] {
        assert!(o.minutes.len() >= 3);
        assert_eq!(
            o.minutes.iter().map(|m| m.media_bytes).sum::<u64>(),
            o.bytes
        );
        assert_eq!(o.minutes.iter().map(|m| m.retries).sum::<u64>(), o.retries);
    }
    assert!(a.interruptions.is_empty() && a.retries == 0);
    assert!(
        a.minutes
            .iter()
            .all(|m| m.skipped_frames == 0 && m.lagged_packets == 0)
    );
    assert_eq!(b.interruptions.len(), 1);
    let gap = &b.interruptions[0];
    assert!(gap.was_sending && gap.outcome == Outcome::Resumed && gap.retries >= 2);
    assert!(gap.end_ms.unwrap() > gap.start_ms + 4000);
    assert!(recovered.is_some_and(|ms| ms < 30000));
    let wide = inspect(&root.join("healthy.flv"));
    assert!(wide["video_packets"].as_u64().unwrap() > 3500);
    let tall = inspect(&root.join("after.flv"));
    let quick = orange_capture::player::measure_sync(&file, |_| true).unwrap();
    let full = orange_capture::player::measure_sync_span(&file, Span::Full, |_| true).unwrap();
    std::fs::write(
        root.join("sync.json"),
        serde_json::to_vec_pretty(&full).unwrap(),
    )
    .unwrap();
    assert!(quick.truncated && quick.abs_p95_ms <= 6.);
    assert!(!full.truncated && full.minutes.len() == 3);
    assert_eq!(full.missing, 0);
    assert!(full.minutes[2].beyond_100ms >= 18);
    assert!((full.abs_p95_ms - 160.).abs() < 6.);
    independent(&file, &full);
    let report = json!({"elapsed_ms":elapsed.as_millis(),"receivers":"local_loopback","healthy":wide,"after":tall,
        "sender_gap":gap,"receiver_restart_to_data_ms":recovered,"quick_p95_ms":quick.abs_p95_ms,"full_p95_ms":full.abs_p95_ms,
        "pairs":full.pairs.len(),"minutes":full.minutes,"gpu_memory_measured":result.resources.iter().any(|m|m.graphics.is_some()||m.peak_dedicated_bytes.is_some())});
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    eprintln!("{report}");
}

// Unlike the short tests, stream the decoded frames and audio directly into the
// analyser. Do not materialise hours of raw video, PCM or per-packet JSON.
fn check_soak_file(path: &Path, seconds: u64) -> Value {
    use orange_program::calibration::Detector;
    use std::io::Read;
    let mut probe = Process(
        tool("ffprobe")
            .args([
                "-v",
                "error",
                "-show_packets",
                "-show_entries",
                "packet=codec_type,dts_time,flags",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut counts = [0_u64; 2];
    let mut first = [0_i64; 2];
    for line in BufReader::new(probe.0.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        let mut fields = line.split(',');
        let k = match fields.next() {
            Some("video") => 0,
            Some("audio") => 1,
            _ => continue,
        };
        let pts = (fields.next().unwrap().parse::<f64>().unwrap() * 48000.).round() as i64;
        if counts[k] == 0 {
            first[k] = pts;
            if k == 0 {
                assert!(fields.next().unwrap().contains('K'));
            }
        }
        let ideal = first[k] + counts[k] as i64 * [1920, 1024][k];
        assert!(
            (pts - ideal).abs() <= 60,
            "track {k} packet {} time {pts} vs {ideal}",
            counts[k]
        );
        counts[k] += 1;
    }
    assert!(probe.0.wait().unwrap().success());
    assert!(
        counts[0] >= seconds * 25 && counts[1] * 1024 >= seconds * 48000,
        "{counts:?}"
    );
    let mut check = Detector::new(Span::Full);
    let reader = |args: &[&str]| {
        Process(
            tool("ffmpeg")
                .args(["-v", "error", "-nostdin", "-xerror", "-i"])
                .arg(path)
                .args(args)
                .arg("-")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    };
    let mut video = reader(&[
        "-an",
        "-vf",
        "scale=64:36:flags=neighbor",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgba",
        "-f",
        "rawvideo",
    ]);
    let mut out = BufReader::new(video.0.stdout.take().unwrap());
    let mut img = image::RgbaImage::new(64, 36);
    for i in 0..counts[0] {
        out.read_exact(img.as_mut()).unwrap();
        check.video(first[0] + i as i64 * 1920, &img);
    }
    assert_eq!(out.read(&mut [0; 1]).unwrap(), 0);
    assert!(video.0.wait().unwrap().success());
    let mut audio = reader(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let mut out = BufReader::new(audio.0.stdout.take().unwrap());
    let mut n = 0;
    loop {
        let mut bytes = [0u8; 3840];
        let mut i = 0;
        while i < bytes.len() {
            let size = out.read(&mut bytes[i..]).unwrap();
            if size == 0 {
                break;
            }
            i += size;
        }
        if i == 0 {
            break;
        }
        assert!(i.is_multiple_of(2));
        let pcm = std::array::from_fn(|i| i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]));
        check.audio(first[1] + n, &pcm);
        n += (i / 2) as i64;
    }
    assert!(audio.0.wait().unwrap().success());
    assert!((n - counts[1] as i64 * 1024).abs() <= 1024);
    let report = check.finish(counts[0] as i64 * 1920).unwrap();
    std::fs::write(
        path.with_extension("sync.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    assert!(
        report.pairs.len() as u64 >= seconds - 2 && report.missing == 0,
        "missing {} of {seconds}",
        report.missing
    );
    assert!(report.abs_p95_ms <= 100.);
    let first_ms = report.pairs.first().unwrap().offset_ms;
    let last_ms = report.pairs.last().unwrap().offset_ms;
    assert!((first_ms - last_ms).abs() < 10. && report.change_ms.unwrap_or_default().abs() < 10.);
    json!({"video_frames":counts[0],"audio_packets":counts[1],"measurements":report.pairs.len(),"abs_p95_ms":report.abs_p95_ms,"first_ms":first_ms,"last_ms":last_ms,"change_ms":report.change_ms})
}
fn free_space(path: &Path) -> u64 {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut bytes = 0;
    unsafe {
        GetDiskFreeSpaceExW(
            &HSTRING::from(path.as_os_str()),
            Some(&mut bytes),
            None,
            None,
        )
        .unwrap();
    }
    bytes
}
#[test]
#[ignore = "explicit ORANGE_LOCAL_SOAK_SECONDS, isolated 720p25 pattern, two local FFmpeg receivers"]
fn controlled_dual_output_soak() {
    let seconds: u64 = std::env::var("ORANGE_LOCAL_SOAK_SECONDS")
        .expect("set duration explicitly")
        .parse()
        .unwrap();
    assert!((15..=14400).contains(&seconds));
    let root = evidence("soak").expect("set ORANGE_TEST_NATIVE_EVIDENCE");
    assert!(free_space(&root) > 3 * 1024 * 1024 * 1024);
    let tmp = tempfile::tempdir().unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut receivers = [0, 1].map(|i| {
        receiver_with_log(
            &format!("{}/check", servers[i]),
            &root,
            &format!("out{i}"),
            Stdio::piped(),
        )
    });
    // Timestamp diagnostics on arrival without changing FFmpeg's severity
    // or interpreting a receiver log as a missing packet on the sender.
    let logs = [0, 1].map(|i| {
        let pipe = receivers[i].0.stderr.take().unwrap();
        let mut file = File::create(root.join(format!("out{i}.log"))).unwrap();
        std::thread::spawn(move || {
            let mut first = None;
            let mut count = 0u64;
            for line in BufReader::new(pipe).lines() {
                let line = line.unwrap();
                if line.contains("Error during demuxing: I/O error") {
                    first.get_or_insert_with(Instant::now);
                    count += 1;
                }
                writeln!(file, "{line}").unwrap();
            }
            (first, count)
        })
    });
    let mut profile = Profile::default();
    let mut encoder = String::from("system default");
    if std::env::var_os("ORANGE_TEST_HARDWARE_ENCODER").is_some() {
        let out = Command::new(worker()).arg("--encoders").output().unwrap();
        assert!(out.status.success());
        let options: Vec<orange_program::video::Encoder> =
            serde_json::from_slice(&out.stdout).unwrap();
        let selected = super::profiles::hardware(&options).unwrap();
        encoder = selected.name.clone();
        profile.encoder = Some(selected.id.clone());
    }
    let mut cfg = config(tmp.path(), &profile);
    cfg.as_object_mut().unwrap().remove("recording");
    cfg["test_pattern"] = json!({"tone":true});
    cfg["mix"] = json!({});
    let (mut process, addr) = start_executable(
        &worker(),
        tmp.path(),
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let mut log = File::create(root.join("metrics.jsonl")).unwrap();
    let start = Instant::now();
    let mut ready = None;
    let mut last = 0;
    let mut samples = 0;
    let mut first_frame = 0;
    let mut peak = 0;
    let mut warm = Vec::new();
    std::fs::write(root.join("run.json"),serde_json::to_vec_pretty(&json!({
        "duration_seconds":seconds,"scope":"one local room, two loopback receivers, colour bars and test tone",
        "worker_version":env!("CARGO_PKG_VERSION"),"fps":25,"long_edge":1280,"independent_gpu_counter":false,"encoder":encoder
    })).unwrap()).unwrap();
    loop {
        let state = admin(&addr, json!({"command":"snapshot"}));
        let at = start.elapsed();
        assert!(at.as_secs() < seconds + seconds / 5 + 90);
        assert!(free_space(&root) > 1024 * 1024 * 1024);
        assert_ne!(state["source"], "failed");
        let frame = state["programme"]["frame"].as_u64().unwrap_or(0);
        let both = ["wide", "tall"]
            .iter()
            .all(|n| route(&state, n)["state"] == "sending");
        if ready.is_none() && both {
            assert_eq!(state["programme"]["profile"], json!(profile));
            ready = Some(Instant::now());
            first_frame = frame;
        }
        if ready.is_some() {
            assert!(both, "sender interrupted at {at:?}");
        } else {
            assert!(at.as_secs() < 15, "receivers failed to start");
        }
        if frame > last || ready.is_none() {
            last = frame;
        } else if at.as_secs() > 10 {
            let s = admin(&addr, json!({"command":"snapshot"}));
            assert!(
                s["programme"]["frame"].as_u64().is_some_and(|n| n > last),
                "programme stalled at {frame}"
            );
        }
        let proc = usage(&process);
        let rss = proc["rss_bytes"].as_u64().unwrap();
        peak = peak.max(rss);
        if at.as_secs() >= 60 {
            warm.push(rss);
        }
        writeln!(log,"{}",json!({"at_ms":at.as_millis(),"process":proc,"frame":frame,"fps":state["programme"]["actual_fps"],
            "wide":route(&state,"wide")["quality"],"tall":route(&state,"tall")["quality"]})).unwrap();
        log.flush().unwrap();
        samples += 1;
        if ready.is_some_and(|t| t.elapsed().as_secs() >= seconds)
            && frame >= first_frame + seconds * 25 + 25
        {
            break;
        }
        if root.join("stop.request").is_file() {
            let _ = admin(&addr, json!({"command":"shutdown","session_id":ID}));
            wait_exit(&mut process);
            std::fs::write(root.join("stopped.txt"), "stopped before completion").unwrap();
            panic!("run stopped by request; duration and captures not verified");
        }
        std::thread::sleep(Duration::from_secs(if seconds < 60 { 2 } else { 5 }));
    }
    let requested = Instant::now();
    let wall = requested.duration_since(start).as_millis();
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut process);
    for r in &mut receivers {
        wait_exit(r);
    }
    let receiver_logs=logs.map(|job|{
        let (first,count)=job.join().unwrap();
        let offset=first.map(|at|{
            if at>=requested {at.duration_since(requested).as_micros() as i64}
            else {-(requested.duration_since(at).as_micros() as i64)}
        });
        json!({"demux_io_errors":count,"first_us_from_shutdown":offset,"before_shutdown":first.is_some_and(|t|t<requested)})
    });
    std::fs::write(
        root.join("receiver-logs.json"),
        serde_json::to_vec_pretty(&receiver_logs).unwrap(),
    )
    .unwrap();
    println!("Receiver logs {}", json!(receiver_logs));
    assert!(
        receiver_logs.iter().all(|l| l["before_shutdown"] == false),
        "receiver I/O error before shutdown"
    );
    let data = tmp.path().join("Orange Streaming");
    orange_sessions::export(
        &data,
        1,
        ID,
        &mut File::create(root.join("diagnostics.jsonl")).unwrap(),
    )
    .unwrap();
    let history = orange_sessions::record(&data, 1, ID).unwrap();
    assert_eq!(history.lost, 0);
    assert_eq!(history.outputs.len(), 2);
    let review = history.trial.as_ref().unwrap();
    assert_eq!(review.pairs.len(), 1);
    let pair = &review.pairs[0];
    assert!(pair.loopback && !pair.distinct_labels);
    assert_eq!(pair.overlap.periods, 1);
    assert!(
        review
            .lanes
            .iter()
            .all(|l| l.connections == 1 && l.unchecked == 1)
    );
    // There is no extrapolation at either end of the sampling window.
    assert!(pair.overlap.longest_ms + 2000 >= seconds * 1000);
    let av = pair
        .av_overlap
        .as_ref()
        .expect("missing track-level coverage");
    assert_eq!(av.periods, 1);
    assert!(av.longest_ms >= seconds * 1000);
    for output in &history.outputs {
        assert!(
            history
                .events
                .iter()
                .any(|(_, id, kind, note)| id == &output.id
                    && kind == "publish_end"
                    && note == "本机已写出结束指令")
        );
    }
    let measured = history.resources.iter().map(|r| r.measured_ms).sum::<u64>();
    let cpu_us = history.resources.iter().map(|r| r.cpu_us).sum::<u64>();
    assert!(measured >= seconds * 1000 && cpu_us > 0);
    assert!(
        history
            .resources
            .iter()
            .all(|r| r.valid() && r.missing == 0 && r.peak_rss_bytes.is_some())
    );
    assert!(
        history
            .resources
            .windows(2)
            .all(|pair| pair[1].minute == pair[0].minute + 1)
    );
    let exported: Vec<_> = std::fs::read_to_string(root.join("diagnostics.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|r| r["type"] == "process_minute")
        .map(|r| r["stats"].clone())
        .collect();
    assert_eq!(json!(exported), json!(history.resources));
    std::fs::write(
        root.join("process-minutes.json"),
        serde_json::to_vec_pretty(&exported).unwrap(),
    )
    .unwrap();
    println!(
        "Process coverage {}",
        json!({"observed_ms":measured,"cpu_us":cpu_us,"minutes":exported.len()})
    );
    for o in &history.outputs {
        assert!(
            o.retries == 0
                && o.interruptions.is_empty()
                && o.minutes
                    .iter()
                    .all(|m| m.skipped_frames == 0 && m.lagged_packets == 0)
        );
    }
    let measurements = [0, 1].map(|i| check_soak_file(&root.join(format!("out{i}.flv")), seconds));
    for (id, received) in ["wide", "tall"].into_iter().zip(&measurements) {
        let lane = review.lanes.iter().find(|l| l.id == id).unwrap();
        let tracks = lane.tracks.as_ref().unwrap();
        assert_eq!(tracks.breaks, 0);
        assert_eq!(tracks.video.packets, received["video_frames"]);
        assert_eq!(tracks.audio.packets, received["audio_packets"]);
    }
    let result = json!({"verified_seconds":seconds,"av_overlap":av,"send_overlap":pair.overlap,"wall_ms":wall,"samples":samples,"peak_sampled_rss":peak,"after_minute":warm.first(),"final_rss":warm.last(),"receivers":measurements,"receiver_logs":receiver_logs,
        "gpu_memory_measured":history.resources.iter().any(|m|m.graphics.is_some()||m.peak_dedicated_bytes.is_some())});
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    eprintln!("{result}");
}
