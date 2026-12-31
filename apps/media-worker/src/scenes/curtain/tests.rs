use super::*;
mod hold;
mod regions;
use crate::scenes::Prepared;
use image::{Rgba, RgbaImage};
use orange_program::scene::{Scene, capture::Kind};
use std::sync::Arc;

fn fixture() -> (Switcher, OnAir) {
    let mut scene = Scene::new(1, "test".into());
    for source in [Kind::Window, Kind::Display, Kind::Camera] {
        scene
            .add(Input::Capture {
                source,
                target: None,
                stretch: true,
                standby_on_loss: false,
            })
            .unwrap();
    }
    scene.layers[0].video_delay_ms = 400;
    let s = Switcher::default();
    s.published(&scene, 0);
    let prepared = Prepared::load(scene, None, &s.profile, false).unwrap();
    let mut air = OnAir::new(prepared);
    fill(&mut air.current, 7);
    (s, air)
}
fn fill(p: &mut Prepared, value: u8) {
    let frame = Arc::new(RgbaImage::from_pixel(16, 12, Rgba([value, 15, 30, 255])));
    for id in 1..=4 {
        p.sampled.frames.insert(id, frame.clone());
    }
}
fn release(s: &Switcher, group: Group) -> Edit {
    let mut view = s.snapshot(true);
    let info: Status = serde_json::from_value(view["capture_cover"].take()).unwrap();
    Edit::Release {
        group,
        version: view["version"].as_u64().unwrap(),
        gate: 5,
        revision: info.revision,
        seen_ms: info.now_ms,
    }
}
fn tick(s: &Switcher, air: &mut OnAir, at: u64) {
    let ticket = s.curtain_frame(air, Some(5));
    air.time_captures(at, false, Some(s));
    s.curtain_published(ticket, at);
}
#[test]
fn curtain_covers_both_sides_discards_old_delay_and_never_stops_other_layers() {
    let (s, mut air) = fixture();
    tick(&s, &mut air, 0);
    assert!(air.current.timing.status.contains_key(&1));
    let mut old = Prepared::load(air.current.scene.clone(), None, &s.profile, false).unwrap();
    fill(&mut old, 18);
    air.outgoing = Some(old);
    s.edit_curtain(
        Edit::Block {
            group: Group::Screens,
        },
        None,
    )
    .unwrap();
    let ticket = s.curtain_frame(&mut air, Some(5));
    air.time_captures(1920, false, Some(&s));
    for p in [&air.current, air.outgoing.as_ref().unwrap()] {
        assert_eq!(
            p.sampled.frames.keys().copied().collect::<Vec<_>>(),
            vec![3, 4]
        );
        assert!(p.timing.status.is_empty());
    }
    let request = release(&s, Group::Screens);
    assert!(s.edit_curtain(request, Some(5)).is_err());
    assert!(s.overview().unwrap().mask_pending);
    s.curtain_published(ticket, 1920);
    let overview = s.overview().unwrap();
    assert!(!overview.mask_pending);
    assert_eq!(overview.minimum_sample, 1920);
    assert!(
        !s.snapshot(true)["capture_cover"]["pending"]
            .as_bool()
            .unwrap()
    );
    air.outgoing = None;
    s.edit_curtain(request, Some(5)).unwrap();
    fill(&mut air.current, 220);
    tick(&s, &mut air, 3840);
    assert_eq!(air.current.sampled.frames[&1].get_pixel(0, 0)[0], 220);
    assert_eq!(air.current.timing.status[&1].held_samples, 0);
    assert!(s.edit_curtain(request, Some(5)).is_err());
    s.edit_curtain(
        Edit::Block {
            group: Group::Cameras,
        },
        Some(5),
    )
    .unwrap();
    fill(&mut air.current, 211);
    tick(&s, &mut air, 5760);
    assert!(air.current.sampled.frames.contains_key(&1));
    assert!(air.current.sampled.frames.contains_key(&2));
    assert!(!air.current.sampled.frames.contains_key(&3));
    assert!(air.current.sampled.frames.contains_key(&4));
    assert!(s.snapshot(false)["capture_cover"].is_null());
}

#[test]
fn curtain_stale_releases_cannot_survive_new_input_take_or_standby() {
    for change in 0..6 {
        let (s, mut air) = fixture();
        let block = Edit::Block {
            group: Group::Screens,
        };
        s.edit_curtain(block, None).unwrap();
        tick(&s, &mut air, 0);
        let open = release(&s, Group::Screens);
        assert!(s.edit_curtain(open, None).is_err());
        s.edit_curtain(open, Some(5)).unwrap();
        assert!(s.edit_curtain(open, Some(5)).is_err());
        fill(&mut air.current, 199);
        let mut gate = Some(5);
        match change {
            0 => {
                air.current.sampled.instances.insert(1, 432);
            }
            1 => {
                air.current.sampled.frames.remove(&2);
            }
            2 => gate = None,
            3 => {
                s.state.lock().unwrap().version += 1;
            }
            4 => {
                s.edit_curtain(block, None).unwrap();
            }
            _ => {
                air.current
                    .sampled
                    .frames
                    .insert(1, Arc::new(RgbaImage::new(10, 10)));
            }
        }
        let ticket = s.curtain_frame(&mut air, gate);
        assert!(!air.current.sampled.frames.contains_key(&1));
        s.curtain_published(ticket, 1920);
        let state = s.status();
        assert_eq!(state["capture_cover"]["mask"]["screens"], true);
        assert_eq!(state["capture_cover"]["declined"], change != 4);
        assert!(s.edit_curtain(open, Some(5)).is_err());
        if change == 1 {
            assert!(
                s.edit_curtain(release(&s, Group::Screens), Some(5))
                    .is_err()
            );
        }
    }
}

#[test]
fn curtain_confirmation_expires_and_in_flight_acks_cannot_clear_a_later_block() {
    let (s, mut air) = fixture();
    let t = s.curtain_frame(&mut air, Some(5));
    s.edit_curtain(
        Edit::Block {
            group: Group::Screens,
        },
        None,
    )
    .unwrap();
    s.curtain_published(t, 0);
    assert_eq!(s.status()["capture_cover"]["pending"], true);
    tick(&s, &mut air, 1920);
    let state = s.state.lock().unwrap();
    let edit = Edit::Release {
        group: Group::Screens,
        version: 0,
        revision: state.curtain.status.revision,
        gate: 5,
        seen_ms: 100,
    };
    assert!(!eligible(&state, edit, Some(5), 99));
    assert!(eligible(&state, edit, Some(5), 3100));
    assert!(!eligible(&state, edit, Some(5), 3101));
}
