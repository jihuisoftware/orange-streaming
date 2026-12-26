use super::*;
use orange_program::team::Calendar;
use std::path::PathBuf;

fn draw(
    ctx: &egui::Context,
    panel: &mut Panel,
    calendar: &Calendar,
    id: i64,
    base: &str,
    token: &str,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let show = calendar.shows.iter().find(|s| s.id == id).unwrap();
    let route = calendar.routes.iter().find(|r| r.id == show.route).unwrap();
    ctx.run(
        egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200., 900.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if show.state == "sending" {
                    panel.show(ui, show, &route.canvases, base, token);
                }
            });
        },
    )
}
fn click(frame: &mut impl FnMut(Vec<egui::Event>) -> egui::FullOutput, label: &str) {
    frame(vec![]);
    let point = frame(vec![])
        .shapes
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(t) = &item.shape
                && t.galley.job.text == label
            {
                let rect = t.visual_bounding_rect().intersect(item.clip_rect);
                return rect.is_positive().then_some(rect.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing visible button {label}"));
    let button = |pressed| egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![egui::Event::PointerMoved(point), button(true)]);
    frame(vec![button(false)]);
}
#[test]
#[ignore = "run against the two-generation scheduled playout and real loopback receivers"]
fn native_viewer_tracks_remote_programme_through_takeover() {
    let base = std::env::var("ORANGE_TEST_TEAM_BASE").unwrap();
    let token = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
    let dir = PathBuf::from(std::env::var_os("ORANGE_TEST_PREVIEW_DIR").unwrap());
    let id = std::env::var("ORANGE_TEST_PREVIEW_SHOW")
        .unwrap()
        .parse()
        .unwrap();
    let room = std::env::var("ORANGE_TEST_PREVIEW_ROOM")
        .unwrap()
        .parse()
        .unwrap();
    let url = endpoint(&base).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let refresh = || {
        let Reply::Calendar(c) = rt
            .block_on(crate::team::call(
                url.clone(),
                token.clone(),
                Action::Calendar { room },
            ))
            .unwrap()
        else {
            panic!("calendar missing")
        };
        c
    };
    let mut calendar = refresh();
    let ctx = egui::Context::default();
    let mut p = Panel::default();
    for (label, size) in [
        ("查看节目预览", [320, 180]),
        (Canvas::Portrait.label(), [180, 320]),
    ] {
        click(
            &mut |events| draw(&ctx, &mut p, &calendar, id, &base, &token, events),
            label,
        );
        let until = Instant::now() + Duration::from_secs(12);
        while p
            .picture
            .as_ref()
            .is_none_or(|pic| pic.texture.size() != size)
        {
            let _ = draw(&ctx, &mut p, &calendar, id, &base, &token, vec![]);
            assert!(Instant::now() < until, "{}: {}", label, p.status);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    std::fs::write(dir.join("desktop-preview-ready"), b"ready").unwrap();
    let end = Instant::now() + Duration::from_secs(75);
    let mut next = Instant::now();
    let mut lost = None;
    let mut cleared = None;
    let sample = loop {
        if lost.is_none() && dir.join("desktop-preview-fault").exists() {
            lost = Some(Instant::now());
        }
        if Instant::now() >= next {
            calendar = refresh();
            p.reconcile(&calendar.shows);
            next = Instant::now() + Duration::from_millis(700);
        }
        let _ = draw(&ctx, &mut p, &calendar, id, &base, &token, vec![]);
        if let Some(start) = lost
            && p.picture.is_none()
            && cleared.is_none()
        {
            cleared = Some(start.elapsed());
        }
        if p.selected.is_some_and(|t| t.generation == 2)
            && let Some(pic) = &p.picture
        {
            assert_eq!(pic.texture.size(), [180, 320]);
            break pic.sample;
        }
        assert!(Instant::now() < end, "{}", p.status);
        std::thread::sleep(Duration::from_millis(60));
    };
    let delay = cleared.expect("old image never cleared");
    assert!(
        delay < Duration::from_millis(4050),
        "old image visible for {delay:?}"
    );
    click(
        &mut |events| draw(&ctx, &mut p, &calendar, id, &base, &token, events),
        "关闭节目预览",
    );
    assert!(p.picture.is_none() && p.worker.is_none() && p.selected.is_none());
    let output = dir.join("viewer-quality.csv");
    rt.block_on(crate::team::quality::download(&base, &token, id, &output))
        .unwrap();
    let bytes = std::fs::read(&output).unwrap();
    assert!(bytes.starts_with(b"\xef\xbb\xbfroom,schedule,generation,"));
    assert!(
        rt.block_on(crate::team::quality::download(&base, &token, id, &output))
            .is_err()
    );
    assert_eq!(bytes, std::fs::read(&output).unwrap());
    std::fs::write(dir.join("desktop-preview.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "role":"viewer","show":id,"primary_sizes":[[320,180],[180,320]],"loss_to_clear_ms":delay.as_millis(),
        "standby_generation":2,"standby_size":[180,320],"standby_sample_48k":sample,"closed":true
    })).unwrap()).unwrap();
}
