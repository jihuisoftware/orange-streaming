use super::*;
use orange_program::video::Resolution;
use std::time::Instant;

fn request() -> Still {
    Still {
        canvas: Canvas::Portrait,
        standby: 3,
        cover: Some(11),
    }
}

#[test]
fn header_and_body_are_bounded_and_tied_to_the_requested_picture() {
    let header = StillHeader {
        session_id: "test".into(),
        request: request(),
        resolution: Resolution::P540,
        sample_48k: 96000,
    };
    let mut data = serde_json::to_vec(&header).unwrap();
    data.push(b'\n');
    data.extend_from_slice(&[1, 2, 3, 0]);
    assert!(receive(data.as_slice(), "test", request()).is_err());
    data.resize(data.len() + 540 * 960 * 4 - 4, 0);
    let pic = receive(data.as_slice(), "test", request()).unwrap();
    assert_eq!(pic.pixels.dimensions(), (540, 960));
    assert_eq!(pic.pixels.get_pixel(0, 0).0, [1, 2, 3, 255]);
    assert_eq!(pic.at, 96000);
    for bad in [
        Still {
            canvas: Canvas::Landscape,
            ..request()
        },
        Still {
            standby: 4,
            ..request()
        },
        Still {
            cover: None,
            ..request()
        },
    ] {
        assert!(receive(data.as_slice(), "test", bad).is_err());
    }
    assert!(receive(data.as_slice(), "other", request()).is_err());
    assert!(receive(&[0; 4100][..], "test", request()).is_err());
}

#[test]
fn cover_canvas_and_session_changes_hide_the_review_before_paint() {
    let ctx = egui::Context::default();
    for n in 0..6 {
        let mut panel = Panel {
            review: Some(Review {
                request: request(),
                session: "test".into(),
                pending: None,
                picture: Some(Picture {
                    at: 96000,
                    pixels: Arc::new(RgbaImage::new(16, 16)),
                }),
                texture: None,
                writing: None,
                note: None,
            }),
        };
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.show(
                    ui,
                    if n == 1 { "new" } else { "test" },
                    if n == 2 {
                        &[Canvas::Landscape]
                    } else {
                        &[Canvas::Portrait]
                    },
                    if n == 3 { None } else { Some(3) },
                    &json!({"capture_cover":{"pending":n==4,"revision":if n==5 {12}else{11}}}),
                    || panic!("review never starts a new request"),
                );
            });
        });
        assert_eq!(panel.review.is_some(), n == 0);
    }
}

impl Panel {
    pub(crate) fn denied_for_test(endpoint: Endpoint, session: &str, key: Still) {
        assert!(matches!(capture(endpoint, session, key), Err(CHANGED)));
    }

    pub(crate) fn save_test(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
    ) -> (u64, RgbaImage) {
        let r = self.review.as_mut().expect("capture was not requested");
        let deadline = Instant::now() + Duration::from_secs(10);
        while r.pending.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(12));
            r.poll();
        }
        assert!(r.note.is_none(), "{:?}", r.note);
        r.save(ctx, path.to_owned());
        while r.writing.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(12));
            r.poll();
        }
        assert_eq!(r.note, Some(Ok(())));
        let pic = r.picture.as_ref().unwrap();
        let decoded = image::open(path).unwrap().to_rgba8();
        assert!(decoded == *pic.pixels);
        assert!(png::save(&RgbaImage::new(1, 1), path, || Ok(())).is_err());
        assert!(image::open(path).unwrap().to_rgba8() == decoded);
        (pic.at, decoded)
    }
}
