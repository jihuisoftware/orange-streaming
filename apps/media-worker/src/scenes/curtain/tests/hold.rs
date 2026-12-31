use super::*;

fn ready() -> (Switcher, OnAir) {
    let (s, mut air) = fixture();
    for id in 1..=3 {
        air.current
            .sampled
            .instances
            .insert(id, 100 + u64::from(id));
    }
    tick(&s, &mut air, 0);
    (s, air)
}
fn edit(s: &Switcher, layer: u32, frozen: bool) -> Edit {
    let state = s.snapshot(true);
    let info: Status = serde_json::from_value(state["capture_cover"].clone()).unwrap();
    Edit::SetFrozen {
        layer,
        frozen,
        version: state["version"].as_u64().unwrap(),
        gate: 5,
        revision: info.revision,
        seen_ms: info.now_ms,
    }
}

#[test]
fn capture_hold_pins_the_delayed_image_and_resets_only_its_queue() {
    let (s, mut air) = ready();
    assert_eq!(s.snapshot(true)["capture_holds"][0]["enabled"], true);
    assert!(s.snapshot(false)["capture_holds"].is_null());
    let old = air.current.sampled.frames[&1].clone();
    let request = edit(&s, 1, true);
    s.edit_curtain(request, Some(5)).unwrap();
    assert!(s.edit_curtain(request, Some(5)).is_err());
    fill(&mut air.current, 18);
    tick(&s, &mut air, 1920);
    assert!(Arc::ptr_eq(&old, &air.current.sampled.frames[&1]));
    assert!(air.current.timing.status.is_empty());
    assert_eq!(s.status()["capture_cover"]["sample_48k"], 1920);
    assert_eq!(s.status()["capture_holds"][0]["phase"], "frozen");
    assert!(s.edit_curtain(request, Some(5)).is_err());
    assert!(s.edit_curtain(edit(&s, 1, true), Some(5)).is_err());
    s.edit_curtain(edit(&s, 3, true), Some(5)).unwrap();
    for i in 2..30 {
        fill(&mut air.current, i);
        tick(&s, &mut air, u64::from(i) * 1920);
        let frames = &air.current.sampled.frames;
        assert!(Arc::ptr_eq(&old, &frames[&1]));
        assert_eq!(frames[&2].get_pixel(0, 0)[0], i);
        assert_eq!(frames[&3].get_pixel(0, 0)[0], 2);
    }
    s.edit_curtain(edit(&s, 1, false), Some(5)).unwrap();
    fill(&mut air.current, 108);
    tick(&s, &mut air, 57600);
    assert_eq!(air.current.sampled.frames[&1].get_pixel(0, 0)[0], 108);
    assert_eq!(air.current.sampled.frames[&3].get_pixel(0, 0)[0], 2);
    assert_eq!(air.current.timing.status[&1].held_samples, 0);
}

#[test]
fn capture_hold_cannot_restore_a_stale_or_unsafe_picture() {
    for cause in ["loss", "issue", "resize", "replaced", "standby", "cover"] {
        let (s, mut air) = ready();
        s.edit_curtain(edit(&s, 2, true), Some(5)).unwrap();
        tick(&s, &mut air, 1920);
        let previous = edit(&s, 2, false);
        s.edit_curtain(previous, Some(5)).unwrap();
        fill(&mut air.current, 77);
        let mut gate = Some(5);
        match cause {
            "loss" => {
                air.current.sampled.frames.remove(&2);
            }
            "issue" => {
                air.current.sampled.issues.insert(2, "unavailable");
            }
            "resize" => {
                air.current
                    .sampled
                    .frames
                    .insert(2, Arc::new(RgbaImage::new(17, 12)));
            }
            "replaced" => {
                air.current.sampled.instances.insert(2, 984);
            }
            "standby" => gate = None,
            "cover" => s
                .edit_curtain(
                    Edit::Block {
                        group: Group::Screens,
                    },
                    None,
                )
                .unwrap(),
            _ => unreachable!(),
        }
        let ticket = s.curtain_frame(&mut air, gate);
        air.time_captures(3840, gate.is_none(), Some(&s));
        s.curtain_published(ticket, 3840);
        assert!(!air.current.sampled.frames.contains_key(&2), "{cause}");
        assert_eq!(s.status()["capture_holds"][1]["phase"], "blank");
        assert!(s.edit_curtain(previous, Some(5)).is_err());
        air.current.sampled.issues.clear();
        fill(&mut air.current, 190);
        tick(&s, &mut air, 5760);
        if cause == "cover" {
            assert!(s.edit_curtain(edit(&s, 2, false), Some(5)).is_err());
            s.edit_curtain(release(&s, Group::Screens), Some(5))
                .unwrap();
            fill(&mut air.current, 191);
            tick(&s, &mut air, 7680);
        }
        assert!(!air.current.sampled.frames.contains_key(&2));
        s.edit_curtain(edit(&s, 2, false), Some(5)).unwrap();
        fill(&mut air.current, 200);
        tick(&s, &mut air, 9600);
        assert_eq!(air.current.sampled.frames[&2].get_pixel(0, 0)[0], 200);
    }
}

#[test]
fn capture_hold_stays_on_outgoing_visit_and_checks_bounds() {
    let (s, mut air) = ready();
    assert!(s.edit_curtain(edit(&s, 4, true), Some(5)).is_err());
    assert!(s.edit_curtain(edit(&s, 1, true), None).is_err());
    air.current.scene.layers[0].locked = true;
    tick(&s, &mut air, 1920);
    assert!(s.edit_curtain(edit(&s, 1, true), Some(5)).is_err());
    s.edit_curtain(edit(&s, 2, true), Some(5)).unwrap();
    tick(&s, &mut air, 3840);
    {
        let mut state = s.state.lock().unwrap();
        let bank = &mut state.curtain;
        bank.signature[1].as_mut().unwrap().size = Some((4096, 4096));
        assert!(!bank.can_hold(3, true));
        assert!(bank.can_hold(2, false));
        bank.signature[2].as_mut().unwrap().size = Some((u32::MAX, u32::MAX));
        assert!(!bank.can_hold(3, true));
    }
    let mut next = Prepared::load(air.current.scene.clone(), None, &s.profile, false).unwrap();
    fill(&mut next, 110);
    next.sampled.instances = air.current.sampled.instances.clone();
    air.outgoing = Some(std::mem::replace(&mut air.current, next));
    fill(air.outgoing.as_mut().unwrap(), 212);
    tick(&s, &mut air, 5760);
    assert_eq!(air.current.sampled.frames[&2].get_pixel(0, 0)[0], 110);
    assert_eq!(
        air.outgoing.as_ref().unwrap().sampled.frames[&2].get_pixel(0, 0)[0],
        7
    );
    assert_eq!(s.status()["capture_holds"][1]["phase"], "live");
}
