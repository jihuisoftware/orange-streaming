//! Verify the editable mug and the temporary lower card independently on
//! every recorded and received layout. The sample has no audio source.
use super::*;

pub(super) fn pixels(file: &Path, portrait: bool, origin: u64, applied: &[u64]) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let raw =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(file)
            .args([
                "-an",
                "-vf",
                &format!("scale={w}:{h}:flags=area"),
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
    assert!(raw.status.success());
    let frames = raw.stdout.chunks_exact(w * h * 3).collect::<Vec<_>>();
    let mut checks = Vec::new();
    for (at, background) in applied
        .iter()
        .zip([[254, 248, 232], [20, 56, 65], [218, 242, 228]])
    {
        let i = ((at - origin) / 1920) as usize;
        let picture = |f: usize| frames[f].as_chunks::<3>().0;
        let before = picture(i + 15);
        let visible = picture(i + 50);
        let after = picture(i + 180);
        let error = |a: [u8; 3], b: [u8; 3]| (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
        let body = if portrait {
            (w * 45 / 100, h * 55 / 100)
        } else {
            (w * 69 / 100, h * 47 / 100)
        };
        for image in [before, visible, after] {
            assert!(error(image[3 * w + 3], background) < 14);
            assert!(error(image[body.1 * w + body.0], [83, 175, 173]) < 15);
        }
        let change = |other: &[[u8; 3]]| {
            (h * 70 / 100 * w..h * 95 / 100 * w)
                .filter(|&n| error(before[n], other[n]) > 18)
                .count()
        };
        let (during, restored) = (change(visible), change(after));
        assert!(
            during > 140 && restored * 5 < during,
            "card {i} visible {during} remaining {restored}"
        );
        checks.push([during, restored]);
    }
    assert_eq!(checks.len(), 3);
    json!({"frames":frames.len(),"origin_48k":origin,"portrait":portrait,"card_pixels_during_and_after":checks})
}
