use orange_avatar::{Asset, FrameRequest, Pack, Session};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

fn frames(asset: Asset, requests: &[FrameRequest]) -> Vec<Vec<u8>> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_orange-avatar-worker"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (width, height) = (256u32, 144u32);
    writeln!(
        input,
        "{}",
        serde_json::to_string(&Session {
            additional: vec![],
            asset,
            width,
            height
        })
        .unwrap()
    )
    .unwrap();
    let mut hello = String::new();
    output.read_line(&mut hello).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&hello).unwrap();
    assert_eq!(reply["format"], "RGBA8", "{hello}");
    let mut frames = vec![];
    for req in requests {
        writeln!(input, "{}", serde_json::to_string(req).unwrap()).unwrap();
        let mut stamp = [0; 8];
        output.read_exact(&mut stamp).unwrap();
        assert_eq!(u64::from_le_bytes(stamp), req.sample_48k);
        let mut rgba = vec![0; (width * height * 4) as usize];
        output.read_exact(&mut rgba).unwrap();
        frames.push(rgba);
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    frames
}

fn cue(sample_48k: u64, mouth: u8) -> FrameRequest {
    FrameRequest {
        sample_48k,
        mouth,
        blink: false,
        greeting: false,
        greeting_ms: 0,
        greeting_strength: None,
    }
}

#[test]
fn both_renderers_follow_the_same_start_and_cancel_sequence() {
    for id in ["orange-duck", "copper-fox"] {
        let images = frames(
            Asset::Builtin { id: id.into() },
            &[cue(0, 0), cue(9600, 85), cue(48000, 0)],
        );
        assert_eq!(
            images[0], images[2],
            "{id}: neutral pose did not recover after cancel"
        );
        let changed = images[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(images[1].as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 10 && changed < 256 * 144 / 3,
            "{id}: {changed} pixels differ"
        );
    }
}

#[test]
#[ignore = "set ORANGE_TEST_RIG to a pack containing an independent skinned and animated GLB"]
fn external_skin_and_animation_are_visible() {
    let path = std::path::PathBuf::from(std::env::var_os("ORANGE_TEST_RIG").unwrap());
    let pack = Pack::from_directory(&path).unwrap();
    let images = frames(
        Asset::Directory {
            path,
            digest: pack.digest(),
        },
        &[cue(0, 0), cue(24000, 0), cue(24000, 80)],
    );
    let diff = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(x, y)| x != y).count();
    assert!(
        diff(&images[0], &images[1]) > 100,
        "idle clip did not animate"
    );
    assert!(
        diff(&images[1], &images[2]) > 100,
        "semantic control did not move the skinned mesh"
    );
}
