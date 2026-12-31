use super::*;
use orange_program::scene::{
    Rect,
    media::{Clip, Format, MediaFile},
    motion::{Interpolation, Key, Repeat, Track},
};

fn clip(format: Format) -> Input {
    Input::Media {
        clip: Clip::new(MediaFile {
            digest: "1".repeat(64),
            format,
        }),
    }
}

#[test]
fn static_work_media_audio_hidden_video_and_device_visibility_are_per_output() {
    let mut scene = Scene::new(1, "Mixed output".into());
    scene.add(clip(Format::Wav)).unwrap();
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Still);
    scene.add(clip(Format::Mp4)).unwrap();
    scene.layers[1].portrait.visible = false;
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Live);
    assert_eq!(opening(&scene, Canvas::Portrait, false), Opening::Still);
    scene.layers[1].overlay = true;
    assert_eq!(opening(&scene, Canvas::Landscape, true), Opening::Still);
    scene.layers[1].input = Input::Capture {
        source: orange_program::scene::capture::Kind::Window,
        target: None,
        stretch: true,
        standby_on_loss: true,
    };
    assert_eq!(opening(&scene, Canvas::Landscape, false), Opening::Live);
    assert_eq!(opening(&scene, Canvas::Portrait, false), Opening::Still);
    scene.layers[1].input = Input::Avatar {
        digest: "a".repeat(64),
    };
    assert_eq!(opening(&scene, Canvas::Landscape, true), Opening::Live);
    scene.layers[1].portrait.visible = true;
    scene.layers[1].portrait.opacity = 0;
    assert_eq!(opening(&scene, Canvas::Portrait, false), Opening::Still);
}

#[test]
fn static_work_motion_on_one_canvas_does_not_spend_a_single_preparation_tick_on_it() {
    let (mut air, mut wide, mut left, wide_calls) = session(None);
    let (_, mut tall, mut right, tall_calls) = session(None);
    let mut scene = air.current.scene.clone();
    scene.add(Input::Solid { rgb: [111, 15, 20] }).unwrap();
    scene.layers[0].motion.landscape = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::Once,
        keys: vec![Key {
            at_ms: 1000,
            bounds: Rect {
                x: 500,
                w: 500,
                ..Rect::FULL
            },
            opacity: 100,
            interpolation: Interpolation::Linear,
        }],
    }));
    air = OnAir::new(
        Prepared::with_profile(
            scene,
            None,
            &Profile {
                resolution: Resolution::P540,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let sentinel = left.clone();
    prime(
        &mut air,
        &mut [
            Target::new(Canvas::Landscape, false, &mut wide, &mut left),
            Target::new(Canvas::Portrait, false, &mut tall, &mut right),
        ],
        Duration::from_secs(3),
        || false,
    );
    assert!(wide_calls.lock().unwrap().is_empty());
    assert!(wide.timing.opening.is_none() && left == sentinel);
    assert_eq!(tall_calls.lock().unwrap().len(), 25);
    let report = tall.timing.opening.unwrap();
    assert!(report.ready);
    assert_eq!(report.renders, 1);
    first(&mut wide, &mut left, 77);
    assert_eq!(*wide_calls.lock().unwrap(), [(0, true)]);
}
