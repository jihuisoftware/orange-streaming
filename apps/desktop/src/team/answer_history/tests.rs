use super::*;
use orange_program::team::answers::{Dispatch, PAGE, Report, Stage};

fn page(before: Option<i64>, more: bool) -> Page {
    let high = before.unwrap_or(112);
    let entries = (0..if more { PAGE } else { 3 })
        .map(|i| {
            let receipt = high - 1 - i as i64;
            let finished = i % 2 == 0;
            Entry {
                receipt,
                silence: None,
                comment: Some(receipt),
                selected_ms: None,
                selector: 3,
                method: Method::Model,
                draft: None,
                reviewer: Some(6),
                approved: Some(finished),
                withdrawn: !finished,
                dispatch: Dispatch::Accepted,
                progress: finished.then_some(Report {
                    receipt,
                    turn: 2,
                    stage: Stage::Finished,
                    start_48k: Some(48000),
                    onset_48k: Some(48960),
                    samples: Some(12000),
                }),
                finished,
            }
        })
        .collect();
    Page {
        show: 9,
        generation: 2,
        before,
        more,
        entries,
    }
}
#[test]
fn answer_history_rejects_wrong_pages_and_resumes_from_the_last_receipt() {
    let mut p = Panel::default();
    let key = Request {
        show: 9,
        generation: 2,
        before: None,
    };
    assert!(!p.receive(page(None, true)));
    p.request(key);
    let mut bad = page(None, true);
    bad.generation = 1;
    assert!(!p.receive(bad));
    let mut bad = page(None, true);
    bad.entries.swap(0, 1);
    assert!(!p.receive(bad));
    assert!(p.receive(page(None, true)));
    p.request(Request {
        before: Some(62),
        ..key
    });
    assert!(!p.receive(page(Some(63), true)));
    assert!(p.receive(page(Some(62), true)));
    assert_eq!(p.previous, [None]);
    p.request(Request {
        before: Some(12),
        ..key
    });
    assert!(p.receive(page(Some(12), false)));
    assert_eq!(p.previous, [None, Some(62)]);
    p.request(Request {
        before: Some(62),
        ..key
    });
    assert!(p.receive(page(Some(62), true)));
    assert_eq!(p.previous, [None]);
    p.request(key);
    assert!(p.receive(page(None, true)));
    assert!(p.previous.is_empty());
}
#[test]
fn answer_history_desk_filters_but_copies_the_entire_numeric_page() {
    let mut p = Panel::default();
    p.request(Request {
        show: 9,
        generation: 2,
        before: None,
    });
    assert!(p.receive(page(None, false)));
    let ctx = egui::Context::default();
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1060., 720.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(p.show(ui, 9, 2).is_none());
                });
            },
        )
    };
    let mut click = |name: &str| {
        draw(vec![]);
        let frame = draw(vec![]);
        let pos = frame
            .shapes
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text == name
                {
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .expect("control");
        let pointer = |pressed| {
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
        draw(pointer(true));
        draw(pointer(false))
    };
    click("本页仅看未确认完成");
    let out = click("复制整页脱敏记录");
    assert!(p.incomplete && p.copied);
    let raw = out
        .platform_output
        .commands
        .into_iter()
        .find_map(|cmd| {
            if let egui::OutputCommand::CopyText(s) = cmd {
                Some(s)
            } else {
                None
            }
        })
        .unwrap();
    let exported: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(exported["page"]["entries"].as_array().unwrap().len(), 3);
    assert_eq!(exported["schema"], "orange.team-answers.v1");
    assert!(!raw.contains("author_name") && !raw.contains("utterance"));
}
