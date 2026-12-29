//! Identical calibration scene for the previous and current packaged workers.
//! Measure the programme's own frame counters and independently decode each file.
use super::*;
use orange_program::video::{FrameWork, PeakFrame};

fn measure(file: &Path, rate: Rate, tall: bool, clean: bool, origin: u64) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let step = rate.samples() as u64;
    let first = (origin + step / 2) / step;
    let mut flashes = 0usize;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let pixel = |x: usize, y: usize| {
            let offset = ((y * h / 100) * w + x * w / 100) * 3;
            &frame[offset..offset + 3]
        };
        let marker = if tall { pixel(20, 40) } else { pixel(40, 40) };
        if clean {
            assert!(
                marker[1] > 160 && marker[0] < 65,
                "overlay leaked at frame {i}: {marker:?}"
            );
        } else {
            assert!(
                marker[0] > 155 && marker[1] < 70 && marker[2] < 70,
                "missing marker at frame {i}: {marker:?}"
            );
        }
        let sample = (first + i as u64) * step;
        let flash = pixel(50, 94)[1] > 145;
        assert_eq!(
            flash,
            sample % 48000 < 1920,
            "unexpected flash at {sample} on {tall}/{clean}"
        );
        flashes += usize::from(flash);
    }
    assert!(flashes >= 5);
    json!({"tall":tall,"clean":clean,"frames":counts[0],"aac_packets":counts[1],"max_pts_error_us":gaps,"origin_48k":origin,"flash_frames":flashes})
}

fn run(rate: Rate, baseline: bool) -> Value {
    let (dir, _, mut panel) = prepare(&format!("encoding-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let mut main = Scene::new(1, "Calibration".into());
    main.add(Input::Pattern).unwrap();
    main.tone = true;
    main.add(Input::Solid { rgb: [214, 16, 18] }).unwrap();
    main.layers[1].overlay = true;
    main.layers[1].landscape.bounds = Rect {
        x: 350,
        y: 350,
        w: 100,
        h: 100,
    };
    main.layers[1].portrait.bounds = Rect {
        x: 150,
        y: 350,
        w: 100,
        h: 100,
    };
    let mut deck = Deck::default();
    deck.scenes[0] = main;
    let mut desk = PlacementDesk::with_deck(&background::root(), deck);
    desk.draw(vec![]);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    panel.recording.as_mut().unwrap().clean = true;
    panel.recording.as_mut().unwrap().canvas = Some(Canvas::Landscape);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &desk.editor);
    let first = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    let done = wait(panel.active.as_ref().unwrap(), |s| {
        s["programme"]["frame"].as_u64().unwrap_or_default() >= u64::from(rate.fps()) * 6
    });
    for (i, d) in done["destinations"].as_array().unwrap().iter().enumerate() {
        assert_eq!(first["destinations"][i]["connection"], d["connection"]);
        assert_eq!(d["quality"]["retries"], 0);
    }
    let video = &done["programme"];
    assert_eq!(video["video_encoders"], 3);
    let work: FrameWork = serde_json::from_value(video["frame_work"].clone()).unwrap();
    assert_eq!(work.frames, video["frame"].as_u64().unwrap() + 1);
    if baseline {
        assert!(video["parallel_video_encoders"].is_null());
    } else {
        assert_eq!(video["parallel_video_encoders"], 2);
        let peak: PeakFrame = serde_json::from_value(video["peak_frame"].clone()).unwrap();
        assert!(peak.matches(&work));
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        first["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        measure(&dir.join("wide.flv"), rate, false, false, origin(0)),
        measure(&dir.join("tall.flv"), rate, true, false, origin(1)),
        measure(&files[0], rate, false, true, 0),
    ];
    json!({"fps":rate.fps(),"prior_worker":baseline,"frame_work":work,"peak_frame":video["peak_frame"],
        "profile":video["profile"]["resolution"],"parallel_encoders":video["parallel_video_encoders"],
        "publish_us_per_frame":work.publish_us/work.frames,"same_connections":true,"outputs":outputs})
}

#[test]
#[ignore = "packaged media worker, FFmpeg and two local receivers"]
fn parallel_encoding_keeps_both_canvases_and_private_frames_in_step() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Concurrent encoding evidence {}", run(rate, false));
    }
}

#[test]
#[ignore = "reference measurement only, requires the 4163b6c packaged worker"]
fn serial_encoding_reference_before_concurrent_dispatch() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Serial encoding evidence {}", run(rate, true));
    }
}
