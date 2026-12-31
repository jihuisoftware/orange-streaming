use super::*;
fn fixture(phase: &str) -> Desk {
    let mut d = Desk::new();
    d.state["capture_holds"] = json!([{"layer":8,"group":"screens","phase":phase,"enabled":true}]);
    d.state["capture_cover"]["revision"] = 4.into();
    d.state["capture_cover"]["now_ms"] = 1000.into();
    d.press("采集画面定格");
    d
}

#[test]
fn capture_hold_review_requires_a_new_live_confirmation() {
    let mut d = fixture("live");
    assert_eq!(
        d.press("定格 #8"),
        Some(Edit::SetFrozen {
            layer: 8,
            frozen: true,
            version: 2,
            gate: 3,
            revision: 4,
            seen_ms: 1000
        })
    );
    for phase in ["frozen", "blank"] {
        let mut d = fixture(phase);
        assert_eq!(d.press("恢复实时 #8…"), None);
        d.state["capture_cover"]["now_ms"] = 1500.into();
        assert_eq!(
            d.press("确认恢复实时 #8"),
            Some(Edit::SetFrozen {
                layer: 8,
                frozen: false,
                version: 2,
                gate: 3,
                revision: 4,
                seen_ms: 1500
            })
        );
    }
}
#[test]
fn capture_hold_drops_stale_and_unsupported_requests() {
    for change in 0..8 {
        let mut d = fixture("frozen");
        d.press("恢复实时 #8…");
        assert!(d.panel.thaw.is_some());
        match change {
            0 => d.session = "replacement".into(),
            1 => d.state["version"] = 3.into(),
            2 => d.gate = None,
            3 => d.state["capture_cover"]["revision"] = 5.into(),
            4 => d.state["capture_holds"][0]["enabled"] = false.into(),
            5 => d.state["capture_holds"] = Value::Null,
            6 => d.state["capture_cover"]["mask"]["screens"] = true.into(),
            _ => d.panel.thaw.as_mut().unwrap().started -= Duration::from_secs(12),
        }
        assert_eq!(d.frame(vec![]).1, None);
        assert!(d.panel.thaw.is_none());
    }
}
