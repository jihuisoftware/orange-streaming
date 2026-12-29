//! Exercise group edits with the live studio. Inspect every decoded picture
//! on both receiver layouts and the clean MP4, including the cut boundary.
use super::placement::{Frames, decode};
use super::*;
use crate::relay::scenes::PlacementDesk;
use orange_program::scene::{Input, Rect, Scene};
use std::path::Path;

fn check(file: &Path, rate: Rate, origin: u64, cut: u64, portrait: bool, clean: bool) -> Value {
    let Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = decode(file, rate, portrait);
    let expected: Vec<_> = (0..3usize)
        .filter(|&i| !clean || i != 1)
        .map(|i| {
            let (x, y, dx, dy) = if portrait {
                (150, 100 + i * 360, 240, 120)
            } else {
                (200 + i * 300, 440, 100, 120)
            };
            [
                (x * w + 500) / 1000,
                (y * h + 500) / 1000,
                ((x + dx) * w + 500) / 1000,
                ((y + dy) * h + 500) / 1000,
            ]
        })
        .collect();
    let mut worst = 0;
    let mut first = None;
    for (index, image) in rgb.chunks_exact(w * h * 3).enumerate() {
        let early = origin + index as u64 * (rate.samples() as u64) < cut;
        let mut regions = vec![[w, h, 0usize, 0usize]; expected.len()];
        let mut pixels = vec![0usize; expected.len()];
        for (n, &[r, g, b]) in image.as_chunks::<3>().0.iter().enumerate() {
            if early {
                assert!(r > 155 && g < 95 && b < 95, "draft leaked at {index}");
                continue;
            }
            assert!(
                b < 130 && r < 130,
                "unexpected overlay or old frame at {index}"
            );
            if g > 140 {
                let (x, y) = (n % w, n / w);
                let id = expected
                    .iter()
                    .position(|&[l, t, r, b]| x + 1 >= l && x <= r && y + 1 >= t && y <= b)
                    .expect("green outside the new rectangles");
                let rect = &mut regions[id];
                rect[0] = rect[0].min(x);
                rect[1] = rect[1].min(y);
                rect[2] = rect[2].max(x + 1);
                rect[3] = rect[3].max(y + 1);
                pixels[id] += 1;
            }
        }
        if !early {
            first.get_or_insert(index);
            for ((seen, wanted), filled) in regions.into_iter().zip(&expected).zip(pixels) {
                for (a, &b) in seen.into_iter().zip(wanted) {
                    worst = worst.max(a.abs_diff(b));
                }
                assert!(filled >= (wanted[2] - wanted[0] - 2) * (wanted[3] - wanted[1] - 2));
            }
        }
    }
    let first = first.unwrap();
    assert!(first >= 20 && counts[0] - first >= 20 && worst <= 1);
    json!({"portrait":portrait,"clean":clean,"origin_48k":origin,"frames":counts[0],"aac_packets":counts[1],"first_new_frame":first,"max_edge_error":worst,"expected":expected,"max_pts_error_us":gaps})
}

fn arrange_live(rate: Rate) -> Value {
    let (dir, _, mut p) = prepare(&format!("arrange-{}", rate.fps()));
    let mut initial = Scene::new(1, "Red".into());
    initial.add(Input::Solid { rgb: [204, 35, 42] }).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = initial;
    let editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    p.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    p.profile.rate = rate;
    p.open = true;
    p.recording.as_mut().unwrap().clean = true;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut p, &editor);
    let before = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1100
            && s["destinations"]
                .as_array()
                .is_some_and(|a| a.len() == 2 && a.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(before["recording"]["clean"], true);
    let mut deck = Deck::default();
    let mut layout = Scene::new(2, "Three panels".into());
    layout.background = [18, 21, 28];
    for (x, y) in [(100, 150), (250, 400), (700, 600)] {
        layout.add(Input::Solid { rgb: [24, 211, 68] }).unwrap();
        let l = layout.layers.last_mut().unwrap();
        l.landscape.bounds = Rect {
            x,
            y,
            w: 100,
            h: 120,
        };
        l.portrait.bounds = Rect {
            x: y,
            y: x,
            w: 120,
            h: 100,
        };
        l.overlay = x == 250;
    }
    deck.scenes[1] = layout;
    deck.selected = 2;
    let mut desk = PlacementDesk::with_deck(&dir, deck);
    let drag = |desk: &mut PlacementDesk, from: [f32; 2], to: [f32; 2]| {
        let area = desk.area();
        let point = |[x, y]: [f32; 2]| area.min + egui::vec2(area.width() * x, area.height() * y);
        let a = point(from);
        let b = point(to);
        desk.button(a, true);
        desk.draw(vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
        desk.draw(vec![egui::Event::PointerMoved(b)]);
        desk.button(b, false);
        desk.draw(vec![]);
    };
    desk.click("多选排版");
    desk.click("全选可排版图层");
    desk.click("靠上");
    desk.click("水平等距");
    // The centre is within six screen points of the canvas guide. The
    // 120-unit row snaps to y=440 so its centre is exactly 500.
    drag(&mut desk, [0.15, 0.2], [0.25, 0.5]);
    assert!(desk.saves.is_empty() && desk.editor.ready().is_none());
    press(&mut p, &mut desk.editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(420));
    let live = p.active.as_ref().unwrap().state().snapshot;
    assert_eq!(live["scene"]["id"], 1);
    assert_eq!(live["scene"]["pending"], false);
    desk.click("应用排版");
    assert_eq!(desk.saves.len(), 1);
    desk.click(Canvas::Portrait.label());
    desk.click("多选排版");
    desk.click("全选可排版图层");
    desk.click("靠左");
    desk.click("垂直等距");
    drag(&mut desk, [0.27, 0.8], [0.39, 0.94]);
    desk.click("应用排版");
    assert_eq!(desk.saves.len(), 2);
    let saved = desk.saves.last().unwrap();
    for (i, l) in saved.current().layers.iter().enumerate() {
        assert_eq!(
            l.landscape.bounds,
            Rect {
                x: 200 + 300 * i as u16,
                y: 440,
                w: 100,
                h: 120
            }
        );
        assert_eq!(
            l.portrait.bounds,
            Rect {
                x: 150,
                y: 100 + 360 * i as u16,
                w: 240,
                h: 120
            }
        );
        assert_eq!(l.overlay, i == 1);
    }
    let reopened: Deck = serde_json::from_slice(&serde_json::to_vec(saved).unwrap()).unwrap();
    assert_eq!(desk.editor.ready().unwrap(), reopened.current());
    preload::click(&mut p, &mut desk.editor, "预载预览素材");
    let held = preload::ready(p.active.as_ref().unwrap());
    assert_eq!(held["scene"]["id"], 1);
    assert_eq!(held["scene"]["version"], 0);
    press(&mut p, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(p.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(cut["scene"]["version"], 1);
    assert!(cut["scene"]["preload"].is_null());
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(1320));
    let done = p.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            done["destinations"][i]["connection"],
            before["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let movies = movies(&dir);
    assert_eq!(movies.len(), 1);
    let origin = |i: usize| {
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        check(&dir.join("wide.flv"), rate, origin(0), at, false, false),
        check(&dir.join("tall.flv"), rate, origin(1), at, true, false),
        check(&movies[0], rate, 0, at, false, true),
    ];
    json!({"version":env!("CARGO_PKG_VERSION"),"fps":rate.fps(),"saves":desk.saves.len(),"held_before_apply":true,
        "preload_consumed":true,"cut_48k":at,"connections_kept":true,"outputs":outputs})
}

#[test]
#[ignore = "packaged worker, two FFmpeg loopback receivers and clean recording"]
fn arranging_three_layers_stays_in_preview_until_taken() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Arrangement evidence {}", arrange_live(rate));
    }
}
