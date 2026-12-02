use super::*;

struct Controls<'a> {
    addr: &'a str,
    session: &'a str,
}
impl Controls<'_> {
    fn send(&self, mut cmd: Value) -> Value {
        cmd["session_id"] = self.session.into();
        admin(self.addr, cmd)
    }
    fn snapshot(&self) -> Value {
        self.send(json!({"command":"snapshot"}))
    }
    fn script(&self, key: &str, op: Value) -> Value {
        let revision = self.snapshot()["rundown"]["revision"].as_u64().unwrap();
        let cmd = json!({"command":"script","request_id":key,"revision":revision,"operation":op});
        let ack = self.send(cmd.clone());
        assert!(ack["revision"].is_u64(), "{ack}");
        assert_eq!(
            ack,
            self.send(cmd.clone()),
            "duplicated action changed position"
        );
        let mut stale = cmd;
        stale["request_id"] = format!("{key}-stale").into();
        assert_eq!(self.send(stale)["error"], "programme changed");
        ack
    }
    fn wait(&self, pred: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let snap = self.snapshot();
            assert_ne!(snap["source"], "failed", "{snap}");
            assert_ne!(snap["rundown"]["state"], "failed", "{snap}");
            if pred(&snap) {
                return snap;
            }
            assert!(
                Instant::now() < end,
                "waiting for programme transition: {snap}"
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

#[test]
#[ignore = "requires local Windows Mandarin voice, release workers, and two independent FFmpeg receivers"]
fn frozen_loop_pauses_inserts_and_resumes_at_the_encoded_sample() {
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap();
    let dir = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "orange-rundown-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
    std::fs::create_dir(&dir).unwrap();
    eprintln!("Rundown evidence: {}", dir.display());
    let ports: Vec<_> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut sinks: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, s)| receiver(&format!("{s}/check"), &dir, &format!("out-{i}")))
        .collect();
    let mut worker = Process(
        Command::new(exe)
            .env("LOCALAPPDATA", &dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let id = "1234567890abcdef1234567890abcdef";
    let mut sheet = json!({"show_captions":true,"looping":true,"after_insert":"continue","insert_wait_secs":60,
        "items":[{"title":"独家节目草稿","text":"接下来为大家介绍今天的直播节目。请听我说完这段话，再进入互动环节。","kind":"product"},
                 {"title":"互动","text":"我们继续。","kind":"interaction"}]});
    let voices = orange_voice::installed().unwrap();
    let selected = voices.last().unwrap();
    let voice = orange_program::presenter::Voice {
        id: selected.id.clone(),
        rate_percent: 135,
        pitch_percent: 90,
    };
    let asset = orange_avatar::Asset::Builtin {
        id: "copper-fox".into(),
    };
    sheet["presenters"][asset.content_digest().unwrap()] =
        json!({"persona":"山林向导","background":"住在松树坡","voice":voice});
    let phrase = sheet["items"][0]["text"].as_str().unwrap();
    let selected_ms = orange_voice::programme_pcm_with(phrase, &voice, &|| false)
        .unwrap()
        .unwrap()
        .len()
        / 48;
    let default_ms = orange_voice::programme_pcm(phrase, &|| false)
        .unwrap()
        .unwrap()
        .len()
        / 48;
    let alternate = voices.iter().find(|v| v.id != selected.id).map(|other| {
        let settings = orange_program::presenter::Voice {
            id: other.id.clone(),
            ..voice.clone()
        };
        let millis = orange_voice::programme_pcm_with(phrase, &settings, &|| false)
            .unwrap()
            .unwrap()
            .len()
            / 48;
        json!({"name":other.name,"ms":millis})
    });
    let cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"test","control_token":CONTROL_KEY,
        "session":{"id":id,"room_id":1,"revision":17,"title":"节目单验收","actor_key":"copper-fox"},
        "native":{"asset":{"source":"builtin","id":"copper-fox"},"opening":"欢迎。","rundown":sheet},
        "destinations":servers.iter().enumerate().map(|(i,s)|json!({"id":format!("out-{i}"),"server":s,"stream_key":"check","canvas":if i==0 {"landscape"} else {"portrait"}})).collect::<Vec<_>>()});
    writeln!(worker.0.stdin.take().unwrap(), "{cfg}").unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let mut log = File::create(dir.join("events.ndjson")).unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            writeln!(log, "{line}").unwrap();
            if let Ok(value) = serde_json::from_str(&line) {
                let _ = tx.send(value);
            }
        }
    });
    let hello = wait_event(&rx, |e| e["control"].is_string(), Duration::from_secs(10));
    let c = Controls {
        addr: hello["control"].as_str().unwrap(),
        session: id,
    };
    let first = c.wait(|s| {
        s["rundown"]["index"] == 1 && s["rundown"]["position_ms"].as_u64().unwrap_or(0) >= 400
    });
    assert_eq!(first["rundown"]["segments"].as_array().unwrap().len(), 3);
    let script_ms = first["rundown"]["total_ms"].as_u64().unwrap() as usize;
    assert!(script_ms.abs_diff(selected_ms) < 100 && selected_ms + 300 < default_ms);
    if let Some(other) = &alternate {
        let millis = other["ms"].as_u64().unwrap() as usize;
        if selected_ms.abs_diff(millis) > 50 {
            assert!(script_ms.abs_diff(selected_ms) < script_ms.abs_diff(millis));
        }
    }
    std::fs::write(dir.join("script-voice.json"),serde_json::to_vec_pretty(&json!({"character":"copper-fox",
        "voice":selected,"settings":voice,"prepared_ms":script_ms,"selected_reference_ms":selected_ms,"default_reference_ms":default_ms,
        "other_voice_same_settings":alternate})).unwrap()).unwrap();
    c.script("pause", json!({"action":"pause"}));
    std::thread::sleep(Duration::from_millis(100));
    let paused = c.snapshot();
    assert_eq!(paused["rundown"]["state"], "paused");
    let paused_at = paused["rundown"]["sample_48k"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(900));
    let still = c.snapshot();
    assert_eq!(
        still["rundown"]["cursor_samples"],
        paused["rundown"]["cursor_samples"]
    );
    assert!(still["rundown"]["sample_48k"].as_u64().unwrap() > paused_at + 24000);
    c.script("locate", json!({"action":"jump","index":2}));
    assert_eq!(c.snapshot()["rundown"]["state"], "paused");
    c.script("resume", json!({"action":"resume"}));
    c.wait(|s| {
        s["rundown"]["cycle"] == 2
            && s["rundown"]["index"] == 1
            && s["rundown"]["position_ms"].as_u64().unwrap_or(0) >= 400
    });
    let insert = c.send(
        json!({"command":"speak","request_id":"manual-insert","text":"这是一条临时插播的消息。"}),
    );
    let held = c.wait(|s| {
        s["cue"]["generation"] == insert["generation"]
            && s["cue"]["state"] == "speaking"
            && s["rundown"]["state"] == "interrupted"
    });
    let held_cursor = held["rundown"]["cursor_samples"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(c.snapshot()["rundown"]["cursor_samples"], held_cursor);
    let resumed = c.wait(|s| s["cue"]["state"] == "finished" && s["rundown"]["state"] == "playing");
    assert_eq!(resumed["rundown"]["index"], 1);
    assert!(resumed["rundown"]["cursor_samples"].as_u64().unwrap() >= held_cursor);
    c.script("skip", json!({"action":"skip"}));
    assert_eq!(c.snapshot()["rundown"]["index"], 2);
    c.send(json!({"command":"interrupt"}));
    assert_eq!(
        c.wait(|s| s["rundown"]["state"] == "held")["rundown"]["index"],
        2
    );
    c.script("release-hold", json!({"action":"resume"}));
    c.wait(|s| s["rundown"]["cycle"] == 3 && s["rundown"]["index"] == 1);
    assert_eq!(c.send(json!({"command":"shutdown"}))["stopping"], true);
    let end = Instant::now() + Duration::from_secs(8);
    for p in std::iter::once(&mut worker).chain(&mut sinks) {
        while p.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let history = orange_sessions::record(&dir.join("Orange Streaming"), 1, id).unwrap();
    assert_eq!(history.rundown, serde_json::from_value(sheet).unwrap());
    let starts: Vec<_> = history
        .events
        .iter()
        .filter(|e| e.2 == "script" && e.3.starts_with("segment_started"))
        .collect();
    assert_eq!(
        starts
            .iter()
            .filter(|e| e.3.starts_with("segment_started · 1 ·"))
            .count(),
        1,
        "opening repeated"
    );
    let mut diag = Vec::new();
    orange_sessions::export(&dir.join("Orange Streaming"), 1, id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    assert!(!diag.contains("独家节目草稿") && !diag.contains("临时插播的消息"));
    assert!(!diag.contains("山林向导") && !diag.contains("松树坡") && !diag.contains(&selected.id));
    for i in 0..2 {
        let path = dir.join(format!("out-{i}.flv"));
        let vp = packets(&path, "v:0");
        let ap = packets(&path, "a:0");
        assert!(
            vp.len() > 150
                && vp
                    .windows(2)
                    .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
        );
        let (width, height) = if i == 0 { (1280, 720) } else { (720, 1280) };
        let source_origin = paused["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        // Inspect the actual encoded title and subtitle plates, away from character pixels and glyph edges.
        for (x, y) in [
            (width / 10 + 4, height / 10 + 4),
            (width / 2, height * 87 / 100 - 5),
        ] {
            let pixels = decode(
                &path,
                &[
                    "-map",
                    "0:v:0",
                    "-vf",
                    &format!("crop=2:2:{x}:{y}"),
                    "-fps_mode",
                    "passthrough",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                ],
            );
            let samples = pixels.as_chunks::<12>().0;
            assert_eq!(samples.len(), vp.len());
            let brightness = |clock: u64| {
                let stamp = (clock - source_origin) as f64 / 48_000.;
                let index = vp.iter().position(|p| seconds(p) >= stamp).unwrap();
                samples[index][..3]
                    .iter()
                    .map(|&v| u32::from(v))
                    .sum::<u32>()
                    / 3
            };
            let on = brightness(first["rundown"]["sample_48k"].as_u64().unwrap() - 4800);
            let off = brightness(paused_at + 9600);
            assert!(
                off > on + 40,
                "output {i}, ({x},{y}): playing {on}, paused {off}"
            );
        }
        let bytes = decode(
            &path,
            &["-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "s16le"],
        );
        let pcm: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| i16::from_le_bytes(*v))
            .collect();
        let origin = paused["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
            + (seconds(&ap[0]) * 48000.).round() as u64;
        let quiet = (paused_at + 9600 - origin) as usize;
        assert!(
            pcm[quiet..quiet + 12000]
                .iter()
                .all(|v| v.unsigned_abs() < 60),
            "output {i}: pause did not silence programme"
        );
        let start = held["cue"]["start_sample_48k"].as_u64().unwrap() as usize - origin as usize;
        let length = resumed["cue"]["samples"].as_u64().unwrap() as usize;
        assert!(
            pcm[start..start + length]
                .iter()
                .filter(|s| s.unsigned_abs() > 700)
                .count()
                > 3000,
            "missing manual insertion"
        );
        eprintln!(
            "output {i}: {} video / {} audio packets, pause silent, insert voiced, script resumed at sample {held_cursor}",
            vp.len(),
            ap.len()
        );
    }
}
