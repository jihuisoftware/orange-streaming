use super::*;
use orange_sessions::{Journal, Launch, Target};
use serde_json::{Value, json};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

fn draw_until(panel: &mut History, ctx: &egui::Context, ready: impl Fn(&History) -> bool) {
    let start = Instant::now();
    loop {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 1300.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.show(ui, 1));
            },
        );
        assert!(panel.error.is_empty(), "{}", panel.error);
        if ready(panel) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "history did not update"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

pub(crate) fn select_programme_version(root: &Path, id: &str) -> crate::programme::reuse::Review {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut archive = Archive::new(root, 1);
    archive.history.refresh(&ctx, 1);
    draw_until(&mut archive.history, &ctx, |h| h.detail.is_some());
    assert_eq!(archive.history.detail.as_ref().unwrap().0, id);
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960., 2600.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| archive.history.show(ui, 1));
            },
        )
    };
    draw(vec![]);
    let pos = draw(vec![])
        .shapes
        .into_iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = s.shape
                && t.galley.job.text == "核对并复用本场台词和动作"
            {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then_some(r.center());
            }
            None
        })
        .expect("history should offer a script");
    for pressed in [true, false] {
        draw(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]);
    }
    let review = archive.take_review().unwrap();
    assert!(archive.take_review().is_none());
    review
}

#[test]
fn programme_versions_history_recognizes_an_opening_without_segments() {
    let dir = tempfile::tempdir().unwrap();
    let launch = Launch {
        id: "b".repeat(32),
        title: "Test".into(),
        room_id: 1,
        revision: 4,
        actor_key: "orange-duck".into(),
    };
    let mut journal = Journal::begin(dir.path(), &launch, "scene", "Welcome", &[]).unwrap();
    journal.close("operator_stop").unwrap();
    let review = select_programme_version(dir.path(), &launch.id);
    assert_eq!(review.source.opening, "Welcome");
    assert!(review.source.items.is_empty());
}

#[test]
fn studio_history_keeps_room_one_separate_and_redacts_reports() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("SceneStudio");
    let spec = Launch {
        id: "a".repeat(32),
        room_id: 1,
        revision: 1,
        title: "private-show-title".into(),
        actor_key: "scene".into(),
    };
    let mut room = Journal::begin(
        t.path(),
        &Launch {
            title: "other-room".into(),
            ..spec.clone()
        },
        "scene",
        "private-opening",
        &[],
    )
    .unwrap();
    room.close("operator_stop").unwrap();
    let target = Target::new(
        "target-sensitive".into(),
        "private.server.invalid".into(),
        "rtmps://private.server.invalid/live",
        "private_stream_key",
    );
    let mut studio = Journal::begin(&root, &spec, "scene", "private-opening", &[target]).unwrap();
    let ctx = egui::Context::default();
    let mut archive = Archive::new(&root, 1);
    let h = &mut archive.history;
    h.refresh(&ctx, 1);
    draw_until(h, &ctx, |h| h.detail.is_some());
    assert_eq!(h.rows.len(), 1);
    assert_eq!(h.rows[0].title, "private-show-title");
    assert!(h.rows[0].end.is_none());
    studio.close("operator_stop").unwrap();
    h.refresh(&ctx, 1);
    draw_until(h, &ctx, |h| h.detail.is_some());
    assert!(h.rows[0].end.is_some());
    assert_eq!(h.detail.as_ref().unwrap().1.outputs.len(), 1);
    assert_eq!(
        orange_sessions::sessions(t.path(), 1).unwrap()[0].title,
        "other-room"
    );
    let path = t.path().join("diagnostics.jsonl");
    h.export(&ctx, 1, spec.id.clone(), path.clone());
    draw_until(h, &ctx, |h| h.exporting.is_none());
    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        !raw.contains("private")
            && !raw.contains("target-sensitive")
            && !raw.contains("other-room")
    );
    let rows = raw
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows[0]["session"], spec.id);
    assert!(
        rows.iter()
            .any(|r| r["type"] == "destination" && r["id"] == "output-1")
    );
    fs::write(&path, "existing-content").unwrap();
    assert!(h.library.write_report(1, &spec.id, &path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "existing-content");
    let wrong = t.path().join("diagnostics.json");
    assert!(h.library.write_report(1, &spec.id, &wrong).is_err());
    assert!(!wrong.exists());
    assert!(
        h.library
            .write_report(2, &spec.id, &t.path().join("wrong-room.jsonl"))
            .is_err()
    );
    assert!(!t.path().join("wrong-room.jsonl").exists());
}

pub(crate) fn recover_interrupted(root: &Path, id: &str, source: &Path) {
    use orange_program::recording::recovery::inspect;
    let ctx = egui::Context::default();
    let mut archive = Archive::new(root, 1);
    let h = &mut archive.history;
    h.refresh(&ctx, 1);
    draw_until(h, &ctx, |h| h.detail.is_some());
    let row = h
        .rows
        .iter()
        .find(|s| s.id == id)
        .expect("missing interrupted programme");
    assert_eq!(row.reason, "worker_lost");
    assert!(row.end.is_some());
    let (key, r) = h.detail.as_ref().unwrap();
    assert_eq!(key, id);
    assert_eq!(r.recordings.len(), 1);
    assert!(!r.recordings[0].complete);
    assert_eq!(Path::new(&r.recordings[0].path), source);
    let before = fs::read(source).unwrap();
    let prior = inspect(source).unwrap();
    assert!(!prior.indexed && prior.frames > 0 && prior.audio_packets > 0);
    let folder = source.parent().unwrap();
    h.recovery.run(
        ctx.clone(),
        source.to_owned(),
        Some(folder.to_owned()),
        Some((h.library.clone(), 1, id.into())),
    );
    draw_until(h, &ctx, |h| {
        h.detail.as_ref().is_some_and(|(_, r)| r.copies.len() == 1)
    });
    let copy = &h.detail.as_ref().unwrap().1.copies[0];
    let info = inspect(Path::new(&copy.path)).unwrap();
    assert_eq!(copy.frames, prior.frames);
    assert!(
        info.indexed && info.frames == prior.frames && info.audio_packets == prior.audio_packets
    );
    assert_eq!(fs::read(source).unwrap(), before);
    let path = folder.join("interrupted.jsonl");
    h.library.write_report(1, id, &path).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        !raw.contains(source.file_name().unwrap().to_str().unwrap()) && !raw.contains("recovered-")
    );
    assert!(
        raw.lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .any(|r| r["type"] == "recording" && r["complete"] == false)
    );
    let evidence = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"reason":"worker_lost",
        "original_preserved":true,"indexed":info.indexed,"frames":info.frames,"audio_packets":info.audio_packets,
        "discarded_bytes":prior.discarded(),"copy_registered":true,"active_recovery_refused":true});
    fs::write(
        folder.join("result.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("{evidence}");
}

#[cfg(windows)]
pub(crate) fn inspect_session_recordings(root: &Path, id: &str, expired: usize) {
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let mut archive = Archive::new(root, 1);
    let h = &mut archive.history;
    h.refresh(&ctx, 1);
    draw_until(h, &ctx, |h| h.detail.is_some());
    assert_eq!(h.detail.as_ref().unwrap().0, id);
    let draw = |h: &mut History, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(930., 4500.),
                )),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| h.show(ui, 1));
            },
        )
    };
    let press = |h: &mut History, title: &str| {
        let output = draw(h, vec![]);
        let pos = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text.starts_with(title)
                {
                    let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                    return rect.is_positive().then(|| rect.center());
                }
                None
            })
            .unwrap_or_else(|| {
                panic!(
                    "button missing: {title}, visible labels: {:?}",
                    output
                        .shapes
                        .iter()
                        .filter_map(|s| {
                            if let egui::Shape::Text(t) = &s.shape {
                                return Some(t.galley.job.text.clone());
                            }
                            None
                        })
                        .collect::<Vec<_>>()
                )
            });
        let click = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        draw(h, click(true));
        draw(h, click(false))
    };
    draw(h, vec![]);
    press(h, "检查本场全部分段");
    draw_until(h, &ctx, |h| !h.recovery.batch.running());
    let copy = press(h, "复制本场检查报告")
        .platform_output
        .commands
        .into_iter()
        .find_map(|cmd| {
            if let egui::OutputCommand::CopyText(json) = cmd {
                Some(json)
            } else {
                None
            }
        })
        .unwrap();
    assert!(!copy.contains(id) && !copy.contains("path") && !copy.contains(".mp4"));
    let data: Value = serde_json::from_str(&copy).unwrap();
    assert_eq!(data["complete"], true);
    let rows = data["segments"].as_array().unwrap();
    assert_eq!(rows.len(), expired + 2);
    assert!(rows[..expired].iter().all(|r| r["status"] == "expired"));
    for r in &rows[expired..] {
        assert_eq!(r["status"], "inspected");
        assert_eq!(r["size_changed"], false);
        assert!(r["tail_us"].is_i64());
    }
    let last = rows.last().unwrap();
    press(
        h,
        if last["needs_review"] == true {
            "需复查 · "
        } else {
            "查看时间戳 · "
        },
    );
    for _ in 0..3 {
        draw(h, vec![]);
    }
    press(h, "逐帧看结尾");
    let window = review::tests::muted_window(&h.review);
    h.refresh(&ctx, 1);
    assert!(!h.recovery.batch.running());
    println!(
        "Session timing evidence {}",
        json!({"report":data,"review":window,"redacted":true})
    );
}

pub(crate) fn convert_recording(root: &Path, id: &str, source: &Path) -> PathBuf {
    let ctx = egui::Context::default();
    let mut archive = Archive::new(root, 1);
    let h = &mut archive.history;
    h.refresh(&ctx, 1);
    draw_until(h, &ctx, |h| h.detail.is_some());
    let (key, detail) = h.detail.as_ref().unwrap();
    assert_eq!(key, id);
    assert!(
        detail
            .recordings
            .iter()
            .any(|r| r.complete && Path::new(&r.path) == source)
    );
    h.recovery.start(
        ctx.clone(),
        source.into(),
        Some(source.parent().unwrap().into()),
        Some((h.library.clone(), 1, id.into())),
        true,
    );
    draw_until(h, &ctx, |h| {
        h.detail
            .as_ref()
            .is_some_and(|(_, detail)| detail.copies.len() == 1)
    });
    let copy = &h.detail.as_ref().unwrap().1.copies[0];
    assert_eq!(Path::new(&copy.original), source);
    let mut log = vec![];
    orange_sessions::export(root, 1, id, &mut log).unwrap();
    assert!(!String::from_utf8(log).unwrap().contains("-review-"));
    PathBuf::from(&copy.path)
}
