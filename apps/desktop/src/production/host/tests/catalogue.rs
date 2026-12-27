//! Two different desktop saves and a rollback, with three real recordings.
//! This fixture uses isolated data and a local voice. No chat or model.
use super::*;
use crate::production::tests::{begin, path, prepare, stop, wait};
use orange_program::{
    materials::Type,
    scene::{Input, Scene},
};
use std::process::Command;

pub(super) fn click(ctx: &egui::Context, draft: &mut Draft, editor: &Editor, label: &str) {
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(840., 1800.),
                )),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| draft.show(ui, editor));
            },
        )
    };
    draw(vec![]);
    let at = draw(vec![])
        .shapes
        .into_iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = s.shape
                && t.galley.job.text == label
            {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then_some(r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    for pressed in [true, false] {
        draw(vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
}

pub(super) fn recorded_voice(file: &Path) -> (usize, i16) {
    let bin = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let out = Command::new(bin)
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let data = out.stdout.as_chunks::<2>().0;
    let peak = data
        .iter()
        .map(|x| i16::from_le_bytes(*x).saturating_abs())
        .max()
        .unwrap();
    let active = data
        .chunks(480)
        .filter(|block| {
            block
                .iter()
                .any(|x| i16::from_le_bytes(*x).unsigned_abs() > 650)
        })
        .count();
    assert!(peak > 1000 && active > 40);
    (active * 10, peak)
}

#[test]
#[ignore = "Packaged worker, local Mandarin voice and FFmpeg in an isolated studio profile"]
fn reviewed_catalogue_preserves_the_running_show_changes_the_next_one_and_rolls_back() {
    let (dir, _, mut panel) = prepare("catalogue-update");
    let (editor, asset) = fixture(&dir);
    let file = dir.join("presenter.json");
    let table = dir.join("updates.csv");
    let cup = Card {
        code: "CUP".into(),
        kind: Type::Product,
        title: "试播杯".into(),
        facts: "杯身蓝色".into(),
        script: "今天介绍这只蓝色的试播杯。".into(),
        approved: true,
        ..Default::default()
    };
    let mut plan = Plan::default();
    plan.sheet.show_captions = true;
    plan.sheet.items.push(cup.segment().unwrap());
    plan.sheet.materials.cards.push(cup);
    plan.save(&file).unwrap();
    let mut csv = String::from_utf8(plan.sheet.materials.revision_csv().unwrap())
        .unwrap()
        .replace("试播杯", "旅行杯")
        .replace("蓝色", "橙色")
        .replace(
            "今天介绍这只橙色的旅行杯。",
            "欢迎来看这只橙色的旅行杯。它是这次户外展示的第二件样品，稍后还会演示它的使用方法。",
        );
    csv.push_str("DRAFT,知识,配送信息,,待确认,不应播放,\r\n");
    fs::write(&table, csv).unwrap();
    let mut draft = Draft::open(&dir);
    draft.visible = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let mut phases = vec![];
    let mut lengths = vec![];
    let mut ids = std::collections::HashSet::new();
    for (index, title) in ["试播杯", "旅行杯", "试播杯"].into_iter().enumerate() {
        panel.host_profile(&dir);
        panel.host.enabled = true;
        let selected = Plan::load(&file).unwrap();
        assert_eq!(selected.sheet.items[0].title, title);
        assert_eq!(
            selected.sheet.materials.cards.len(),
            if index == 1 { 2 } else { 1 }
        );
        begin(&mut panel, &editor);
        let run = panel.active.as_ref().unwrap();
        let live = wait(run, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 550
        });
        let session = live["session_id"].as_str().unwrap().to_owned();
        assert!(ids.insert(session.clone()));
        assert_eq!(live["rundown"]["segments"][0]["title"], title);
        // Simulate another draft save between launch and the first host take.
        // The active controller continues to use the original launch revision.
        if index == 0 {
            draft.programme.review_table(&draft.plan.sheet, &table);
            for label in [
                "全部新增转待审",
                "本条已核对，审核通过",
                "替换第 1 段 · 试播杯",
                "检查全部选择",
            ] {
                click(&ctx, &mut draft, &editor, label);
                assert_eq!(Plan::load(&file).unwrap().sheet.items[0].title, title);
            }
            click(&ctx, &mut draft, &editor, "应用到房间草稿");
            assert_eq!(Plan::load(&file).unwrap().sheet.items[0].title, "旅行杯");
        } else if index == 1 {
            click(&ctx, &mut draft, &editor, "撤销本次更新");
            assert_eq!(Plan::load(&file).unwrap().sheet.items[0].title, "试播杯");
        }
        assert!(!draft.dirty());
        let mut scene = Scene::new(3, "product".into());
        scene.add(Input::Pattern).unwrap();
        scene
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        run.send(json!({"command":"take_scene","scene":scene,"expected":live["scene"]["version"],"captures":{}}));
        let playing = wait(run, |s| {
            s["rundown"]["state"] == "playing"
                && s["rundown"]["cursor_samples"].as_u64().unwrap_or(0) > 9600
        });
        assert_eq!(playing["rundown"]["segments"][0]["title"], title);
        assert_eq!(playing["rundown"]["segments"].as_array().unwrap().len(), 1);
        let expected_ms = playing["rundown"]["total_ms"].as_u64().unwrap();
        lengths.push(expected_ms);
        let done = wait(run, |s| s["rundown"]["state"] == "completed");
        assert_eq!(done["recording"]["state"], "recording");
        stop(&mut panel);
        let log = orange_sessions::record(&home, 1, &session).unwrap();
        assert_eq!(log.rundown.items, selected.sheet.items);
        assert_eq!(log.rundown.materials, selected.sheet.materials.published());
        assert_eq!(log.rundown.materials.cards.len(), 1);
        assert_eq!(
            log.rundown.items[0],
            log.rundown.materials.cards[0].segment().unwrap()
        );
        assert_eq!(log.recordings.len(), 1);
        assert!(log.recordings[0].complete);
        let (voiced_ms, peak) = recorded_voice(Path::new(&log.recordings[0].path));
        let mut report = vec![];
        orange_sessions::export(&home, 1, &session, &mut report).unwrap();
        let report = String::from_utf8(report).unwrap();
        for value in ["试播杯", "旅行杯", "配送信息", "不应播放", "CUP"] {
            assert!(!report.contains(value));
        }
        let phase = ["original", "updated", "undo"][index];
        phases.push(
            json!({"phase":phase,"draft_entries":selected.sheet.materials.cards.len(),
            "aired_entries":log.rundown.materials.cards.len(),"segments":log.rundown.items.len(),
            "speech_ms":expected_ms,"active_audio_ms":voiced_ms,"peak":peak,
            "launch_content_preserved":true,"diagnostics_redacted":true}),
        );
    }
    assert!(lengths[1] > lengths[0] + 1500);
    assert!(lengths[0].abs_diff(lengths[2]) < 250);
    eprintln!(
        "Catalogue replay evidence {}",
        json!({"phases":phases,"model":false,"receivers":0,"distinct_sessions":ids.len()})
    );
}
