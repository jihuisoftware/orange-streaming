use super::*;

fn request() -> Still {
    Still {
        canvas: Canvas::Portrait,
        standby: 1,
        cover: Some(9),
    }
}

#[test]
fn claim_is_exclusive_and_an_abandoned_capture_does_not_reach_the_next_reader() {
    let slot = Slot::default();
    let guard = slot.busy.try_acquire().unwrap();
    assert!(slot.busy.try_acquire().is_err());
    let mut first = slot.arm(request(), 4);
    assert!(slot.begin_frame().is_some());
    assert!(first.try_recv().is_err());
    assert!(slot.begin_frame().is_none());
    let mut cancelled = slot.arm(request(), 4);
    slot.cancel();
    assert!(slot.begin_frame().is_none());
    assert!(cancelled.try_recv().is_err());
    let old = slot.arm(request(), 4);
    let delayed = slot.begin_frame().unwrap();
    drop(old);
    drop(guard);
    let _guard = slot.busy.try_acquire().unwrap();
    let mut current = slot.arm(request(), 4);
    delayed.submit(12, &[4; 4]);
    assert!(current.try_recv().is_err());
    let shot = slot.begin_frame().unwrap();
    assert_eq!(shot.canvas, Canvas::Portrait);
    shot.submit(34, &[1, 2, 3, 4]);
    assert_eq!(current.try_recv().unwrap(), (34, vec![1, 2, 3, 4]));
}

#[test]
fn render_never_waits_for_the_slot_and_rejects_a_malformed_buffer() {
    let slot = Slot::default();
    let mut rx = slot.arm(request(), 8);
    {
        let _lock = slot.next.lock().unwrap();
        assert!(slot.begin_frame().is_none());
    }
    slot.begin_frame().unwrap().submit(10, &[8; 4]);
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
}
