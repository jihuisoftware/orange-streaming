use super::*;
use crate::rundown::Rundown;
use serde_json::json;
fn mark(at_ms: u32) -> Mark {
    Mark {
        at_ms,
        action: Action::Greet,
    }
}

#[test]
fn script_gestures_use_the_next_visual_boundary_once() {
    for step in [1920, 1600] {
        let cues = [
            mark(0),
            mark(41),
            mark(81),
            mark(121),
            mark(1003),
            mark(1800),
        ];
        let seen: Vec<_> = (0..86400)
            .step_by(step)
            .filter_map(|t| due(&cues, t, step, 86400).map(|m| (t, m.at_ms)))
            .collect();
        assert_eq!(seen.len(), 5);
        for ((t, ms), cue) in seen.into_iter().zip(cues) {
            assert_eq!(ms, cue.at_ms);
            assert!(t >= ms as usize * 48 && t < ms as usize * 48 + step);
        }
        assert_eq!(due(&cues, 86400, step, 86400), None);
    }
}
#[test]
fn script_gestures_validate_before_freezing_and_omit_empty_tracks() {
    let old = json!({"items":[{"kind":"product","title":"Cup","text":"One"}]});
    let mut sheet: Rundown = serde_json::from_value(old).unwrap();
    let encoded = serde_json::to_value(&sheet).unwrap();
    assert!(encoded.get("opening_gestures").is_none());
    assert!(encoded["items"][0].get("gestures").is_none());
    for bad in [
        vec![mark(1), mark(40)],
        vec![mark(40), mark(0)],
        vec![mark(MAX_MS + 1)],
        (0..=8).map(|i| mark(40 * i)).collect(),
    ] {
        sheet.items[0].gestures = bad.clone();
        assert!(sheet.validate(false).is_err());
        sheet.items[0].gestures.clear();
        sheet.opening_gestures = bad;
        assert!(sheet.validate(true).is_err());
        sheet.opening_gestures.clear();
    }
    sheet.items[0].gestures = vec![mark(0), mark(40), mark(MAX_MS)];
    sheet.opening_gestures = vec![mark(120)];
    sheet.validate(true).unwrap();
    sheet.freeze(None);
    assert_eq!(
        serde_json::from_value::<Rundown>(json!(sheet)).unwrap(),
        sheet
    );
    sheet.items.clear();
    assert!(sheet.scripted("hello"));
    assert!(!sheet.scripted(" "));
    assert!(serde_json::from_value::<Mark>(json!({"action":"ask","at_ms":0})).is_err());
    assert!(
        serde_json::from_value::<Mark>(json!({"action":"blink","at_ms":0,"text":"x"})).is_err()
    );
}
