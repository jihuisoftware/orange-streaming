use super::*;
pub(crate) fn load_sample(p: &mut Panel, dir: &Path) {
    p.clip = Some(sample(dir));
}
use crate::production::tests::path;

fn sample(root: &std::path::Path) -> Clip {
    let name = root.join("private-fixture.wav");
    let bytes = std::process::Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=770:sample_rate=24000:duration=1.6",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            "-n",
        ])
        .arg(&name)
        .output()
        .unwrap();
    assert!(bytes.status.success());
    let clip = Clip::read(&name).unwrap();
    std::fs::remove_file(&name).unwrap();
    assert_eq!(clip.samples, 76800);
    clip
}

pub(crate) fn press(panel: &mut Panel, state: Status, session: &str, label: &str) -> Option<Edit> {
    let ctx = egui::Context::default();
    let mut selected = None;
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 1200.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(edit) =
                        panel.show(ui, Some(session), Some(state), Some((0, 0)), true)
                    {
                        selected = Some(edit);
                    }
                });
            },
        )
    };
    draw(vec![]);
    let out = draw(vec![]);
    let pos = out
        .shapes
        .iter()
        .find_map(|shape| {
            if let egui::Shape::Text(t) = &shape.shape
                && t.galley.job.text == label
            {
                return Some(t.visual_bounding_rect().center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    draw(vec![egui::Event::PointerMoved(pos), button(true)]);
    draw(vec![button(false)]);
    selected
}

#[test]
fn operator_approval_is_required_and_never_transfers_to_another_session() {
    let mut p = Panel::default();
    let s = Status::default();
    press(&mut p, s, "a", "备用录音");
    p.clip = Some(Clip {
        name: "fixture".into(),
        data: "private".into(),
        samples: 24000,
        peak: 4400,
        envelope: vec![100; 15],
    });
    assert!(press(&mut p, s, "a", "确认预载录音").is_none());
    press(&mut p, s, "a", "我已试听并确认这段录音可以公开播出");
    assert!(p.approved);
    press(&mut p, s, "b", "备用录音");
    assert!(!p.approved && !p.automatic && p.clip.is_none());
}
