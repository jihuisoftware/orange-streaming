use super::super::{Request, tests::reach};
use super::*;
use egui::{Context, Event, FullOutput, Pos2, RawInput, Shape};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, atomic::AtomicU8, mpsc};

fn draw(ctx: &Context, player: &mut Player, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(550., 1050.))),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| player.show(ui, false));
        },
    )
}
#[cfg(windows)]
#[test]
#[ignore = "requires the split and paused MP4 capture fixtures in ORANGE_TEST_NATIVE_EVIDENCE"]
fn inspect_recorded_capture_boundaries_in_silent_desktop_review() {
    use orange_program::scene::capture::health::Span;
    use orange_sessions::RecordingClock;
    let dir = std::path::PathBuf::from(std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").unwrap());
    let ctx = Context::default();
    let mut panel = super::super::Panel::default();
    for fps in [25, 30] {
        let evidence: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("clock-{fps}.json"))).unwrap())
                .unwrap();
        let parts = evidence["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 3);
        let mut selected = vec![];
        for (i, part) in parts.iter().enumerate() {
            let path = dir.join(format!("clock-{fps}-{i}.mp4"));
            let bytes = path.metadata().unwrap().len();
            let clock: RecordingClock = serde_json::from_value(part["clock"].clone()).unwrap();
            let span: Span = serde_json::from_value(part["overlap"].clone()).unwrap();
            for sample in [span.start_48k, span.end_48k] {
                let target = clock.position(sample, true).unwrap();
                panel.inspect_segment(&ctx, &path, target, bytes);
                let player = panel.player.as_mut().unwrap();
                assert!(player.request.inspect && player.request.paused && !player.request.sound);
                let screen = reach(player, |s| s.window.is_some());
                let _ = draw(&ctx, player, vec![]);
                assert!(player.texture.is_some());
                let (actual, image) = &screen.window.unwrap().frames[player.alignment.frame];
                assert!(
                    actual.abs_diff(target) <= 1,
                    "selected {actual} instead of {target}"
                );
                let pixel = image.get_pixel(image.width() / 2, image.height() / 2);
                assert!(pixel.0[..3].iter().all(|&v| v < 32));
                selected.push(*actual);
            }
        }
        eprintln!(
            "Desktop capture review {}",
            json!({"fps":fps,"selected_48k":selected})
        );
    }
}

fn press(ctx: &Context, player: &mut Player, pos: Pos2) -> FullOutput {
    let click = |pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    draw(ctx, player, click(true));
    draw(ctx, player, click(false))
}
fn button(ctx: &Context, p: &mut Player, title: &str) -> FullOutput {
    let pos = draw(ctx, p, vec![])
        .shapes
        .iter()
        .find_map(|item| {
            if let Shape::Text(text) = &item.shape
                && text.galley.job.text == title
            {
                let visible = text.visual_bounding_rect().intersect(item.clip_rect);
                return visible.is_positive().then(|| visible.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {title}"));
    press(ctx, p, pos)
}
fn copy(ctx: &Context, p: &mut Player) -> Value {
    button(ctx, p, "复制对齐报告")
        .platform_output
        .commands
        .into_iter()
        .find_map(|cmd| {
            if let egui::OutputCommand::CopyText(text) = cmd {
                for word in ["mp4", "secret", "rgba", "peaks", "revision", "path"] {
                    assert!(!text.contains(word));
                }
                return Some(serde_json::from_str(&text).unwrap());
            }
            None
        })
        .expect("timings not copied")
}

pub(super) fn clip() -> SyncWindow {
    let mut peaks = vec![0; 2000];
    peaks[1200..1240].fill(20000);
    let start = 90_000 * SECOND;
    let image = Arc::new(image::RgbaImage::new(320, 180));
    SyncWindow {
        start,
        end: start + 2 * SECOND,
        duration: start + 10 * SECOND,
        revision: (1024, SystemTime::UNIX_EPOCH),
        frames: (0..60).map(|i| (start + i * 1600, image.clone())).collect(),
        peaks,
    }
}

#[test]
fn timeline_pick_nudge_copy_and_return_use_native_frame_time_without_sound() {
    let ctx = Context::default();
    let (commands, rx) = mpsc::channel();
    let w = Arc::new(clip());
    let at = w.start + SECOND;
    let mut player = Player {
        path: "secret.mp4".into(),
        commands,
        state: Arc::new(Mutex::new(Screen {
            generation: 1,
            at,
            window: Some(w.clone()),
            duration: w.duration,
            ..Default::default()
        })),
        gain: Arc::new(AtomicU8::new(10)),
        request: Request {
            at,
            generation: 1,
            inspect: true,
            paused: true,
            sound: false,
        },
        drag: None,
        texture: None,
        alignment: Default::default(),
        highlight: Default::default(),
    };
    let display = draw(&ctx, &mut player, vec![]);
    let rect = display
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.height() == 100. && r.rect.width() > 400. => Some(r.rect),
            _ => None,
        })
        .unwrap();
    let click = |x: f32, y: f32| pos2(rect.left() + x * rect.width(), rect.top() + y);
    press(&ctx, &mut player, click(0.491, 12.));
    assert_eq!(player.alignment.frame, 29);
    press(&ctx, &mut player, click(0.6, 72.));
    assert!(player.alignment.audio.unwrap().abs_diff(1200) <= 1);
    button(&ctx, &mut player, "下一帧");
    button(&ctx, &mut player, "查找附近起音");
    button(&ctx, &mut player, "−1 ms");
    button(&ctx, &mut player, "记录这组标记");
    let report = copy(&ctx, &mut player);
    assert_eq!(report["marks"][0]["video_sample"], at);
    assert_eq!(report["marks"][0]["offset_ms"], 199.);
    button(&ctx, &mut player, "+1 ms");
    button(&ctx, &mut player, "记录这组标记");
    assert_eq!(copy(&ctx, &mut player)["median_ms"], 200.);
    button(&ctx, &mut player, "移除");
    assert!(player.alignment.marks.summary().is_none());
    button(&ctx, &mut player, "上一帧");
    button(&ctx, &mut player, "返回静音回放");
    let request = rx.try_recv().unwrap();
    assert!(!request.inspect && !request.sound && request.paused);
    assert_eq!(request.at, at - 1600);
    assert_eq!(request.generation, 2);
}

#[test]
fn changing_recording_discards_old_marks_and_focus() {
    let mut w = clip();
    let mut panel = Panel::default();
    panel.select(1, w.start, &w);
    let m = Mark {
        video_sample: w.frames[2].0,
        audio_sample: w.start + 100 * PER_MS,
    };
    panel.marks.insert(m).unwrap();
    panel.focus = Some(m);
    panel.select(2, w.start, &w);
    assert_eq!(panel.mark(&w), Some(m));
    panel.focus = Some(m);
    w.revision.0 += 1;
    panel.select(3, w.start, &w);
    assert!(panel.audio.is_none() && panel.marks.summary().is_none());
    assert!(panel.focus.is_none() && !panel.note.is_empty());
}

/// Exercise the operator controls on the packaged studio's own test image,
/// then return only numeric evidence to the independent FFmpeg verifier.
pub(in crate::history::review) fn review_reference(
    ctx: &Context,
    p: &mut Player,
    still_dir: Option<&std::path::Path>,
) -> Value {
    let target = 3 * SECOND;
    p.change(target, true, false);
    reach(p, |frame| frame.image.is_some());
    button(ctx, p, "逐帧对齐音画");
    assert!(p.request.inspect && p.request.paused && !p.request.sound);
    let view = reach(p, |frame| frame.window.is_some());
    let w = view.window.unwrap();
    let white = |image: &image::RgbaImage| {
        image.get_pixel(image.width() / 2, image.height() * 15 / 16)[0] > 180
    };
    let (i, _) = w
        .frames
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| !white(&pair[0].1) && white(&pair[1].1))
        .min_by_key(|(_, pair)| pair[1].0.abs_diff(target))
        .expect("no flash near seek target");
    let index = i + 1;
    draw(ctx, p, vec![]);
    let distance = index.abs_diff(p.alignment.frame);
    assert!(distance <= 3);
    for _ in 0..distance {
        let label = if p.alignment.frame < index {
            "下一帧"
        } else {
            "上一帧"
        };
        button(ctx, p, label);
    }
    assert_eq!(p.alignment.frame, index);
    button(ctx, p, "上一帧");
    assert_eq!(p.alignment.frame, i);
    button(ctx, p, "下一帧");
    button(ctx, p, "查找附近起音");
    button(ctx, p, "记录这组标记");
    let result = copy(ctx, p);
    assert_eq!(result["marks"][0]["video_sample"], w.frames[index].0);
    let offset = result["marks"][0]["offset_ms"].as_f64().unwrap();
    eprintln!("\n::notice title=Recording alignment::Flash and tone offset {offset:.3} ms");
    assert!(
        result["abs_p95_ms"].as_f64().unwrap() <= 8.,
        "recording offset {offset:.3} ms"
    );
    let mut stills = Vec::new();
    if let Some(dir) = still_dir {
        let before = std::fs::read(&p.path).unwrap();
        assert!(w.native_still(&p.path, index, false, || false).is_err());
        let mut stale = SyncWindow::open(&p.path, target, || true).unwrap();
        stale.frames[index].1 = w.frames[i].1.clone();
        assert_eq!(
            stale
                .native_still(&p.path, index, false, || true)
                .unwrap_err(),
            "画面与预览不一致，请重新打开录像"
        );
        // The live player shares the alignment UI but must have no export.
        let live = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                p.controls(ui, super::super::View::LiveReplay(None))
            });
        });
        assert!(
            !live
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.job.text.contains("PNG")))
        );
        #[cfg(windows)]
        {
            button(ctx, p, "查看原帧并另存 PNG…");
            let original = super::still::tests::export(
                p.alignment.still.as_mut().unwrap(),
                ctx,
                &dir.join("system.png"),
            );
            assert_eq!(original["at_48k"], w.frames[index].0);
            button(ctx, p, "返回逐帧查看");
            button(ctx, p, "本机节目色彩（BT.601）");
            assert!(p.alignment.studio_color);
        }
        for (step, name) in [("上一帧", "before.png"), ("下一帧", "flash.png")] {
            button(ctx, p, step);
            let selected = p.alignment.frame;
            button(ctx, p, "查看原帧并另存 PNG…");
            let record = super::still::tests::export(
                p.alignment.still.as_mut().unwrap(),
                ctx,
                &dir.join(name),
            );
            assert_eq!(record["at_48k"], w.frames[selected].0);
            assert!(
                record["width"]
                    .as_u64()
                    .unwrap()
                    .max(record["height"].as_u64().unwrap())
                    > 720
            );
            stills.push(record);
            button(ctx, p, "返回逐帧查看");
            assert!(
                p.alignment.still.is_none()
                    && p.request.inspect
                    && p.request.paused
                    && !p.request.sound
            );
            assert_eq!(p.alignment.frame, selected);
        }
        assert_eq!(std::fs::read(&p.path).unwrap(), before);
        assert_eq!(copy(ctx, p), result);
    }
    button(ctx, p, "返回静音回放");
    let paused = reach(p, |frame| frame.image.is_some());
    assert_eq!(paused.at, w.frames[index].0);
    assert!(!p.request.sound && p.request.paused && !p.request.inspect);
    assert!(SyncWindow::open(&p.path, target, || false).is_err());
    json!({"frames":w.frames.len(),"bins":w.peaks.len(),"report":result,"stills":stills,"cancelled":true,"paused":true})
}
