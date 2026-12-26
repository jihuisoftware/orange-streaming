//! Independent audio and colour markers outside a non-frame-aligned edit.
use super::*;
use orange_program::scene::media::Trim;

pub(super) const RANGE: Trim = Trim {
    start_ms: 1200,
    end_ms: Some(4157),
};

#[test]
#[ignore = "requires native audio decoding and FFmpeg"]
fn compressed_and_pcm_audio_trim_to_identical_logical_lengths() {
    use orange_capture::player::Players;
    for ext in ["mp3", "m4a", "wav"] {
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(dir.path());
        let file = dir.path().join(format!("audio.{ext}"));
        assert!(tool("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i",
            "aevalsrc='if(between(t,1,2.5),0.17*sin(2*PI*700*t),0.17*sin(2*PI*1700*t))':s=48000:d=3"])
            .arg(&file).status().unwrap().success());
        let mut clip = Clip::new(store.import_clip(&file).unwrap());
        clip.trim = Trim {
            start_ms: 1200,
            end_ms: Some(2017),
        };
        let mut scene = Scene::new(1, "Audio".into());
        scene.add(Input::Media { clip }).unwrap();
        let mut players = Players::default();
        players.sync(&store, &scene).unwrap();
        players.prepare(Duration::from_secs(8)).unwrap();
        let mut pcm = Vec::new();
        let mut frames = Default::default();
        let until = Instant::now() + Duration::from_secs(8);
        for tick in 0..22 {
            loop {
                let mut block = [0; 1920];
                players.sample(tick * 1920, &mut frames, &mut block);
                let state = players.statuses().remove(0);
                assert!(state.error.is_none(), "{ext}: {:?}", state.error);
                assert_eq!(state.duration, 817 * 48);
                if !state.buffering {
                    pcm.extend_from_slice(&block);
                    break;
                }
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        assert!(players.statuses()[0].finished && frames.is_empty());
        assert!(pcm[817 * 48..].iter().all(|v| *v == 0));
        let mut selected = f64::MAX;
        let mut outside = 0f64;
        for samples in pcm[..817 * 48].as_chunks::<9600>().0 {
            selected = selected.min(amplitude(samples, 0, 700.));
            outside = outside.max(amplitude(samples, 0, 1700.));
        }
        assert!(
            selected > 2000. && outside < 120.,
            "{ext} peaks {selected} {outside}"
        );
        // Reposition a completed preview. The 400 ms remaining after
        // this point are exactly ten blocks at the desktop preview rate.
        let saved = scene.clips().next().unwrap().1;
        for at in [1400, 1980, 1200, 1617] {
            players.seek_preview(1, saved, at * 48).unwrap();
        }
        assert!(!players.ready());
        players.prepare(Duration::from_secs(8)).unwrap();
        let status = players.status_for(1, saved).unwrap();
        assert!(status.paused && !status.finished && !status.buffering);
        assert_eq!(status.source_position(), 1617 * 48);
        let mut held = [0; 1920];
        players.sample(30 * 1920, &mut frames, &mut held);
        assert_eq!(held, [0; 1920]);
        players.control(1, orange_program::scene::media::Transport::Play);
        let until = Instant::now() + Duration::from_secs(8);
        let mut resumed = vec![];
        for tick in 31..=41 {
            loop {
                let mut block = [0; 1920];
                players.sample(tick * 1920, &mut frames, &mut block);
                let state = players.status_for(1, saved).unwrap();
                assert!(state.error.is_none(), "{ext}: {:?}", state.error);
                if !state.buffering {
                    assert_eq!(state.finished, tick == 41);
                    resumed.extend_from_slice(&block);
                    break;
                }
                assert!(Instant::now() < until, "preview seek timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(resumed[400 * 48..].iter().all(|x| *x == 0));
        for chunk in resumed[..400 * 48].as_chunks::<9600>().0 {
            assert!(amplitude(chunk, 0, 700.) > 2000. && amplitude(chunk, 0, 1700.) < 120.);
        }
        let report = json!({"format":ext,"samples":817*48,"silent_tail":true,"min_in_range":selected,"max_outside":outside,
            "preview_seek_ms":1617,"resumed_samples":400*48,"silent_hold":true,"latest_of_four":true});
        eprintln!("Audio trim evidence {report}");
    }
}

pub(super) fn source(store: &ImageStore, root: &Path) -> (Clip, PathBuf) {
    let file = root.join("excerpt.mp4");
    // Red and 1700 Hz surround a green section with a 700 Hz tone.
    let status=tool("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i",
        "color=c=red:s=320x180:r=30:d=5,drawbox=x=0:y=0:w=iw:h=ih:color=lime:t=fill:enable='between(t,1,4.4)'",
        "-f","lavfi","-i","aevalsrc='if(between(t,1,4.4),0.17*sin(2*PI*700*t),0.17*sin(2*PI*1700*t))':s=48000:d=5",
        "-pix_fmt","yuv420p","-c:v","libx264","-preset","ultrafast","-g","60","-c:a","aac"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.trim = RANGE;
    let first = orange_capture::player::video_poster(store, &clip.file).unwrap();
    assert!(first.get_pixel(0, 0)[0] > 200);
    let poster = orange_capture::player::clip_poster(store, &clip).unwrap();
    assert!(poster.get_pixel(0, 0)[1] > 200);
    let srt = root.join("source.srt");
    std::fs::write(&srt,"1\n00:00:00,000 --> 00:00:01,100\nOUTSIDE\n\n2\n00:00:01,520 --> 00:00:02,240\n橘子直播\nOrange Streaming\n\n3\n00:00:02,720 --> 00:00:03,400\n第二段\n\n4\n00:00:03,880 --> 00:00:04,800\n片尾").unwrap();
    (clip, srt)
}

pub(super) fn measure(path: &Path, rgb: &[u8]) -> Value {
    let mut green = 0;
    let mut red = 0;
    for frame in rgb.as_chunks::<{ EDGE * EDGE * 3 }>().0 {
        let [r, g, b] = frame.as_chunks::<3>().0[0];
        green += usize::from(g > 180 && r < 80 && b < 80);
        red += usize::from(r > 180 && g < 80 && b < 80);
    }
    assert_eq!(
        red, 0,
        "a picture from outside the selected section reached an output"
    );
    assert!(green > 150);
    let data = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let samples: Vec<_> = data
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    let mut present = 0usize;
    let mut unwanted = 0f64;
    for chunk in samples.as_chunks::<9600>().0 {
        if amplitude(chunk, 0, 700.) > 2000. {
            present += 1
        }
        unwanted = unwanted.max(amplitude(chunk, 0, 1700.));
    }
    assert!(
        present > 25 && unwanted < 120.,
        "unexpected audio {present} {unwanted}"
    );
    json!({"green_frames":green,"red_frames":red,"selected_windows":present,"max_outside_amplitude":unwanted})
}

#[test]
#[ignore = "requires native playback and FFmpeg"]
fn silent_video_posters_and_reloads_use_the_selected_original_time() {
    use orange_capture::player::{Players, clip_poster};
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let file = tmp.path().join("silent-range.mp4");
    let status=tool("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i",
        "color=c=red:s=160x90:r=30:d=5,drawbox=x=0:y=0:w=iw:h=ih:color=blue:t=fill:enable='between(t,1,2.5)'",
        "-pix_fmt","yuv420p","-c:v","libx264","-g","25","-an"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    let mut players = Players::default();
    for (ms, channel) in [(1300, 2), (3200, 0), (2000, 2)] {
        clip.trim = Trim {
            start_ms: ms,
            end_ms: Some(ms + 400),
        };
        let poster = clip_poster(&store, &clip).unwrap();
        assert!(
            poster.get_pixel(0, 0)[channel] > 200,
            "wrong poster at {ms}"
        );
        let mut scene = Scene::new(1, "Video only".into());
        scene.add(Input::Media { clip: clip.clone() }).unwrap();
        players.sync(&store, &scene).unwrap();
        assert!(!players.ready());
        players.prepare(Duration::from_secs(5)).unwrap();
        let mut frames = Default::default();
        let mut pcm = [0; 1920];
        players.sample(0, &mut frames, &mut pcm);
        assert_eq!(players.displayed_sample(1), Some(u64::from(ms) * 48));
        assert!(frames[&1].get_pixel(0, 0)[channel] > 200);
        assert_eq!(players.prepared_audio(1), Some(false));
        assert!(pcm.iter().all(|v| *v == 0));
    }
    eprintln!("Silent trim evidence {{\"posters\":3,\"decoded_frames\":3,\"audio_track\":false}}");
}
