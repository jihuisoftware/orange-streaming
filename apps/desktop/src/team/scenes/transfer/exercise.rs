//! Only reached from the explicit disposable two-team PostgreSQL test.
use super::super::{Done, ImageStore, Path, fetch, inspect, publish};
use super::{Arc, Duration, Progress};
use orange_program::{
    scene::{Input, Scene, media::Clip},
    team::SCENE_PART,
};
use std::io::Write;

async fn hold(progress: &Progress) -> u64 {
    tokio::time::timeout(Duration::from_secs(40), async {
        while progress.view.lock().unwrap().done < SCENE_PART as u64 {
            tokio::task::yield_now().await;
        }
        progress.paused.send_replace(true);
        while !progress.view.lock().unwrap().held {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let view = *progress.view.lock().unwrap();
        assert!(view.done >= SCENE_PART as u64 && view.done < view.total);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(progress.view.lock().unwrap().done, view.done);
        progress.paused.send_replace(false);
        view.done
    })
    .await
    .expect("no acknowledged pause")
}

pub(in crate::team::scenes) async fn verify_pause(
    base: &str,
    operator: &str,
    viewer: &str,
    dir: &Path,
) {
    let path = dir.join("test-tone.wav");
    let mut wav = std::fs::File::create(&path).unwrap();
    let n = 96_000u32 * 150;
    wav.write_all(b"RIFF").unwrap();
    wav.write_all(&(n + 36).to_le_bytes()).unwrap();
    wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
    wav.write_all(&48000u32.to_le_bytes()).unwrap();
    wav.write_all(&96000u32.to_le_bytes()).unwrap();
    wav.write_all(b"\x02\0\x10\0data").unwrap();
    wav.write_all(&n.to_le_bytes()).unwrap();
    wav.set_len(u64::from(n) + 44).unwrap();
    drop(wav);
    let store = ImageStore::new(dir);
    let mut scene = Scene::new(5, "Local transfer test".into());
    scene
        .add(Input::Media {
            clip: Clip::new(store.import_clip(&path).unwrap()),
        })
        .unwrap();
    let source = dir.join("large.orange-scene");
    store.export_scene(&scene, &source).unwrap();
    let package = inspect(&source).unwrap();
    let meta = package.meta.clone();
    let up = Arc::<Progress>::default();
    let (sent, at_up) = tokio::join!(
        publish(base.into(), operator.into(), package, up.clone()),
        hold(&up)
    );
    let Done::Published(actual) = sent.unwrap() else {
        panic!()
    };
    assert_eq!(actual, meta);
    assert_eq!(up.view.lock().unwrap().restarts, 0);
    let down = Arc::<Progress>::default();
    let out = dir.join("copy.orange-scene");
    let (saved, at_down) = tokio::join!(
        fetch(
            base.into(),
            viewer.into(),
            meta.clone(),
            out.clone(),
            down.clone()
        ),
        hold(&down)
    );
    let Done::Downloaded(file) = saved.unwrap() else {
        panic!()
    };
    assert_eq!(file, out);
    assert_eq!(down.view.lock().unwrap().restarts, 0);
    assert_eq!(inspect(&file).unwrap().meta, meta);
    println!(
        "SCENE_RESUME_DESKTOP {}",
        serde_json::json!({"bytes":meta.bytes,
        "upload_paused_at":at_up,"download_paused_at":at_down,"same_digest":true,
        "upload_restarts":0,"download_restarts":0,"paused_ms_each":100})
    );
}
