use super::*;

#[test]
#[ignore = "30 real local model turns with an active RTMP sink, optionally from synthetic spoken inputs"]
fn measure_thirty_warm_turns_and_programme_interruptions() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").expect("set ORANGE_TEST_NATIVE_MODEL");
    let actor = std::env::var("ORANGE_TEST_CHARACTER").unwrap_or_else(|_| "orange-duck".into());
    let spoken = std::env::var("ORANGE_TEST_VOICE_INPUT").as_deref() == Ok("1");
    let exe =
        std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").expect("set ORANGE_TEST_PROGRAM_WORKER");
    let dir = std::env::temp_dir().join(format!(
        "orange-voice-latency-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir(&dir).unwrap();
    eprintln!("Timing evidence: {}", dir.display());
    let mut timing_file = File::create(dir.join("turns.ndjson")).unwrap();
    let questions = [
        "你喜欢什么颜色",
        "今天要介绍什么",
        "请说一句欢迎词",
        "你叫什么名字",
        "这是什么动物",
        "请给大家打个招呼",
        "你住在哪里",
        "我可以和你聊天吗",
        "你最喜欢的季节是什么",
        "请介绍一种水果",
    ];
    let recordings: Vec<_> = questions
        .iter()
        .map(|text| {
            if !spoken {
                return Vec::new();
            }
            orange_voice::programme_pcm(text, &|| false)
                .unwrap()
                .unwrap()
                .into_iter()
                .map(|v| f32::from(v) / 32768.)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut warm = orange_dialogue::Dialogue::open().unwrap();
    warm.warm(&model);
    let deadline = Instant::now() + Duration::from_secs(190);
    loop {
        match warm.poll() {
            Some(orange_dialogue::Reply::Warmed(_)) => break,
            Some(orange_dialogue::Reply::Error(e)) => panic!("warm-up: {e}"),
            None => std::thread::sleep(Duration::from_millis(30)),
            _ => panic!("unexpected warm-up response"),
        }
        assert!(Instant::now() < deadline);
    }
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let server = format!("rtmp://{addr}/live");
    let mut sink = Process(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "warning",
                "-listen",
                "1",
                "-i",
                &format!("{server}/measure"),
                "-map",
                "0:v:0",
                "-map",
                "0:a:0",
                "-f",
                "null",
                "-",
            ])
            .stderr(File::create(dir.join("decoder.log")).unwrap())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut worker = Process(
        Command::new(exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"local","control_token":CONTROL_KEY,
        "native":{"asset":{"source":"builtin","id":actor},"name":"动物主播"},
        "destinations":[{"id":"sink","server":server,"stream_key":"measure"}]});
    writeln!(worker.0.stdin.take().unwrap(), "{cfg}").unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str(&line) {
                let _ = tx.send(event);
            }
        }
    });
    let listening = wait_event(&rx, |e| e["control"].is_string(), Duration::from_secs(10));
    let admin_addr = listening["control"].as_str().unwrap();
    wait_event(&rx, |e| e["state"] == "sending", Duration::from_secs(20));
    let mut replies = Vec::new();
    let mut stops = Vec::new();
    for trial in 0..30 {
        let i = trial % questions.len();
        let ended = Instant::now();
        let prompt = if spoken {
            let pcm = orange_voice::recognition::resample(&recordings[i], 48000).unwrap();
            orange_voice::recognition::transcribe(&pcm, || false)
                .unwrap()
                .unwrap()
        } else {
            questions[i].into()
        };
        let asr = ended.elapsed();
        let ack = admin(
            admin_addr,
            json!({"command":"ask","request_id":format!("latency-{trial}"),"model":model,"question":prompt}),
        );
        let id = ack["generation"].as_u64().unwrap();
        let onset = wait_event(
            &rx,
            |e| {
                e["programme_onset"]["generation"] == id
                    || (e["cue"]["generation"] == id && e["cue"]["state"] == "failed")
            },
            Duration::from_secs(200),
        );
        assert!(onset["programme_onset"].is_object(), "{onset}");
        let reply = ended.elapsed();
        // Interrupt while a real answer is in progress. Complete two-turn recall is tested separately.
        let stop = admin(admin_addr, json!({"command":"interrupt"}));
        let confirmed = Instant::now();
        let stop_id = stop["generation"].as_u64().unwrap();
        wait_event(
            &rx,
            |e| e["programme_silence"]["generation"] == stop_id,
            Duration::from_secs(4),
        );
        let halted = confirmed.elapsed();
        let event = json!({"index":trial+1,"input":if spoken{"voice"}else{"text"},"actor":actor,"model":model,"transcript":prompt,
            "asr_ms":asr.as_millis(),"onset_ms":reply.as_millis(),"interrupt_ms":halted.as_millis()});
        writeln!(timing_file, "{event}").unwrap();
        timing_file.flush().unwrap();
        eprintln!("{event}");
        replies.push(reply.as_millis());
        stops.push(halted.as_millis());
    }
    assert!(sink.0.try_wait().unwrap().is_none());
    assert_eq!(
        admin(admin_addr, json!({"command":"shutdown"}))["stopping"],
        true
    );
    replies.sort();
    stops.sort();
    let summary = json!({"turns":30,"input":if spoken{"voice"}else{"text"},"actor":actor,"model":model,
        "onset_ms_p50":replies[14],"onset_ms_p95":replies[28],"interrupt_ms_p50":stops[14],"interrupt_ms_p95":stops[28],
        "onset_gate_passed":replies[28]<=3000,"interrupt_gate_passed":stops[28]<=250});
    std::fs::write(dir.join("summary.json"), summary.to_string()).unwrap();
    eprintln!("BENCHMARK {summary}");
}
