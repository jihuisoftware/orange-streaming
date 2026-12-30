mod files;
mod ui;
use super::*;

fn sample() -> Panel {
    let mut p = Panel {
        draft: "开场\n\n商品介绍\n\n结束".into(),
        ..Default::default()
    };
    p.prepare().unwrap();
    p.sections[0].scene = Some(1);
    p.sections[1].scene = Some(2);
    p.mode = Mode::Scenes;
    p
}
#[test]
fn section_breaks_and_rundown_copy_keep_only_the_spoken_words() {
    use orange_program::rundown::{Kind, Segment};
    let r = Rundown {
        items: vec![Segment {
            title: "not for speech".into(),
            text: "产品\n\n 说明".into(),
            kind: Kind::Product,
            gestures: vec![],
        }],
        ..Default::default()
    };
    let text = from_sheet(" 欢迎 ", &r).unwrap();
    assert_eq!(text, "欢迎\n\n产品\n说明");
    assert_eq!(r.items[0].text, "产品\n\n 说明");
    let split = sections("\r\n first\r\n next \r\n  \n\n二\n").unwrap();
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].text, "first\nnext");
    assert_eq!(split[1].text, "二");
    for bad in [
        " \n ".into(),
        "a\n\n".repeat(MAX_SECTIONS + 1),
        "中".repeat(4001),
        "a".repeat(LIMIT + 1),
    ] {
        assert!(sections(&bad).is_err());
    }
}
#[test]
fn only_accepted_scene_visits_move_the_reader_and_stale_updates_cannot_rewind() {
    let mut p = sample();
    let visit = |version, scene| Feed::OnAir {
        session: "s",
        version,
        scene,
    };
    assert!(p.follow(visit(0, 1)).is_none());
    p.scroll.play();
    assert!(p.follow(Feed::Changing).is_some());
    assert_eq!(p.index, 0);
    assert!(p.follow(visit(1, 2)).is_none());
    assert_eq!(p.index, 1);
    assert!(p.scroll.playing());
    assert!(p.follow(visit(0, 1)).is_some());
    assert!(!p.scroll.playing());
    assert_eq!(p.index, 1);
    assert!(p.follow(visit(2, 3)).is_some());
    assert_eq!(p.index, 1);
    assert!(p.follow(visit(3, 1)).is_none());
    assert_eq!(p.index, 0);
    p.scroll.play();
    assert!(p.follow(Feed::Waiting).is_some());
    assert!(!p.scroll.playing());
    p.scroll.play();
    p.follow(Feed::OnAir {
        session: "next",
        version: 0,
        scene: 2,
    });
    assert_eq!(p.index, 1);
    assert!(!p.scroll.playing());
    p.edit();
    p.changed();
    assert!(p.sections.is_empty() && p.mode == Mode::Single);
}
#[test]
fn incomplete_or_private_snapshots_do_not_select_a_paragraph() {
    let mut scene = serde_json::json!({"id":2,"version":4,"pending":false});
    let mut p = sample();
    for feed in [
        Feed::read(None, &scene, true),
        Feed::read(Some("live"), &scene, false),
    ] {
        assert!(p.follow(feed).is_some() && p.index == 0);
    }
    scene["transition"] = serde_json::json!({"target":"Test"});
    assert!(p.follow(Feed::read(Some("live"), &scene, true)).is_some());
    assert_eq!(p.index, 0);
    scene["transition"] = Value::Null;
    assert!(p.follow(Feed::read(Some("live"), &scene, true)).is_none());
    assert_eq!(p.index, 1);
}
