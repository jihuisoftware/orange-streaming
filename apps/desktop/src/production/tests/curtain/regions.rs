//! Inspect exact mask boundaries on both live receivers and an independently
//! composed clean recording. All pictures and sounds are local test inputs.
use super::*;
use orange_program::{
    scene::{Input, Rect},
    video::{Rate, Resolution},
};

fn masked(panel: &Panel, wide: usize, tall: usize) -> Value {
    wait(panel.active.as_ref().unwrap(), |s| {
        let masks = &s["scene"]["output_masks"]["masks"];
        s["scene"]["capture_cover"]["pending"] == false
            && masks["landscape"]
                .as_array()
                .is_some_and(|v| v.len() == wide)
            && masks["portrait"]
                .as_array()
                .is_some_and(|v| v.len() == tall)
    })
}

fn sample(s: &Value) -> u64 {
    s["scene"]["capture_cover"]["sample_48k"].as_u64().unwrap()
}

fn inspect(
    file: &std::path::Path,
    rate: Rate,
    origin: u64,
    clean: bool,
    tall: bool,
    marks: [u64; 3],
) -> Value {
    let [start, wide_end, tall_end] = marks;
    let end = if tall { tall_end } else { wide_end };
    let opening = start == 0;
    let right = opening && tall;
    let edge = if right { 236 } else { 3 };
    let tool = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let decode = |args: &[&str]| {
        let result = Command::new(&tool)
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(result.status.success());
        result.stdout
    };
    // Preserve enough detail to distinguish the uncovered white lettering
    // from the solid backgrounds in both orientations.
    let rgb = decode(&[
        "-an",
        "-vf",
        "scale=240:240:flags=area",
        "-pix_fmt",
        "rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
    ]);
    let (frames, tail) = rgb.as_chunks::<{ 240 * 240 * 3 }>();
    assert!(tail.is_empty());
    let step = rate.samples() as u64;
    let offset = (origin + step / 2) / step * step;
    let mut counts = [0usize; 3];
    let mut overlay = 0;
    for (i, picture) in frames.iter().enumerate() {
        let at = offset + i as u64 * step;
        let stage = if at < start {
            0
        } else if at < end {
            1
        } else {
            2
        };
        counts[stage] += 1;
        let px = picture.as_chunks::<3>().0;
        let expected = |[r, g, b]: [u8; 3]| {
            if clean {
                g > 120 && r < 65
            } else if stage == 0 {
                r > 165 && b < 85
            } else {
                b > 150 && r < 80
            }
        };
        for row in px.as_chunks::<240>().0 {
            if stage == 1 {
                assert!(
                    (if right { &row[182..] } else { &row[..58] })
                        .iter()
                        .flatten()
                        .all(|v| *v < 35),
                    "{file:?} leaked at {at}"
                );
            } else {
                assert!(
                    expected(row[edge]),
                    "{file:?} wrong edge at {at}: {:?}",
                    row[edge]
                );
            }
        }
        if opening && at < offset + 48000 {
            let [r, g, b] = px[240 * 90 + 120];
            assert!(
                if clean {
                    g > 120 && r < 65
                } else {
                    r > 165 && b < 85
                },
                "unmasked area at {at}"
            );
        }
        if stage != 1 || clean {
            assert!(expected(px[240 * 90 + 190]));
        } else if px.iter().any(|p| p.iter().all(|v| *v > 145)) {
            overlay += 1;
        }
    }
    if opening {
        assert_eq!(counts[0], 0);
        assert!(counts[1..].iter().all(|n| *n >= 10));
    } else {
        assert!(counts.iter().all(|n| *n >= 10));
    }
    assert_eq!(counts[1] as u64 * step, end - start.max(offset));
    if !clean {
        assert!(
            overlay >= 8,
            "missing live card on {file:?}, saw {overlay} frames"
        );
    }
    let pcm = decode(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let peak = pcm.as_chunks::<2>().0
        [start.saturating_sub(offset) as usize..(end - offset) as usize]
        .iter()
        .map(|b| i16::from_le_bytes(*b).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 500);
    json!({"right_edge":right,"origin_48k":offset,"clean":clean,"portrait":tall,"frames":frames.len(),"before_covered_after":counts,"visible_card_frames":overlay,"peak":peak})
}

enum Mode {
    Live,
    Opening,
    Deferred,
}

fn exercise(rate: Rate, mode: Mode) {
    let opening = !matches!(mode, Mode::Live);
    let deferred = matches!(mode, Mode::Deferred);
    let name = if deferred {
        "deferred-masks"
    } else if opening {
        "opening-masks"
    } else {
        "output-masks"
    };
    let (dir, _, mut panel) = prepare(&format!("{name}-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let mut deck = Deck::default();
    let scene = &mut deck.scenes[0];
    scene.tone = true;
    scene.add(Input::Solid { rgb: [19, 170, 65] }).unwrap();
    scene.add(Input::Solid { rgb: [222, 45, 29] }).unwrap();
    scene.layers[2].overlay = true;
    let mut successor = scene.clone();
    successor.id = 2;
    successor.name = "private-mask-scene".into();
    successor.layers[2].input = Input::Solid { rgb: [37, 38, 218] };
    deck.scenes[1] = successor.clone();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(sockets);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.defer_publish = deferred;
    panel.profile.rate = rate;
    panel.profile.resolution = Resolution::P540;
    panel.recording.as_mut().unwrap().clean = true;
    panel.recording.as_mut().unwrap().canvas = Some(Canvas::Landscape);
    panel.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    if opening {
        click(&mut panel, &mut editor, "开场局部遮挡");
        if rate == Rate::Fps25 {
            click(&mut panel, &mut editor, "演示遮挡示例");
            assert!(panel.opening_inputs.masks.is_empty());
            click(&mut panel, &mut editor, "取消载入方案");
            assert!(panel.opening_inputs.masks.is_empty());
            click(&mut panel, &mut editor, "演示遮挡示例");
            click(&mut panel, &mut editor, "确认合并到开场");
        } else {
            for label in [
                "左侧",
                "加入开场遮挡",
                "移除开场第 1 处…",
                "保留开场遮挡",
                "竖屏开场",
                "右侧",
                "加入开场遮挡",
            ] {
                click(&mut panel, &mut editor, label);
            }
        }
        let masks = &panel.opening_inputs.masks;
        assert_eq!(
            masks.rows(Canvas::Landscape),
            [Rect {
                w: 250,
                ..Rect::FULL
            }]
        );
        assert_eq!(
            masks.rows(Canvas::Portrait),
            [Rect {
                x: 750,
                w: 250,
                ..Rect::FULL
            }]
        );
        click(&mut panel, &mut editor, "开场局部遮挡");
    }
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    if deferred {
        let local = wait(panel.active.as_ref().unwrap(), |s| {
            s["publication"]["permit"].is_object()
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
        });
        assert_eq!(sample(&local), 0);
        assert!(
            local["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["enabled"] == false)
        );
        for label in ["选择推流目标", "全选目标", "确认开始所选推流"] {
            click(&mut panel, &mut editor, label);
        }
    }
    let initial = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1550
            && s["destinations"]
                .as_array()
                .is_some_and(|rows| rows.len() == 2 && rows.iter().all(|r| r["state"] == "sending"))
    });
    if deferred {
        for i in 0..2 {
            assert!(
                initial["destinations"][i]["source_origin_ms"]
                    .as_u64()
                    .unwrap()
                    > 1000
            );
        }
        thread::sleep(Duration::from_millis(1100));
    }
    let session = initial["session_id"].as_str().unwrap().to_owned();
    assert_eq!(initial["recording"]["clean"], true);
    click(&mut panel, &mut editor, "节目局部遮挡");
    if !opening {
        for label in ["左侧", "同时遮挡另一画幅相同比例区域", "两幅同时添加遮挡"]
        {
            click(&mut panel, &mut editor, label);
        }
    }
    let closed = masked(&panel, 1, 1);
    let start = sample(&closed);
    assert_eq!(start == 0, opening);
    let stale = json!({"command":"capture_cover","edit":{"action":"output_mask","version":closed["scene"]["version"],
        "revision":closed["scene"]["capture_cover"]["revision"],"seen_ms":closed["scene"]["capture_cover"]["now_ms"],
        "gate":closed["standby"]["revision"],"change":{"operation":"remove","canvas":"landscape","rect":Rect{w:250,..Rect::FULL}}}});
    background::detach(&mut panel);
    drop(panel);
    let mut panel = background::reopen(&mut editor);
    let after = masked(&panel, 1, 1);
    assert_eq!(after["session_id"], session);
    assert_eq!(sample(&after), start);
    let run = panel.active.as_ref().unwrap();
    run.fixture_command(
        json!({"command":"take_scene","scene":successor,"captures":{},"expected":0,
        "transition":{"effect":"dissolve","duration_ms":520}}),
    )
    .unwrap();
    let cut = wait(run, |s| {
        s["scene"]["version"] == 1 && s["scene"]["pending"] == false
    });
    assert!(run.fixture_command(stale).is_err());
    run.fixture_command(json!({"command":"show_card","edit":{"id":nonce().unwrap(),"scene":1,
        "gate":cut["standby"]["revision"],"expected":cut["card"]["revision"],"issued_ms":cut["card"]["now_ms"],
        "origin":null,"spec":{"title":"Notice","text":"MMMMMMMMMMMMM","position":"lower","accent":"orange","seconds":10}}})).unwrap();
    let active = wait(run, |s| s["card"]["start_sample_48k"].is_u64());
    thread::sleep(Duration::from_millis(1050));
    run.fixture_command(json!({"command":"hide_card","id":active["card"]["id"]}))
        .unwrap();
    wait(run, |s| s["card"]["id"].is_null());
    for label in ["解除第 1 处…", "取消解除", "解除第 1 处…", "确认解除这一处"]
    {
        click(&mut panel, &mut editor, label);
    }
    let wide_end = sample(&masked(&panel, 0, 1));
    thread::sleep(Duration::from_millis(800));
    for label in ["竖屏遮挡", "解除第 1 处…", "确认解除这一处"] {
        click(&mut panel, &mut editor, label);
    }
    let done = masked(&panel, 0, 0);
    let tall_end = sample(&done);
    let marks = [start, wide_end, tall_end];
    assert!(wide_end > start + 48000 && tall_end > wide_end + 24000);
    for i in 0..2 {
        assert_eq!(
            initial["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    thread::sleep(Duration::from_millis(900));
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        inspect(&files[0], rate, 0, true, false, marks),
        inspect(&dir.join("wide.flv"), rate, origin(0), false, false, marks),
        inspect(&dir.join("tall.flv"), rate, origin(1), false, true, marks),
    ];
    let mut data = vec![];
    orange_sessions::export(&background::root(), 1, &session, &mut data).unwrap();
    let text = String::from_utf8(data).unwrap();
    assert!(!text.contains("private-mask-scene") && !text.contains("studio-check"));
    let mut receipts = text
        .lines()
        .filter_map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap()
                .get("output_mask")
                .cloned()
        })
        .collect::<Vec<_>>();
    receipts.sort_by_key(|r| r["sample_48k"].as_u64());
    assert_eq!(receipts.len(), 3);
    for (i, (wide, tall)) in [(1, 1), (0, 1), (0, 0)].into_iter().enumerate() {
        assert_eq!(receipts[i]["landscape"], wide);
        assert_eq!(receipts[i]["portrait"], tall);
        assert_eq!(receipts[i]["sample_48k"], marks[i]);
        assert_eq!(receipts[i].as_object().unwrap().len(), 4);
    }
    println!(
        "Output masks evidence {}",
        json!({"opening":opening,"deferred":deferred,"fps":rate.fps(),"receipts":receipts,"outputs":outputs,"stale_refused":true,
        "handoff":true,"transition_ms":520,"skipped":0,"retries":0})
    );
}

#[test]
#[ignore = "packaged studio worker and two local FFmpeg receivers"]
fn output_masks_survive_reattachment_a_dissolve_and_a_live_card() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, Mode::Live);
    }
}

#[test]
#[ignore = "packaged studio worker and two local FFmpeg receivers"]
fn opening_masks_protect_the_first_picture_on_both_canvases_and_clean_mp4() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(rate, Mode::Opening);
    }
}

#[test]
#[ignore = "packaged studio worker, delayed publication and two local FFmpeg receivers"]
fn opening_masks_cover_reserved_destinations_when_publication_starts_later() {
    exercise(Rate::Fps25, Mode::Deferred);
}
