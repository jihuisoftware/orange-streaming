//! One independent studio, two receivers and an optional onward relay.
//! Listeners stay passive until the corresponding operator confirmation.
//! No external address, capture device or third-party player is required.
use super::*;
#[path = "../../../../../tools/test-support/encoder-observation.rs"]
pub(super) mod observation;
mod reconnect;
mod schedule;

fn click(p: &mut Panel, editor: &mut Editor, label: &str) {
    preload::click_in(
        &egui::Context::default(),
        p,
        editor,
        label,
        &["studio-check"],
    );
}

#[test]
fn staged_output_is_explicit_rechecked_and_separate_from_offline_rehearsal() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = editor(dir.path());
    let mut p = Panel::new(&mut e).unwrap();
    p.open = true;
    p.recording = Some(default_recording(dir.path().into()));
    p.destinations
        .push(destination("127.0.0.1:18000", Canvas::Landscape));
    let normal = p.config(&e, &nonce().unwrap()).unwrap();
    assert!(normal.get("defer_publish").is_none());
    let mut report = Report::default();
    report.add("检查", Status::Pass, "测试");
    p.review = Some(Review {
        frozen: normal,
        report: Some(report),
        rx: mpsc::channel().1,
    });
    click(&mut p, &mut e, "先录像，手动开始推流");
    assert!(p.staged() && p.review.is_none());
    for external in [false, true] {
        p.external = external;
        let cfg = p.config(&e, &nonce().unwrap()).unwrap();
        assert_eq!(cfg["defer_publish"], true);
        assert_eq!(cfg["destinations"].as_array().unwrap().len(), 1);
        click(&mut p, &mut e, "仅录不推，保留目标");
        let local = p.config(&e, &nonce().unwrap()).unwrap();
        assert_eq!(local["destinations"], json!([]));
        assert!(
            local.get("defer_publish").is_none() && !local.to_string().contains("studio-check")
        );
        click(&mut p, &mut e, "恢复推流设置");
        assert!(p.staged());
    }
    p.recording = None;
    assert!(p.config(&e, &nonce().unwrap()).is_err());
    click(&mut p, &mut e, "先录像，手动开始推流");
    assert!(
        p.config(&e, &nonce().unwrap())
            .unwrap()
            .get("defer_publish")
            .is_none()
    );
}

struct ReceiverDesk {
    gate: Option<TcpListener>,
    config: Value,
    panel: Panel,
    editor: Editor,
    dir: PathBuf,
}

impl ReceiverDesk {
    fn plan(
        name: &str,
        room: i64,
        canvas: Canvas,
        relay: Option<Destination>,
    ) -> (Self, Destination) {
        let (dir, editor, mut panel) = prepare(name);
        panel.external = true;
        panel.open = true;
        panel.room_id = room;
        if let Some(d) = relay {
            panel.destinations.push(d);
            panel.defer_publish = true;
        }
        let gate = TcpListener::bind("127.0.0.1:0").unwrap();
        gate.set_nonblocking(true).unwrap();
        let addr = gate.local_addr().unwrap().to_string();
        let mut config = panel.config(&editor, &nonce().unwrap()).unwrap();
        config["listen"] = json!(addr);
        let mut route = destination(&addr, canvas);
        route.key = config["stream_key"].as_str().unwrap().to_owned();
        (
            Self {
                gate: Some(gate),
                config,
                panel,
                editor,
                dir,
            },
            route,
        )
    }
    fn untouched(&self) {
        assert_eq!(
            self.gate.as_ref().unwrap().accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    fn listen(&mut self) {
        self.untouched();
        self.gate.take();
        self.panel.active = Some(
            worker::Run::start(
                self.panel.exe.clone(),
                self.config.take(),
                Default::default(),
            )
            .unwrap(),
        );
        let s = wait(run(&self.panel), |s| s["source"] == "idle");
        assert_eq!(s["ingest"]["connections"], 0);
        assert!(s["publication"]["permit"].is_null());
    }
    fn recorded(&self, ms: u64) -> Value {
        wait(run(&self.panel), |s| {
            duration(s) > ms && s["recording"]["state"] == "recording"
        })
    }
    fn idle(&self, count: u64) {
        let state = wait(run(&self.panel), |s| {
            s["source"] == "idle" && s["ingest"]["connections"] == count
        });
        assert!(state["ingest"]["video_packets"].as_u64().unwrap() > 40);
    }
    fn finish(&mut self, count: usize) -> Vec<Value> {
        stop(&mut self.panel);
        inspect(&self.dir, count)
    }
}
fn run(panel: &Panel) -> &worker::Run {
    panel.active.as_ref().unwrap()
}
fn duration(s: &Value) -> u64 {
    s["recording"]["duration_ms"].as_u64().unwrap_or(0)
}
fn review_state(panel: &Panel, version: u64, ms: u64) -> Value {
    wait(run(panel), |s| {
        s["publication"]["revision"] == version
            && s["publication"]["permit"].is_object()
            && duration(s) > ms
    })
}
fn edit(s: &Value, ids: &[&str]) -> Value {
    let p = &s["publication"];
    json!({"command":"publish_selection","expected":p["revision"],"permit":p["permit"],"targets":ids})
}
fn inspect(dir: &std::path::Path, expected: usize) -> Vec<Value> {
    let files = movies(dir);
    assert_eq!(files.len(), expected);
    files.into_iter().map(|f|{
        let info=orange_program::recording::recovery::inspect(&f).unwrap();
        assert!(info.indexed && info.frames>40 && info.audio_packets>60);
        let mut reader=orange_capture::player::Review::open(&f,0).unwrap();
        let mut frames=0;
        let mut peak=0;
        while let Some(block)=reader.read().unwrap(){
            frames+=usize::from(block.image.is_some());
            peak=peak.max(block.pcm.iter().map(|v|v.unsigned_abs()).max().unwrap());
        }
        assert!(frames>=40 && peak>1000);
        json!({"indexed":true,"frames":info.frames,"audio":info.audio_packets,"image_blocks":frames,"peak":peak})
    }).collect()
}
fn enabled(s: &Value) -> Vec<bool> {
    watch::routes(s)
        .iter()
        .map(|r| r.data["enabled"] == true)
        .collect()
}
fn sending(panel: &Panel, number: usize) -> Value {
    wait(run(panel), |s| {
        watch::connection(&s["destinations"][number - 1]).is_some()
    })
}
fn stop_all(panel: &mut Panel, editor: &mut Editor) {
    click(panel, editor, "停止全部推流…");
    click(panel, editor, "确认停止全部推流");
}

#[test]
#[ignore = "independent recording controls with a staged loopback publisher"]
fn late_publication_outlives_independent_recording_changes() {
    let (dir, mut editor, mut main) = prepare("separate");
    let (mut sink, route) = ReceiverDesk::plan("separate-wide", 5, Canvas::Landscape, None);
    main.open = true;
    main.destinations.push(route);
    main.defer_publish = true;
    begin(&mut main, &editor);
    let first = review_state(&main, 0, 2600);
    click(&mut main, &mut editor, "选择推流目标");
    click(&mut main, &mut editor, "全选目标");
    click(&mut main, &mut editor, "停止录像，保留本场");
    click(&mut main, &mut editor, "确认停止录像");
    let stopped = wait(run(&main), |s| {
        s["recording"]["can_restart"] == true && s["recording"]["state"] == "stopped"
    });
    assert!(
        run(&main)
            .fixture_command(edit(&first, &["target-1"]))
            .is_err()
    );
    assert_eq!(enabled(&stopped), [false]);
    sink.untouched();
    // The earlier review was tied to the running recorder and cannot be confirmed.
    click(&mut main, &mut editor, "选择推流目标");
    click(&mut main, &mut editor, "全选目标");
    sink.listen();
    click(&mut main, &mut editor, "确认开始所选推流");
    let live = sending(&main, 1);
    assert_eq!(live["recording"]["state"], "stopped");
    sink.recorded(1600);
    main.record_live.select(
        stopped["session_id"].as_str().unwrap(),
        stopped["recording"]["run"].as_u64().unwrap(),
        dir.clone(),
        Some(Canvas::Landscape),
    );
    click(&mut main, &mut editor, "检查录像目录");
    main.record_live.wait_for_check();
    click(&mut main, &mut editor, "确认开始录像");
    let back = wait(run(&main), |s| {
        s["recording"]["run"] == 2 && duration(s) > 2600
    });
    assert_eq!(
        live["destinations"][0]["connection"],
        back["destinations"][0]["connection"]
    );
    click(&mut main, &mut editor, "停止此路");
    sink.idle(1);
    let local = review_state(&main, 2, duration(&back) + 1800);
    assert_eq!(enabled(&local), [false]);
    assert_eq!(local["session_id"], first["session_id"]);
    assert_eq!(local["recording"]["run"], 2);
    stop(&mut main);
    let captured = sink.finish(1);
    let recordings = inspect(&dir, 2);
    let record = orange_sessions::record(
        &super::background::root(),
        1,
        first["session_id"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(record.recordings.len(), 2);
    assert!(record.recordings.iter().all(|r| r.complete));
    assert_eq!(record.outputs[0].connections.total, 1);
    assert_eq!(record.outputs[0].retries, 0);
    println!(
        "Independent restart {}",
        json!({"session_unchanged":true,"version":env!("CARGO_PKG_VERSION"),
        "pre_roll_ms":duration(&first),"last_recording_ms":duration(&local),
        "connections":1,"retries":0,"receivers":captured,"recordings":recordings})
    );
}

#[test]
#[ignore = "four native workers in a disposable profile, loopback RTMP only"]
fn record_then_select_routes_without_restarting_the_programme() {
    let (dir, mut editor, mut main) = prepare("staged");
    main.open = true;
    let (mut onward, c) = ReceiverDesk::plan("onward", 4, Canvas::Landscape, None);
    let (mut first, a) = ReceiverDesk::plan("wide", 2, Canvas::Landscape, Some(c));
    let (mut second, b) = ReceiverDesk::plan("tall", 3, Canvas::Portrait, None);
    main.destinations = vec![a, b];
    click(&mut main, &mut editor, "先录像，手动开始推流");
    click(&mut main, &mut editor, "检查本场设置");
    let review = main.review.as_mut().unwrap();
    if review.report.is_none() {
        review.report = Some(
            review
                .rx
                .recv_timeout(Duration::from_secs(45))
                .unwrap()
                .unwrap(),
        );
    }
    let report = review.report.as_ref().unwrap();
    assert!(report.ready() && report.audio.as_ref().unwrap().stream.is_some());
    assert_eq!(report.capacity.as_ref().unwrap().destinations, 2);
    click(&mut main, &mut editor, "确认先录像，暂不推流");
    let local = review_state(&main, 0, 2200);
    let session = local["session_id"].as_str().unwrap();
    assert_eq!(enabled(&local), [false, false]);
    for bad in [
        json!({"command":"set_enabled","id":"target-1","enabled":true}),
        json!({"command":"publish_selection","expected":0,"targets":["target-1"]}),
        edit(&local, &["target-1", "unknown"]),
        edit(&local, &["target-1", "target-1"]),
    ] {
        assert!(run(&main).fixture_command(bad).is_err());
    }
    let levels = &local["mix"];
    let ack = run(&main)
        .fixture_command(
            json!({"command":"set_levels","expected":levels["version"],"levels":levels["levels"]}),
        )
        .unwrap();
    assert_eq!(ack["version"], 1);
    assert!(
        run(&main)
            .fixture_command(edit(&local, &["target-1"]))
            .is_err()
    );
    let before = review_state(&main, 0, 3000);
    assert_eq!(enabled(&before), [false, false]);
    first.untouched();
    second.untouched();
    onward.untouched();
    let _guard = super::background::Cleanup;
    super::background::detach(&mut main);
    drop(main);
    let mut main = super::background::reopen(&mut editor);
    let reattached = review_state(&main, 0, duration(&before) + 600);
    assert_eq!(reattached["session_id"], session);
    assert_eq!(enabled(&reattached), [false, false]);
    click(&mut main, &mut editor, "选择推流目标");
    click(&mut main, &mut editor, "全选目标");
    click(&mut main, &mut editor, "取消线路操作");
    assert_eq!(enabled(&run(&main).state().snapshot), [false, false]);
    click(&mut main, &mut editor, "选择推流目标");
    click(&mut main, &mut editor, "目标 1 · 自定义 · 横屏 16:9");
    first.listen();
    second.untouched();
    let before_live = review_state(&main, 0, 3000);
    click(&mut main, &mut editor, "确认开始所选推流");
    let live = sending(&main, 1);
    assert_eq!(enabled(&live), [true, false]);
    assert!(
        live["destinations"][0]["source_origin_ms"]
            .as_u64()
            .unwrap()
            >= duration(&before_live)
    );
    assert!(
        run(&main)
            .fixture_command(edit(&before_live, &["target-1", "target-2"]))
            .is_err()
    );
    let first_input = first.recorded(1800);
    assert_eq!(enabled(&first_input), [false]);
    assert_eq!(first_input["ingest"]["connections"], 1);
    onward.untouched();
    click(&mut first.panel, &mut first.editor, "选择推流目标");
    click(&mut first.panel, &mut first.editor, "全选目标");
    onward.listen();
    click(&mut first.panel, &mut first.editor, "确认开始所选推流");
    let relay = sending(&first.panel, 1);
    assert!(
        relay["destinations"][0]["source_origin_ms"]
            .as_u64()
            .unwrap()
            >= duration(&first_input)
    );
    second.untouched();
    second.listen();
    click(&mut main, &mut editor, "调整推流目标");
    click(&mut main, &mut editor, "全选目标");
    click(&mut main, &mut editor, "确认调整推流目标");
    let both = sending(&main, 2);
    assert_eq!(enabled(&both), [true, true]);
    assert_eq!(
        both["destinations"][0]["connection"],
        live["destinations"][0]["connection"]
    );
    let preview = onward.recorded(2800);
    let dual = second.recorded(2900);
    stop_all(&mut first.panel, &mut first.editor);
    onward.idle(1);
    let held = review_state(&first.panel, 2, 4000);
    assert_eq!(enabled(&held), [false]);
    stop_all(&mut main, &mut editor);
    first.idle(1);
    second.idle(1);
    let paused_routes = review_state(&main, 3, duration(&both) + 3000);
    let only = review_state(&main, 3, duration(&paused_routes) + 1300);
    assert_eq!(enabled(&only), [false, false]);
    click(&mut main, &mut editor, "选择推流目标");
    click(&mut main, &mut editor, "目标 1 · 自定义 · 横屏 16:9");
    click(&mut main, &mut editor, "确认开始所选推流");
    let again = sending(&main, 1);
    assert_ne!(
        again["destinations"][0]["connection"],
        live["destinations"][0]["connection"]
    );
    let reconnected = wait(run(&first.panel), |s| {
        s["ingest"]["connections"] == 2
            && s["ingest"]["video_packets"]
                .as_u64()
                .is_some_and(|v| v > 70)
    });
    assert_eq!(enabled(&reconnected), [false]);
    assert!(
        run(&first.panel)
            .fixture_command(edit(&held, &["target-1"]))
            .is_err()
    );
    onward.idle(1);
    let end = review_state(&main, 4, duration(&only) + 2500);
    observation::report(&end);
    assert_eq!(end["session_id"], session);
    assert_eq!(end["recording"]["run"], local["recording"]["run"]);
    assert_eq!(end["recording"]["parts"], 1);
    stop(&mut main);
    first.idle(2);
    let wide = first.finish(2);
    let tall = second.finish(1);
    let relayed = onward.finish(1);
    let local_files = inspect(&dir, 1);
    let record = orange_sessions::record(&super::background::root(), 1, session).unwrap();
    assert!(record.recordings.len() == 1 && record.recordings[0].complete);
    assert!(record.outputs.iter().all(|o| o.retries == 0));
    let changes = record
        .events
        .iter()
        .filter(|(_, _, kind, note)| {
            kind == "operator"
                && (note.contains("先录后推")
                    || note.contains("已启用")
                    || note.contains("已停用全部"))
        })
        .count();
    assert_eq!(changes, 5);
    let mut diagnostic = Vec::new();
    orange_sessions::export(&super::background::root(), 1, session, &mut diagnostic).unwrap();
    let text = String::from_utf8(diagnostic).unwrap();
    assert!(
        !text.contains("127.0.0.1")
            && !text.contains("stream_key")
            && !text.contains("control_token")
    );
    let proof = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "pre_roll_ms":duration(&before_live),"session_unchanged":true,"changes":changes,
        "resumed_origin_ms":again["destinations"][0]["source_origin_ms"],
        "while_off_ms":duration(&only)-duration(&paused_routes),
        "connections_before_confirmation":0,"background_reopened":true,"preflight_targets":2,
        "duration_ms":duration(&end),"local":local_files,"wide":wide,"tall":tall,"onward":relayed,
        "wide_origin_ms":live["destinations"][0]["source_origin_ms"],"tall_origin_ms":both["destinations"][1]["source_origin_ms"],
        "onward_origin_ms":relay["destinations"][0]["source_origin_ms"],"tall_live_ms":duration(&dual),
        "onward_live_ms":duration(&preview),"relay_pre_roll_ms":duration(&first_input),"stale_review_rejected":true,
        "selection_states":[enabled(&local),enabled(&live),enabled(&both),enabled(&only),enabled(&again)]});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    println!("Staged publication {proof}");
}
