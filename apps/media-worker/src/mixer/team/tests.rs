use super::*;

#[test]
fn team_media_return_first_sample_respects_silence_and_only_changes_the_stream() {
    for (n, ms) in [(0, 0), (25, 0), (50, 80)] {
        let edit = Edit {
            scene_revision: 2,
            revision: 0,
            target: n,
            fade_ms: ms,
        };
        let mut f = Fades::default();
        f.publish(2, 1920);
        assert!(!f.start_return(1, edit, 0));
        assert!(!f.start_return(
            1,
            Edit {
                revision: 1,
                ..edit
            },
            1920
        ));
        assert!(!f.start_return(
            1,
            Edit {
                scene_revision: 1,
                ..edit
            },
            1920
        ));
        assert!(f.start_return(1, edit, 1920));
        assert!(!f.start_return(1, edit, 1920));
        let (block, events) = f.advance::<1920>(1920, Some(3), None);
        let mut buses = [[38400; 1920]; 3];
        block.apply(&mut buses);
        assert_eq!(buses[0][0], if ms == 0 { i32::from(n) * 384 } else { 0 });
        assert_eq!(
            buses[0][1919],
            if ms == 0 { i32::from(n) * 384 } else { 9595 }
        );
        assert_eq!(buses[1..], [[38400; 1920]; 2]);
        assert_eq!(events[0].unwrap().from[0], 0);
        assert!(f.reading().unwrap().pending && f.reading().unwrap().last.is_none());
        f.publish(3, 3840);
        let r = f.reading().unwrap();
        assert!(r.valid() && !r.pending);
        assert_eq!(r.scene_revision, 3);
        assert_eq!(
            r.last,
            Some(Receipt {
                id: 1,
                edit,
                sample_48k: 1920,
                from: Some(0)
            })
        );
        assert_eq!(
            r.current,
            if ms == 0 {
                u32::from(n) * 10000
            } else {
                250000
            }
        );
        assert!(!f.start_return(1, edit, 3840));
    }
}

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
