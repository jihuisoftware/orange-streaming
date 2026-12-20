use super::*;
use orange_program::{
    canvas::Canvas,
    video::{Rate, Resolution},
};

#[test]
#[ignore = "requires a registered asynchronous H.264 hardware encoder"]
fn hardware_video_pair() -> Result<()> {
    let id = std::env::var("ORANGE_TEST_HARDWARE_ENCODER")?;
    let _runtime = Runtime::start()?;
    assert!(
        VideoEncoder::new(
            1280,
            720,
            &Profile {
                encoder: Some("0".repeat(32)),
                ..Default::default()
            }
        )
        .is_err()
    );
    let device = catalog::find(&id)?;
    assert!(device.hardware);
    println!("{}", device.choice.name);
    drop(device);
    let mut profile = Profile {
        encoder: Some(id),
        ..Profile::default()
    };
    for (resolution, rate) in [
        (Resolution::P720, Rate::Fps25),
        (Resolution::P720, Rate::Fps30),
        (Resolution::P1080, Rate::Fps25),
        (Resolution::P1080, Rate::Fps30),
        (Resolution::P540, Rate::Fps30),
        (Resolution::P540, Rate::Fps25),
    ] {
        profile.resolution = resolution;
        profile.rate = rate;
        let fps = rate.fps();
        let mut pair = vec![];
        for c in [Canvas::Landscape, Canvas::Portrait] {
            let (w, h) = profile.resolution.size(c);
            eprintln!("opening {w}x{h} {fps}");
            let enc = VideoEncoder::new(w, h, &profile)?;
            assert!(enc.video.events.is_some());
            assert!(
                matches!(enc.header()?,Message::Video(0,v) if v.starts_with(&[0x17,0,0,0,0,1]))
            );
            pair.push((enc, vec![0u8; (w * h * 4) as usize], 0u32, Vec::new()));
        }
        for tick in 0..fps * 3 {
            for (enc, image, frames, keys) in &mut pair {
                if tick == fps / 2 {
                    enc.request_keyframe();
                }
                image[..320 * 180 * 4].fill(tick as u8);
                for packet in enc.frame(image)? {
                    let Message::Video(at, payload) = packet else {
                        panic!()
                    };
                    assert_eq!(at, *frames * 1000 / fps);
                    if payload.starts_with(&[0x17, 1]) {
                        keys.push(*frames);
                    }
                    *frames += 1;
                }
            }
        }
        for (_, _, frames, keys) in pair {
            eprintln!("received {frames} frames, IDRs at {keys:?}");
            assert_eq!(frames, fps * 3);
            assert_eq!(keys.first(), Some(&0));
            assert!(keys.len() >= 3 && keys.windows(2).all(|k| k[1] - k[0] <= fps));
        }
    }
    Ok(())
}
