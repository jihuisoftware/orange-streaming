use super::*;
use orange_program::scene::capture::Kind;

fn scene() -> Scene {
    let mut s = Scene::new(1, "test".into());
    s.add(Input::Capture {
        source: Kind::Window,
        target: None,
        standby_on_loss: false,
        stretch: true,
    })
    .unwrap();
    s
}
fn selected() -> Target {
    Target::Window {
        handle: 101,
        process: 200,
        thread: 300,
        class: "mock-private-class".into(),
    }
}
#[test]
fn local_grant_requires_every_visible_layer_and_the_exact_frozen_scene() {
    let digest = "a".repeat(64);
    let mut s = scene();
    let g = Local::select(&digest, &s, |_, _| Ok(selected())).unwrap();
    assert!(g.apply(&"b".repeat(64), &mut s).is_err());
    assert!(s.bindings().is_empty());
    let inputs = g.apply(&digest, &mut s).unwrap();
    assert_eq!(inputs.len(), 1);
    assert!(s.guards_capture());
    let saved = serde_json::to_string(&s).unwrap();
    assert!(!saved.contains("mock-private-class") && !saved.contains("handle"));
    let restored: Scene = serde_json::from_str(&saved).unwrap();
    assert!(restored.bindings().is_empty());
    s.add(Input::Capture {
        source: Kind::Camera,
        target: None,
        standby_on_loss: true,
        stretch: false,
    })
    .unwrap();
    assert!(g.apply(&digest, &mut s).is_err());
    assert!(Local::select(&digest, &s, |_, _| Ok(selected())).is_err());
    assert!(Local::select(&digest, &s, |_, _| Err("cancel".into())).is_err());
    assert!(
        Local::select(
            &digest,
            &Scene::new(2, "no devices".into()),
            |_, _| unreachable!()
        )
        .is_err()
    );
    assert_eq!(safe_label("\u{1b}abc\r\n\u{202e}test"), "abctest");
}

#[cfg(windows)]
mod window {
    use super::Target;
    use std::{sync::mpsc, time::Duration};
    include!("../../../../../tools/test-support/capture-window.rs");
    pub(super) fn spawn() -> Target {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let window = TestWindow::open();
            tx.send(window.target()).unwrap();
            for line in std::io::stdin().lines() {
                match line.unwrap().as_str() {
                    "hide" => window.change(2),
                    "show" => window.change(3),
                    "close" => break,
                    _ => panic!("unexpected fixture operation"),
                }
            }
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "only spawned by the isolated PostgreSQL/RTMP test; owns one test window"]
async fn fixture_worker() {
    use super::super::{run_profile, source};
    let digest = std::env::var("ORANGE_TEST_NODE_SCENE").unwrap();
    let file = std::env::var("ORANGE_TEST_NODE_PROFILE").unwrap();
    let pool = crate::store::open(&std::env::var("ORANGE_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut out = Output::load(&file).unwrap();
    assert!(
        out.profile
            .destinations
            .iter()
            .all(|v| v.server.starts_with("rtmp://127.0.0.1:"))
    );
    (out.scene_protocol, out.short_lease) = source::protocol().await;
    assert!(out.short_lease);
    assert_eq!(out.scene_protocol, 2);
    let pack = crate::scenes::install(
        &pool,
        out.profile.team,
        &digest,
        std::sync::Arc::new(tempfile::tempdir().unwrap()),
    )
    .await
    .unwrap();
    let target = window::spawn();
    out.local = Some(
        Local::select(&digest, &pack.scene, |_, kind| {
            assert_eq!(kind, Kind::Window);
            Ok(target.clone())
        })
        .unwrap(),
    );
    drop(pack);
    run_profile(&pool, out).await.unwrap();
}
