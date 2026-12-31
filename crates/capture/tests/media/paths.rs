//! Exercise real Windows paths at both the scene and codec boundaries.
use super::*;
use orange_capture::player::video_poster;
use std::{
    os::windows::ffi::OsStrExt,
    path::{Component, Path, Prefix},
};

fn scratch() -> tempfile::TempDir {
    let dir = orange_program::local_media::scratch().unwrap();
    if let Some(expected) = std::env::var_os("ORANGE_TEST_MEDIA_SCRATCH") {
        assert_eq!(
            dir.path().canonicalize().unwrap().parent(),
            Some(Path::new(&expected))
        );
    }
    dir
}

fn nested(root: &Path) -> PathBuf {
    let mut path = root.join("宠物街 #1 %23");
    while path.as_os_str().encode_wide().count() < 300 {
        path.push("a long local folder");
    }
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn deep_temp_environment_stages_in_the_requested_directory() {
    // Changing TMP on the current process would race the other media tests.
    let root = scratch();
    let target = nested(root.path());
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .env("TMP", &target)
        .env("TEMP", &target)
        .env("ORANGE_TEST_MEDIA_SCRATCH", target.canonicalize().unwrap())
        .args([
            "--exact",
            "paths::deep_scene_package_round_trip_preserves_images_and_does_not_replace_a_file",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed")
    );
    assert_eq!(target.read_dir().unwrap().count(), 0);
}

#[test]
fn scene_media_prepares_after_import_under_a_deep_profile() {
    let dir = scratch();
    let profile = nested(dir.path());
    let store = ImageStore::new(&profile);
    for name in ["pulses.mp4", "stereo.mp3", "stereo.m4a"] {
        let (mut players, library_file) = load(&store, name);
        let mut frames = Frames::default();
        let mut peak = 0;
        for tick in 0..35 {
            let pcm = pull(&mut players, tick, &mut frames);
            peak = peak.max(pcm.iter().map(|n| n.unsigned_abs()).max().unwrap());
        }
        assert!(peak > 900);
        assert_eq!(frames.contains_key(&1), name.ends_with(".mp4"));
        players.control(1, Transport::Restart);
        pull(&mut players, 35, &mut frames);
        assert_eq!(players.statuses()[0].position, 0);
        let key = store.import_clip(&source(name)).unwrap();
        let path = store.media_path(&key).unwrap();
        assert!(path.as_os_str().encode_wide().count() > 300);
        assert_eq!(fs::read(&path).unwrap(), fs::read(source(name)).unwrap());
        retire(players, &library_file);
        eprintln!("Deep media {name} peak {peak}");
    }
}

#[test]
fn deep_wav_source_preserves_samples_after_seeking() {
    let root = scratch();
    let dir = nested(root.path());
    let store = ImageStore::new(&dir);
    let path = dir.join("音效 01.wav");
    // One second of low-level PCM with a known change at the half second.
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(96036u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(48000u32.to_le_bytes());
    bytes.extend(96000u32.to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend(96000u32.to_le_bytes());
    for i in 0..48000 {
        bytes.extend(if i < 24000 { 1000i16 } else { -1000i16 }.to_le_bytes());
    }
    fs::write(&path, bytes).unwrap();
    let clip = Clip::new(store.import_clip(&path).unwrap());
    let mut scene = Scene::new(1, "WAV".into());
    scene.add(Input::Media { clip: clip.clone() }).unwrap();
    let mut players = Players::default();
    players.sync(&store, &scene).unwrap();
    players.prepare(Duration::from_secs(12)).unwrap();
    let mut frames = Frames::default();
    assert_eq!(pull(&mut players, 0, &mut frames), [1000; SAMPLES]);
    players.seek_preview(1, &clip, 36000).unwrap();
    assert_eq!(pull(&mut players, 1, &mut frames), [0; SAMPLES]);
    players.control(1, Transport::Play);
    assert_eq!(pull(&mut players, 2, &mut frames), [-1000; SAMPLES]);
    assert!(frames.is_empty());
    retire(players, &store.media_path(&clip.file).unwrap());
}

#[test]
fn native_decoder_opens_an_existing_long_local_file() {
    let root = scratch();
    let short = ImageStore::new(root.path());
    let file = short.import_clip(&source("pulses.mp4")).unwrap();
    let dir = nested(root.path());
    let store = ImageStore::new(&dir);
    let path = store.media_path(&file).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::copy(source("pulses.mp4"), &path).unwrap();
    let actual = video_poster(&store, &file).unwrap();
    let expected = video_poster(&short, &file).unwrap();
    assert!(actual == expected);
    let canonical = dir.canonicalize().unwrap();
    assert!(
        matches!(canonical.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::VerbatimDisk(_)|Prefix::VerbatimUNC(..)))
    );
    assert!(video_poster(&ImageStore::new(&canonical), &file).unwrap() == expected);
}

#[test]
fn deep_scene_package_round_trip_preserves_images_and_does_not_replace_a_file() {
    let root = scratch();
    let dir = nested(root.path());
    let store = ImageStore::new(&dir);
    let image = root.path().join("icon.png");
    image::RgbaImage::from_pixel(32, 24, image::Rgba([90, 60, 20, 255]))
        .save(&image)
        .unwrap();
    let digest = store.import_file(&image).unwrap();
    let key = store.import_clip(&source("pulses.mp4")).unwrap();
    let mut scene = Scene::new(1, "Nested scene".into());
    scene
        .add(Input::Image {
            digest: digest.clone(),
            stretch: true,
        })
        .unwrap();
    let subtitle = dir.join("clip.srt");
    fs::write(&subtitle, "1\n00:00:00,100 --> 00:00:00,900\nSubtitle\n").unwrap();
    let captions = store.import_subtitles(&subtitle).unwrap();
    let mut clip = Clip::new(key.clone());
    clip.subtitles = Some(Box::new(orange_program::scene::subtitles::Subtitles::new(
        captions.clone(),
    )));
    scene.add(Input::Media { clip }).unwrap();
    let layout = dir.join("导出布局.orange-layout");
    let blueprint =
        orange_program::scene::blueprint::Blueprint::from_scenes(std::slice::from_ref(&scene))
            .unwrap();
    blueprint.save(&layout).unwrap();
    assert!(blueprint.save(&layout).is_err());
    assert!(orange_program::scene::blueprint::Blueprint::open(&layout).is_ok());
    let pack = dir.join("镜头 #3.orange-scene");
    store.export_scene(&scene, &pack).unwrap();
    let bytes = fs::read(&pack).unwrap();
    assert!(store.export_scene(&scene, &pack).is_err());
    assert_eq!(fs::read(&pack).unwrap(), bytes);
    let other = ImageStore::new(&dir.join("second"));
    let loaded = other.import_scene(&pack).unwrap();
    let pictures = other.load(&loaded).unwrap();
    assert_eq!(pictures.subtitle_count(&captions.digest), Some(1));
    assert_eq!(other.stage_existing(&digest).unwrap().size(), (32, 24));
    assert!(video_poster(&other, &key).is_ok());
    assert!(
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .all(|f| !f.file_name().to_string_lossy().starts_with(".tmp"))
    );
}
