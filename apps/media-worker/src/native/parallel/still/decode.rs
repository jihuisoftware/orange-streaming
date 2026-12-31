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
                "scale=16:16:flags=area",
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
        let (frames, rest) = result.stdout.as_chunks::<768>();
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
