use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};

// Only for the file publication tests. The native trial uses actual video.
fn fixture() -> (tempfile::TempDir, PathBuf, Revision) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive.mp4");
    let mut file = [0u8; 96];
    file[0..4].copy_from_slice(&32u32.to_be_bytes());
    file[4..12].copy_from_slice(b"ftypiso6");
    file[36..40].copy_from_slice(b"moov");
    file[76..80].copy_from_slice(b"mfra");
    file[84..88].copy_from_slice(b"mfro");
    file[92..96].copy_from_slice(&24u32.to_be_bytes());
    fs::write(&path, file).unwrap();
    let revision = Revision::read(&path).unwrap();
    (dir, path, revision)
}

#[test]
fn recording_still_keeps_pixels_and_rejects_overwrite_or_source_change() {
    let (dir, source, revision) = fixture();
    let picture = RgbaImage::from_fn(18, 32, |x, y| image::Rgba([x as u8, y as u8, 117, 255]));
    let dest = dir.path().join("竖屏.PNG");
    let before = fs::read(&source).unwrap();
    for target in [
        PathBuf::from("relative.png"),
        dir.path().join("file.jpg"),
        source.clone(),
        dir.path().join("file:alt.png"),
    ] {
        assert!(save(&source, revision, &picture, &target).is_err());
    }
    save(&source, revision, &picture, &dest).unwrap();
    assert!(save(&source, revision, &RgbaImage::new(2, 2), &dest).is_err());
    assert_eq!(image::open(&dest).unwrap().into_rgba8(), picture);
    assert_eq!(fs::read(&source).unwrap(), before);
    let mut longer = before;
    longer.splice(48..48, [0, 0, 0, 0]);
    fs::write(&source, longer).unwrap();
    let other = dir.path().join("second.png");
    assert_eq!(save(&source, revision, &picture, &other), Err(CHANGED));
    assert!(!other.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn recording_still_stops_before_decoding_invalid_or_cancelled_requests() {
    let (dir, source, _) = fixture();
    let mut w = super::super::tests::clip();
    assert!(
        w.native_still(&source, w.frames.len(), false, || true)
            .is_err()
    );
    assert!(w.native_still(&source, 0, false, || false).is_err());
    assert_eq!(
        w.native_still(&source, 0, false, || true).unwrap_err(),
        "录像已变化，请重新选择画面"
    );
    w.frames[0].0 = w.end;
    assert!(w.native_still(&source, 0, false, || true).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

pub(in crate::history::review::alignment) fn export(
    panel: &mut Panel,
    ctx: &egui::Context,
    dest: &Path,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    let wait = || {
        assert!(Instant::now() < deadline, "still export did not finish");
        std::thread::sleep(Duration::from_millis(10));
    };
    loop {
        panel.refresh();
        match &panel.state {
            State::Loading(_) => wait(),
            State::Failed(reason) => panic!("{reason}"),
            State::Ready(_) => break,
        }
    }
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| assert!(!panel.show(ui)));
    });
    assert!(panel.texture.is_some() && !dest.exists());
    panel.write(ctx, dest.to_owned());
    panel.write(ctx, dest.with_extension("extra.png"));
    while panel.saving.is_some() {
        wait();
        panel.refresh();
    }
    assert_eq!(panel.note, Some(Ok(())));
    assert!(!dest.with_extension("extra.png").exists());
    let State::Ready(image) = &panel.state else {
        panic!("lost selection")
    };
    assert_eq!(image::open(dest).unwrap().into_rgba8(), **image);
    json!({"at_48k":panel.at,"width":image.width(),"height":image.height(),
        "pixel_round_trip":true,"bytes":fs::metadata(dest).unwrap().len()})
}
