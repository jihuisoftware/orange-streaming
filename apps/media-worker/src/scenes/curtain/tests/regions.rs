use super::*;
use orange_program::scene::Rect;

fn edit(s: &Switcher, gate: Option<u64>, change: Change) -> Edit {
    let view = s.status();
    let status: Status = serde_json::from_value(view["capture_cover"].clone()).unwrap();
    Edit::OutputMask {
        change,
        gate,
        version: view["version"].as_u64().unwrap(),
        revision: status.revision,
        seen_ms: status.now_ms,
    }
}
const BOTH: Change = Change::Add {
    canvas: Canvas::Landscape,
    both: true,
    rect: Rect::FULL,
};
const OPEN: Change = Change::Remove {
    canvas: Canvas::Landscape,
    rect: Rect::FULL,
};

#[test]
fn output_mask_fences_release_and_rechecks_the_scene_at_the_frame() {
    let (mut s, mut air) = fixture();
    s.canvases = vec![Canvas::Landscape];
    tick(&s, &mut air, 0);
    assert!(s.edit_curtain(edit(&s, Some(5), BOTH), Some(5)).is_err());
    s.canvases.push(Canvas::Portrait);
    let old = s.curtain_frame(&mut air, Some(5));
    let change = edit(&s, Some(5), BOTH);
    s.edit_curtain(change, Some(5)).unwrap();
    assert!(s.edit_curtain(change, Some(5)).is_err());
    s.curtain_published(old, 0);
    assert_eq!(s.status()["capture_cover"]["pending"], true);
    let applied = s.curtain_frame(&mut air, Some(5));
    assert_eq!(applied.masks.rows(Canvas::Landscape), [Rect::FULL]);
    assert_eq!(applied.masks.rows(Canvas::Portrait), [Rect::FULL]);
    s.curtain_published(applied, 1920);
    assert_eq!(s.status()["capture_cover"]["pending"], false);
    assert!(s.snapshot(false)["output_masks"].is_null());
    assert!(s.edit_curtain(change, Some(5)).is_err());
    let unlock = edit(&s, Some(5), OPEN);
    s.edit_curtain(unlock, Some(5)).unwrap();
    s.state.lock().unwrap().version += 1;
    tick(&s, &mut air, 3840);
    assert_eq!(s.status()["capture_cover"]["declined"], true);
    assert!(s.edit_curtain(unlock, Some(5)).is_err());
    let a = s.curtain_frame(&mut air, Some(5));
    assert_eq!(a.masks.rows(Canvas::Landscape), [Rect::FULL]);
    assert!(s.edit_curtain(edit(&s, None, OPEN), None).is_err());
    let confirm = edit(&s, Some(5), OPEN);
    s.edit_curtain(confirm, Some(5)).unwrap();
    let b = s.curtain_frame(&mut air, Some(5));
    assert!(b.masks.rows(Canvas::Landscape).is_empty());
    assert_eq!(a.masks.rows(Canvas::Landscape), [Rect::FULL]);
    assert_eq!(b.masks.rows(Canvas::Portrait), [Rect::FULL]);
    s.curtain_published(b, 5760);
    assert_eq!(s.status()["capture_cover"]["sample_48k"], 5760);
}

#[test]
fn output_masks_allow_only_addition_behind_standby_and_cancel_pending_reveals() {
    let (mut s, mut air) = fixture();
    s.canvases = vec![Canvas::Landscape, Canvas::Portrait];
    tick(&s, &mut air, 0);
    s.edit_curtain(edit(&s, None, BOTH), None).unwrap();
    let ticket = s.curtain_frame(&mut air, None);
    s.curtain_published(ticket, 1920);
    assert!(s.edit_curtain(edit(&s, None, OPEN), None).is_err());
    s.edit_curtain(edit(&s, Some(6), OPEN), Some(6)).unwrap();
    s.edit_curtain(
        Edit::Block {
            group: Group::Screens,
        },
        None,
    )
    .unwrap();
    let next = s.curtain_frame(&mut air, Some(6));
    assert_eq!(next.masks.rows(Canvas::Landscape), [Rect::FULL]);
    assert_eq!(next.masks.rows(Canvas::Portrait), [Rect::FULL]);
}
