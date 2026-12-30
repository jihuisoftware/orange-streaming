use super::*;
use orange_program::team::{Comment, replies::Desk};

fn feed() -> AudienceFeed {
    AudienceFeed {
        topics: None,
        replies: Some(Desk {
            can_approve: true,
            draft: None,
        }),
        shortlist: None,
        video: "only".into(),
        state: "live".into(),
        reason: String::new(),
        last_page_utc: None,
        online: true,
        received: 1,
        discarded: 0,
        gaps: 0,
        pending: vec![Comment {
            id: 31,
            author: "private".into(),
            body: "Where?".into(),
            posted_utc: "time".into(),
        }],
        selected: vec![],
    }
}
fn proposal(id: i64) -> Draft {
    Draft {
        id,
        comment: 31,
        author: 17,
        text: format!("Version {id}"),
        remaining_seconds: 91,
    }
}
fn click(p: &mut Panel, f: &AudienceFeed, label: &str) -> Option<AudienceOp> {
    let ctx = egui::Context::default();
    let mut command = None;
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(880., 610.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(action) = p.show(ui, f) {
                        command = Some(action);
                    }
                    p.choose(ui, f, 31);
                });
            },
        )
    };
    draw(vec![]);
    let frame = draw(vec![]);
    let pos = frame
        .shapes
        .into_iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = s.shape
                && t.galley.job.text == label
            {
                return Some(t.visual_bounding_rect().center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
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
    command
}

#[test]
fn team_reply_operator_must_check_the_exact_words_again_after_an_edit() {
    let mut p = Panel::default();
    let mut f = feed();
    assert!(click(&mut p, &f, "人工拟答").is_none());
    assert!(click(&mut p, &f, "提交团队审核").is_none());
    p.edit.as_mut().unwrap().text = "New text".into();
    assert!(
        matches!(click(&mut p,&f,"提交团队审核"),Some(AudienceOp::DraftReply{comment:31,replaces:None,text}) if text=="New text")
    );
    f.replies.as_mut().unwrap().draft = Some(proposal(6));
    assert!(click(&mut p, &f, "核对并批准…").is_none());
    assert_eq!(p.review, Some(6));
    f.replies.as_mut().unwrap().draft = Some(proposal(7));
    p.sync(Some(&f));
    assert!(p.review.is_none() && p.edit.is_none());
    assert!(click(&mut p, &f, "修改待审稿").is_none());
    assert_eq!(p.edit.as_ref().unwrap().text, "Version 7");
    p.edit.as_mut().unwrap().text = "  Revised  ".into();
    assert!(
        matches!(click(&mut p,&f,"提交团队审核"),Some(AudienceOp::DraftReply{comment:31,replaces:Some(7),text}) if text=="Revised")
    );
    f.replies.as_mut().unwrap().draft = Some(proposal(8));
    assert!(click(&mut p, &f, "核对并批准…").is_none());
    assert!(click(&mut p, &f, "返回核对").is_none());
    assert!(click(&mut p, &f, "核对并批准…").is_none());
    assert!(matches!(
        click(&mut p, &f, "确认批准播报"),
        Some(AudienceOp::ReviewReply {
            comment: 31,
            draft: 8,
            approve: true
        })
    ));
}

#[test]
fn team_reply_busy_voice_or_missing_source_clears_approval() {
    let mut p = Panel::default();
    let mut f = feed();
    f.replies.as_mut().unwrap().draft = Some(proposal(2));
    click(&mut p, &f, "核对并批准…");
    f.replies.as_mut().unwrap().can_approve = false;
    click(&mut p, &f, "核对并批准…");
    assert_eq!(p.review, None);
    assert!(matches!(
        click(&mut p, &f, "退回待审稿"),
        Some(AudienceOp::ReviewReply {
            comment: 31,
            draft: 2,
            approve: false
        })
    ));
    click(&mut p, &f, "修改待审稿");
    f.pending.clear();
    p.sync(Some(&f));
    assert!(p.edit.is_none());
    f = feed();
    click(&mut p, &f, "人工拟答");
    p.sync(None);
    assert!(p.edit.is_none() && p.review.is_none());
}
