use super::*;

#[test]
fn team_media_fade_rejects_expired_or_covered_commands_and_waits_for_submission() {
    let edit = Edit {
        scene_revision: 3,
        revision: 0,
        target: 0,
        fade_ms: 500,
    };
    let mut f = Fades::default();
    assert!(!f.queue(1, edit, 0));
    assert!(f.reading().is_none());
    f.publish(3, 1920);
    assert!(!f.queue(0, edit, 0));
    assert!(!f.queue(
        1,
        Edit {
            revision: 1,
            ..edit
        },
        0
    ));
    assert!(f.queue(1, edit, 0));
    assert!(!f.queue(2, edit, 0));
    let (block, events) = f.advance::<1920>(1920, Some(3), None);
    let mut buses = [[3000; 1920]; 3];
    block.apply(&mut buses);
    assert_eq!(buses, [[3000; 1920]; 3]);
    assert_eq!(events, [None, None]);
    let reading = f.reading().unwrap();
    assert!(reading.pending && reading.last.is_none());
    f.publish(3, 3840);
    let r = f.reading().unwrap();
    assert!(r.valid() && !r.pending && r.last.unwrap().from.is_none());
    assert_eq!(r.revision, 0);
    assert!(!f.queue(1, edit, u64::MAX));
    assert!(f.queue(2, edit, u64::MAX));
    f.advance::<1920>(3840, None, None);
    f.publish(4, 5760);
    assert!(f.reading().unwrap().last.unwrap().from.is_none());
    assert!(!f.queue(3, edit, u64::MAX));
}
