//! No capture devices. The regular fixture uses an in-memory render clock.
//! The separate native test always submits zero-valued samples.
use super::*;
use egui::{Context, Event, PointerButton, Pos2};

fn draw(ctx: &Context, p: &mut Panel, editor: &Editor, events: Vec<Event>) -> egui::FullOutput {
    let run = p.active.as_ref().unwrap();
    let state = run.state();
    assert!(state.result.is_none() && !state.stale());
    ctx.run(
        egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(960., 900.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                p.viewer.show(
                    ui,
                    &state.snapshot,
                    run,
                    editor,
                    [true, !p.destinations.is_empty()],
                )
            });
        },
    )
}
fn click(ctx: &Context, p: &mut Panel, editor: &Editor, label: &str) {
    draw(ctx, p, editor, vec![]);
    let out = draw(ctx, p, editor, vec![]);
    let pos = out
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    let event = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(ctx, p, editor, vec![Event::PointerMoved(pos), event(true)]);
    draw(ctx, p, editor, vec![event(false)]);
}
fn observe(
    ctx: &Context,
    p: &mut Panel,
    editor: &Editor,
    gain: u8,
    tall: bool,
    expect_signal: bool,
) -> Value {
    let end = Instant::now() + Duration::from_millis(1800);
    let mut lags = Vec::new();
    let mut deltas = Vec::new();
    let mut start = None;
    let mut finish = 0;
    let mut peak = 0;
    let mut output = 0;
    // Allow buffered packets to clear at a local volume or route boundary.
    thread::sleep(Duration::from_millis(220));
    while Instant::now() < end {
        draw(ctx, p, editor, vec![]);
        if let Some(v) = p.viewer.player.observe() {
            assert_eq!(v.size, if tall { [180, 320] } else { [320, 180] });
            assert_eq!(
                u32::from(v.output),
                u32::from(v.peak) * u32::from(gain) / 100,
                "{v:?}"
            );
            peak = peak.max(v.peak);
            output = output.max(v.output);
            start.get_or_insert(v.sample);
            finish = v.sample;
            lags.push(v.lag);
            deltas.push(v.sample.abs_diff(v.picture));
        }
        thread::sleep(Duration::from_millis(12));
    }
    assert!(lags.len() >= 15, "too few samples {}", lags.len());
    assert_eq!(peak > 3000, expect_signal, "peak {peak}");
    assert_eq!(output > 0, gain > 0 && expect_signal);
    lags.sort_unstable();
    deltas.sort_unstable();
    let i = (lags.len() * 95).div_ceil(100) - 1;
    assert!(deltas[i] <= 4800, "picture error >100ms: {deltas:?}");
    assert!(finish > start.unwrap() + 24000);
    json!({"gain":gain,"source_peak":peak,"output_peak":output,"count":lags.len(),
        "picture_clock_p95_samples":deltas[i],"estimated_lag_p95_ms":lags[i],"first":start,"last":finish})
}

#[test]
#[ignore = "isolated local studio, in-memory speaker, packaged workers and loopback receiver"]
fn monitor_routes_compare_clean_output_and_explicitly_switch_local_playback() {
    use orange_program::{
        monitor_feed::Tap,
        scene::{Input, Scene},
    };
    let (dir, _, mut panel) = prepare("monitor-routes");
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "Monitor".into());
    scene.background = [23, 153, 86];
    scene.tone = true;
    scene.add(Input::Pattern).unwrap();
    scene.layers[0].landscape.visible = false;
    scene.layers[0].portrait.visible = false;
    scene.add(Input::Solid { rgb: [221, 48, 28] }).unwrap();
    scene.layers[1].overlay = true;
    deck.scenes[0] = scene;
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let mut receiver = listen(&dir, &addr, "public");
    panel
        .destinations
        .push(destination(&addr, Canvas::Landscape));
    panel.recording.as_mut().unwrap().clean = true;
    panel.profile.rate = Rate::Fps30;
    begin(&mut panel, &editor);
    panel.open = true;
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let run = panel.active.as_ref().unwrap();
    let state = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 500
            && s["destinations"][0]["state"] == "sending"
    });
    let mut levels: orange_program::mix::Levels =
        serde_json::from_value(state["mix"]["levels"].clone()).unwrap();
    levels.routes.stream.programme = false;
    levels.routes.monitor.programme = false;
    levels.routes.recording.programme = true;
    let version = state["mix"]["version"].as_u64().unwrap();
    run.send(json!({"command":"set_levels","expected":version,"levels":levels}));
    wait(run, |s| s["mix"]["applied_version"] == version + 1);
    panel.viewer.player.probe(false);
    click(&ctx, &mut panel, &editor, "对比推流和净版录像");
    let deadline = Instant::now() + Duration::from_secs(4);
    let pair = loop {
        draw(&ctx, &mut panel, &editor, vec![]);
        if let Some(n) = panel.viewer.paired_sample() {
            break n;
        }
        assert!(Instant::now() < deadline, "no comparison in the desk");
        thread::sleep(Duration::from_millis(12));
    };
    click(&ctx, &mut panel, &editor, "推流混音");
    assert_eq!(panel.viewer.player.tap(), Tap::Stream);
    assert!(!panel.viewer.player.active());
    click(&ctx, &mut panel, &editor, "开启节目监听");
    let stream = observe(&ctx, &mut panel, &editor, 40, false, false);
    assert!(panel.viewer.paired_sample().is_none());
    let red = panel.viewer.player.observe().unwrap().centre;
    assert!(red[0] > 205 && red[1] < 65 && red[2] < 45, "{red:?}");
    click(&ctx, &mut panel, &editor, "录像混音");
    assert!(matches!(panel.viewer.player.tap(), Tap::Recording { .. }));
    assert!(!panel.viewer.player.active());
    wait(panel.active.as_ref().unwrap(), |s| {
        s["mix"]["monitor_attached"] == false
    });
    click(&ctx, &mut panel, &editor, "开启节目监听");
    let recording = observe(&ctx, &mut panel, &editor, 40, false, true);
    let green = panel.viewer.player.observe().unwrap().centre;
    assert!(
        green[0] < 35 && green[1] > 140 && green[2] > 70,
        "{green:?}"
    );
    let run = panel.active.as_ref().unwrap();
    run.send(json!({"command":"pause_recording","expected_run":1,"paused":true}));
    let paused = wait(run, |s| {
        s["recording"]["state"] == "paused" && s["mix"]["monitor_attached"] == false
    });
    assert_eq!(paused["mix"]["applied_version"], version + 1);
    draw(&ctx, &mut panel, &editor, vec![]);
    assert!(!panel.viewer.player.active());
    assert_eq!(panel.viewer.player.tap(), Tap::Monitor);
    stop(&mut panel);
    finish(&mut receiver);
    println!(
        "Monitor desk evidence {}",
        json!({"comparison_sample":pair,"network":stream,"file":recording,
        "network_rgb":red,"file_rgb":green,"explicit_restart":true,"pause_disconnected":true,"mix_unchanged":true})
    );
}

fn exercise(rate: Rate, native: bool) {
    let name = if native {
        "native-silent"
    } else if rate == Rate::Fps30 {
        "clock30"
    } else {
        "clock25"
    };
    let (dir, mut editor, mut p) = prepare(name);
    let ctx = Context::default();
    p.profile.rate = rate;
    let dual = rate == Rate::Fps30;
    let mut sink = if dual {
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .to_string();
        let rx = listen(&dir, &addr, "vertical");
        p.destinations.push(destination(&addr, Canvas::Portrait));
        Some(rx)
    } else {
        None
    };
    begin(&mut p, &editor);
    p.open = true;
    let run = p.active.as_ref().unwrap();
    wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 650
            && s["mix"]["monitor_attached"] == false
            && s["source"] == "publishing"
    });
    assert!(run.listener("other-session").is_none());
    assert!(!p.viewer.player.active());
    p.viewer.player.probe(native);
    click(&ctx, &mut p, &editor, "开启节目监听");
    wait(p.active.as_ref().unwrap(), |s| {
        s["mix"]["monitor_attached"] == true
    });
    let mut stages = vec![observe(
        &ctx,
        &mut p,
        &editor,
        if native { 0 } else { 40 },
        false,
        true,
    )];
    if !native {
        p.viewer.player.question(true);
        stages.push(observe(&ctx, &mut p, &editor, 0, false, true));
        p.viewer.player.question(false);
        p.viewer.player.set_gain(17);
        stages.push(observe(&ctx, &mut p, &editor, 17, false, true));
        let set = |p: &Panel, enabled| {
            let run = p.active.as_ref().unwrap();
            let mix = run.state().snapshot["mix"].clone();
            let mut levels: orange_program::mix::Levels =
                serde_json::from_value(mix["levels"].clone()).unwrap();
            levels.routes.monitor.programme = enabled;
            let version = mix["version"].as_u64().unwrap();
            run.send(json!({"command":"set_levels","expected":version,"levels":levels}));
            wait(run, |s| s["mix"]["applied_version"] == version + 1);
        };
        set(&p, false);
        stages.push(observe(&ctx, &mut p, &editor, 17, false, false));
        set(&p, true);
        if dual {
            click(&ctx, &mut p, &editor, Canvas::Portrait.label());
            assert!(!p.viewer.player.active());
            click(&ctx, &mut p, &editor, "开启节目监听");
        }
        stages.push(observe(&ctx, &mut p, &editor, 17, dual, true));
    }
    click(&ctx, &mut p, &editor, "关闭节目监听");
    wait(p.active.as_ref().unwrap(), |s| {
        s["mix"]["monitor_attached"] == false
    });
    if !native {
        click(&ctx, &mut p, &editor, "开启节目监听");
        wait(p.active.as_ref().unwrap(), |s| {
            s["mix"]["monitor_attached"] == true
        });
        press(&mut p, &mut editor, egui::Key::F6, true);
        assert!(!p.viewer.player.active());
        wait(p.active.as_ref().unwrap(), |s| {
            s["standby"]["active"] == true && s["mix"]["monitor_attached"] == false
        });
    }
    stop(&mut p);
    if let Some(s) = &mut sink {
        finish(s);
    }
    assert_eq!(movies(&dir).len(), 1);
    let result = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"native_silent":native,
        "fps":rate.fps(),"stages":stages,"detached":true});
    eprintln!("{result}");
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "release media-worker, isolated profile, FFmpeg RTMP loopback, in-memory output clock"]
fn session_bound_monitor_playback() {
    exercise(Rate::Fps25, false);
    exercise(Rate::Fps30, false);
}

#[test]
#[ignore = "release media-worker and default output device, hardware receives silence only"]
fn muted_default_endpoint_clock() {
    exercise(Rate::Fps25, true);
}
