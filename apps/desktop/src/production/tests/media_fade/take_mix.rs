//! Measure the first displayed frame at each linked recall, independently
//! of the encoder, mixer status, history and controller.
use super::*;

pub(super) fn switch(
    p: &mut Panel,
    desk: &mut PlacementDesk,
    ctx: &egui::Context,
    name: &str,
    slot: &str,
    smooth: bool,
) {
    desk.click(name);
    ready(desk);
    p.transition.set(Default::default());
    let click = |p: &mut Panel, e: &mut Editor, label: &str| {
        preload::click_in(ctx, p, e, label, &["studio-check"])
    };
    click(p, &mut desk.editor, "预载预览素材");
    let before = preload::ready(active(p));
    let open = format!("切场并调用混音 {slot}…");
    click(p, &mut desk.editor, &open);
    assert!(p.mix_take.reviewing());
    press(p, &mut desk.editor, egui::Key::F9, true);
    assert!(p.mix_take.reviewing());
    click(p, &mut desk.editor, "取消联动");
    assert!(!p.mix_take.reviewing());
    let after = preload::ready(active(p));
    assert_eq!(after["scene"]["version"], before["scene"]["version"]);
    assert_eq!(after["mix"]["version"], before["mix"]["version"]);
    click(p, &mut desk.editor, &open);
    if smooth {
        click(p, &mut desk.editor, "渐变 1000 ms");
    }
    click(p, &mut desk.editor, &format!("确认切场并调用 {slot}"));
    wait(active(p), |s| {
        assert_ne!(s["scene"]["take_failed"], true);
        s["scene"]["name"] == name && s["scene"]["pending"] == false
    });
}

pub(super) fn check_frames(file: &Path, rate: Rate, origin: u64, marks: [u64; 3]) -> Value {
    let data =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args([
                "-an",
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
    assert!(data.status.success());
    let (frames, tail) = data.stdout.as_chunks::<768>();
    assert!(tail.is_empty());
    let step = rate.samples() as u64;
    let origin = (origin + step / 2) / step * step;
    let mut counts = [0usize; 3];
    for (i, frame) in frames.iter().enumerate() {
        let t = origin + i as u64 * step;
        let stage = marks[1..].partition_point(|&at| at <= t);
        let [r, g, _] = frame.as_chunks::<3>().0[136];
        assert!(
            if stage == 1 {
                g > 135 && r < 75
            } else {
                r > 135 && g < 75
            },
            "frame {i}, sample {t}, phase {stage}, r {r} g {g}"
        );
        counts[stage] += 1;
    }
    assert!(counts.iter().all(|n| *n >= 10));
    assert_eq!(origin + counts[0] as u64 * step, marks[1]);
    assert_eq!(marks[1] + counts[1] as u64 * step, marks[2]);
    json!({"frames":frames.len(),"phases":counts,"origin_48k":origin})
}

#[test]
#[ignore = "packaged worker, local RTMP receivers, FFmpeg and software monitor"]
fn linked_take_recalls_mix_at_first_picture_on_both_streams_and_recording() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        println!(
            "Linked take evidence {}",
            memory::trial(rate, memory::Mode::Manual)
        );
    }
}
