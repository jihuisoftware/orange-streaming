//! Decode actual native AVC packets after reuse, refresh and a mid-GOP cut.
use super::*;
use crate::encode::VideoEncoder;
use orange_program::video::Rate;
use std::{path::PathBuf, process::Command};

fn annex_b(bytes: &[u8], output: &mut Vec<u8>) {
    output.extend_from_slice(&[0, 0, 0, 1]);
    output.extend_from_slice(bytes);
}

fn append(msg: Message, expected_ms: u32, output: &mut Vec<u8>) {
    let Message::Video(ms, data) = msg else {
        panic!("unexpected packet")
    };
    assert_eq!(ms, expected_ms);
    if data[1] == 0 {
        assert_eq!(data[10] & 31, 1);
        let sps = usize::from(u16::from_be_bytes([data[11], data[12]]));
        annex_b(&data[13..13 + sps], output);
        let p = 13 + sps;
        assert_eq!(data[p], 1);
        let pps = usize::from(u16::from_be_bytes([data[p + 1], data[p + 2]]));
        annex_b(&data[p + 3..p + 3 + pps], output);
        return;
    }
    let mut body = &data[5..];
    while !body.is_empty() {
        let n = u32::from_be_bytes(body[..4].try_into().unwrap()) as usize;
        annex_b(&body[4..4 + n], output);
        body = &body[4 + n..];
    }
}

#[test]
#[ignore = "native H.264 encoder and FFmpeg"]
fn static_work_decodes_both_rates_and_a_fresh_cover() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let profile = Profile {
            rate,
            ..Default::default()
        };
        let n = u64::from(rate.fps());
        let step = rate.samples() as u64;
        #[cfg(target_os = "macos")]
        let codec = VideoEncoder::concurrent(640, 360, &profile).unwrap();
        #[cfg(not(target_os = "macos"))]
        let codec = VideoEncoder::new(640, 360, &profile).unwrap();
        let mut encoder = Encoder::new(codec, &profile);
        let mut avc = vec![];
        append(encoder.header().unwrap(), 0, &mut avc);
        let red = [212u8, 25, 30, 255].repeat(640 * 360);
        let blue = [25u8, 30, 212, 255].repeat(640 * 360);
        let cut = 2 * n + 5;
        let refresh = 4 * n + 7;
        let mut reused = 0;
        for i in 0..5 * n {
            let packet = encoder
                .compress(if i < cut { &red } else { &blue }, i * step, i == refresh)
                .unwrap();
            let [msg] = packet.as_slice() else {
                panic!("frame count at {i}")
            };
            if i == cut || i == refresh {
                assert!(matches!(msg,Message::Video(_,data) if data[0]==0x17));
                assert!(!encoder.reused());
            }
            reused += usize::from(encoder.reused());
            append(msg.clone(), (i * step / 48) as u32, &mut avc);
        }
        assert!(
            reused >= n as usize,
            "static video never reused a full second"
        );
        let rgb = decode_rgb(avc, "scale=16:16:flags=area");
        let (frames, rest) = rgb.as_chunks::<768>();
        assert!(rest.is_empty());
        assert_eq!(frames.len(), (5 * n) as usize);
        for (i, frame) in frames.iter().enumerate() {
            for &[r, _, b] in frame.as_chunks::<3>().0 {
                assert!(
                    if (i as u64) < cut {
                        r > 155 && b < 80
                    } else {
                        b > 155 && r < 80
                    },
                    "frame {i}"
                );
            }
        }
        println!(
            "Still AVC evidence {}",
            serde_json::json!({"fps":n,"frames":frames.len(),"reused":reused,
            "first_blue":cut,"refresh":refresh,"hardware":encoder.hardware_active()})
        );
    }
}

fn decode_rgb(avc: Vec<u8>, scale: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.h264");
    std::fs::write(&file, avc).unwrap();
    let tool = PathBuf::from(std::env::var_os("FFMPEG_BIN").unwrap())
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let result = Command::new(tool)
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args([
            "-vf",
            scale,
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}

#[test]
#[ignore = "native AVC, exact loop reuse and FFmpeg"]
fn static_work_decodes_motion_with_a_midcycle_cut() {
    use super::super::Lane;
    use orange_program::{canvas::Canvas, signal::TestPattern};
    use std::time::{Duration, Instant};
    for rate in [Rate::Fps25, Rate::Fps30] {
        let n = u64::from(rate.fps());
        let step = rate.samples() as u64;
        let mut lane = Lane::start(step, move || {
            let profile = Profile {
                rate,
                ..Default::default()
            };
            #[cfg(target_os = "macos")]
            let codec = VideoEncoder::concurrent(1280, 720, &profile)?;
            #[cfg(not(target_os = "macos"))]
            let codec = VideoEncoder::new(1280, 720, &profile)?;
            Ok(Encoder::new(codec, &profile))
        })
        .unwrap();
        let mut avc = vec![];
        append(lane.header.clone(), 0, &mut avc);
        let mut pixels = vec![0; 1280 * 720 * 4];
        let cut = 3 * n + 7;
        let mut local = 0;
        for i in 0..4 * n {
            let at = i * step;
            if i < cut {
                TestPattern::default().paint(Canvas::Landscape, at, &mut pixels);
            } else {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    *pixel = [20, 35, 215, 255];
                }
            }
            lane.begin(at, &mut pixels).unwrap();
            let hit = lane.local.is_some();
            assert_eq!(hit, (n..cut).contains(&i), "frame {i} at {rate:?}");
            local += u64::from(hit);
            // Hits must be ready even with no time left to wait.
            let until = Instant::now()
                + if hit {
                    Duration::ZERO
                } else {
                    Duration::from_secs(3)
                };
            let packet = lane.finish(at, &mut pixels, until).unwrap();
            let [picture] = packet.as_slice() else {
                panic!("packet count at {i}")
            };
            if i == cut || i % n == 0 {
                assert!(matches!(picture,Message::Video(_,b) if b[0]==0x17));
            }
            append(picture.clone(), (at / 48) as u32, &mut avc);
        }
        assert_eq!(lane.timing.reused, local);
        assert_eq!(lane.timing.replies, 4 * n);
        let rgb = decode_rgb(avc, "scale=320:180:flags=area");
        let (frames, tail) = rgb.as_chunks::<{ 320 * 180 * 3 }>();
        assert!(tail.is_empty());
        assert_eq!(frames.len() as u64, 4 * n);
        let mut max_error = 0;
        for (i, frame) in frames.iter().enumerate() {
            let i = i as u64;
            let pixels = frame.as_chunks::<3>().0;
            if i >= cut {
                assert!(
                    pixels.iter().all(|&[r, _, b]| r < 80 && b > 150),
                    "stale frame {i}"
                );
                continue;
            }
            let marker = pixels[146 * 320..147 * 320]
                .iter()
                .position(|&[r, g, b]| r > 160 && g > 50 && b < 65)
                .expect("missing sweep");
            let expected = ((i % n) * 320 / n) as usize;
            let error = marker.abs_diff(expected);
            assert!(
                error <= 1,
                "frame {i} starts at {marker}, expected {expected}"
            );
            max_error = max_error.max(error);
            let flash = pixels[170 * 320][0];
            assert!(
                if i % n * step < 1920 {
                    flash > 170
                } else {
                    flash < 70
                },
                "flash at {i}"
            );
        }
        println!(
            "Loop AVC evidence {}",
            serde_json::json!({"fps":n,"frames":4*n,"first_blue":cut,"reused":local,
           "sweep_error_px_at_320":max_error,"hardware":lane.timing.hardware})
        );
    }
}
