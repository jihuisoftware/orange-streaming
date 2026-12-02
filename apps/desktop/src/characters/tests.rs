use super::*;
use crate::speech::{Progress, Speech};

#[test]
fn operator_checks_real_poses_before_publishing_vrm() {
    let sample =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/seed-san/Seed-san.vrm");
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("published");
    let checked = Checked::read(&sample, orange_avatar::Framing::UpperBody).unwrap();
    assert!(!library.exists());
    assert_eq!(checked.frames.len(), 3);
    assert_ne!(checked.frames[0].pixels, checked.frames[1].pixels);
    assert_ne!(checked.frames[0].pixels, checked.frames[2].pixels);
    let upper = checked.publish(&library).unwrap();
    let full = Checked::read(&sample, orange_avatar::Framing::Full)
        .unwrap()
        .publish(&library)
        .unwrap();
    assert_eq!(upper.id, full.id);
    assert_ne!(upper.version, full.version);
    for version in [upper, full] {
        assert_eq!(
            Pack::from_directory(&library.join(&version.digest))
                .unwrap()
                .digest(),
            version.digest
        );
    }
}

#[test]
#[ignore = "requires Windows Mandarin voice, audio device, and ORANGE_TEST_AVATAR_WORKER"]
fn one_mandarin_utterance_drives_both_native_previews() {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_AVATAR_WORKER").unwrap());
    let voice = Speech::with_monitor_muted(true);
    voice.speak("欢迎来到动物主播工作室。").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut peak = (0, 0);
    let mut end = 0;
    'audio: loop {
        for event in voice.updates() {
            match event {
                Progress::Playing { mouth, sample_48k } => {
                    end = end.max(sample_48k);
                    if mouth > peak.1 {
                        peak = (sample_48k, mouth);
                    }
                }
                Progress::Finished => break 'audio,
                Progress::Failed(e) => panic!("{e}"),
            }
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(end > peak.0 && peak.1 > 10);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        for id in ["orange-duck", "copper-fox", "seed-san"] {
            let mut worker = Worker::open(&exe, &Asset::Builtin { id: id.to_owned() })
                .await
                .unwrap();
            let cue = |sample_48k, mouth| FrameRequest {
                sample_48k,
                mouth,
                blink: false,
                greeting: false,
                greeting_ms: 0,
            };
            let neutral = worker.frame(cue(0, 0)).await.unwrap().image;
            let voiced = worker.frame(cue(peak.0, peak.1)).await.unwrap().image;
            let finished = worker.frame(cue(end, 0)).await.unwrap().image;
            assert_ne!(neutral.pixels, voiced.pixels);
            assert_eq!(neutral.pixels, finished.pixels);
            eprintln!(
                "{id}: mouth {} at sample {}, neutral at {}",
                peak.1, peak.0, end
            );
        }
    });
}
