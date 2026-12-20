use orange_avatar::{Asset, Pose, layer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[test]
fn transparent_worker_preserves_edges_poses_and_opaque_cache_for_all_formats() {
    for id in ["orange-duck", "studio-fox", "seed-san"] {
        let asset = Asset::Builtin { id: id.into() };
        let character = asset.read().unwrap().load().unwrap();
        let normal = character.render(Pose::default(), 256, 256).unwrap();
        let neutral = character.render_layer(Pose::default(), 256, 256).unwrap();
        let open = character
            .render_layer(
                Pose {
                    mouth: 100,
                    ..Default::default()
                },
                256,
                256,
            )
            .unwrap();
        assert!(normal.pixels().all(|p| p[3] == 255), "{id}");
        assert!(
            neutral.pixels().filter(|p| p[3] == 0).count() > 3000,
            "{id}"
        );
        assert!(
            neutral.pixels().filter(|p| p[3] > 200).count() > 600,
            "{id}"
        );
        assert!(neutral != open, "{id}: no mouth motion");
        assert!(normal == character.render(Pose::default(), 256, 256).unwrap());
        assert!(neutral == character.render_layer(Pose::default(), 256, 256).unwrap());
        let feed = layer::Feed::launch(
            env!("CARGO_BIN_EXE_orange-avatar-worker").into(),
            asset,
            256,
        )
        .unwrap();
        feed.wait_ready(Duration::from_secs(12)).unwrap();
        let first = feed.latest().unwrap();
        assert!(first.image == neutral, "{id}");
        assert_eq!(
            first.credit.as_ref().map(|c| c.text()),
            character.required_credit()
        );
        if let Some(label) = first.credit {
            let mut bg = vec![126u8; 320 * 180 * 4];
            label.paint_rgba(320, 180, &mut bg).unwrap();
            assert!(bg.iter().any(|&b| b != 126));
        }
        let mut pose = layer::pose(1920, 100);
        pose.greeting = false;
        feed.request(pose);
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            if let Ok(f) = feed.latest()
                && f.sample == 1920
            {
                assert_eq!(f.mouth, 100);
                assert!(Arc::ptr_eq(&f.for_mouth(0), &first.image));
                assert!(
                    f.image
                        == character
                            .render_layer(pose.pose().unwrap(), 256, 256)
                            .unwrap()
                );
                break;
            }
            assert!(Instant::now() < deadline, "{id}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
