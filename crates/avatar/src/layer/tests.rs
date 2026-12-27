use super::*;

#[test]
fn presenter_gesture_late_pictures_cannot_reopen_an_ended_greeting_or_mouth() {
    let mut f = Frame {
        image: Arc::new(RgbaImage::new(1, 1)),
        neutral: Arc::new(RgbaImage::new(1, 1)),
        credit: None,
        pid: 9,
        sample: 1920,
        mouth: 0,
        gestures: Default::default(),
        greeting: true,
        blink: false,
        strength: Some(100),
        at: Instant::now(),
    };
    let mut request = pose(3840, 0);
    let (rest, matched) = f.for_live(request, 0);
    assert!(Arc::ptr_eq(&rest, &f.neutral) && !matched);
    request.greeting = true;
    assert!(!f.for_live(request, 3840).1);
    let (active, matched) = f.for_live(request, 1920);
    assert!(Arc::ptr_eq(&active, &f.image) && matched);
    f.strength = Some(0);
    assert!(!f.for_live(request, 1920).1);
    f.strength = Some(90);
    f.mouth = 82;
    assert!(Arc::ptr_eq(&f.for_live(request, 1920).0, &f.neutral));
    request.mouth = 82;
    assert!(f.for_live(request, 1920).1);
}

#[test]
fn presenter_gesture_neutral_requests_keep_the_original_wire_shape() {
    let mut request = pose(0, 0);
    let doc = serde_json::to_value(request).unwrap();
    assert!(doc.get("greeting_strength").is_none());
    assert!(
        serde_json::from_value::<FrameRequest>(doc)
            .unwrap()
            .pose()
            .is_ok()
    );
    request.greeting_strength = Some(50);
    assert!(request.pose().is_err());
    request.greeting = true;
    assert!(request.pose().is_ok());
    request.greeting_strength = Some(101);
    assert!(request.pose().is_err());
}
