//! The only file locked is a generated MP4 inside a fresh temporary profile.
use super::{
    pattern::{start_executable, wait_exit},
    profiles::{ID, config, finish, wait, worker},
    standby::{evidence, switch},
    *,
};
use orange_program::{
    scene::{ImageStore, Input, Rect, Scene},
    video::{Profile, Resolution},
};
use std::os::windows::io::AsRawHandle;
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{LockFile, UnlockFile},
};

fn replace(addr: &str, expected: u64, backup: Value) -> Value {
    admin(
        addr,
        json!({"command":"replace_backup","session_id":ID,"expected":expected,"backup":backup}),
    )
}
fn applied(addr: &str, expected: u64, backup: Value) -> u64 {
    let reply = replace(addr, expected, backup);
    assert_eq!(reply["accepted"], expected + 1, "{reply}");
    let s = wait(addr, |s| {
        s["standby"]["revision"] == expected + 1 && s["standby"]["pending"] == false
    });
    assert_eq!(s["standby"]["active"], true);
    assert_eq!(s["standby"]["backup_missing"], false);
    s["standby"]["sample_48k"].as_u64().unwrap()
}
fn hold(addr: &str, sample: u64) {
    wait(addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|n| n * 48 > sample + 38400)
    });
}

fn verify(file: &Path, times: &[u64; 6], origin: u64) -> Value {
    let frames = packets(file, "v");
    let audio = packets(file, "a");
    assert!(
        frames
            .windows(2)
            .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
    );
    assert!(
        audio
            .windows(2)
            .all(|w| (0.020..0.023).contains(&(seconds(&w[1]) - seconds(&w[0]))))
    );
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            "scale=80:80:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pictures = raw.as_chunks::<19200>().0;
    assert_eq!(pictures.len(), frames.len());
    let at = times.map(|sample| ((sample - origin) / 1920) as usize);
    assert!(at[0] > 8 && pictures.len() > at[5] + 8);
    assert!(at.windows(2).all(|w| w[1] > w[0] + 8), "{at:?}");
    assert!(at[4] - at[3] >= 40);
    for (i, pic) in pictures.iter().enumerate() {
        // Compare the actual centre of the restored clip, not just the
        // coloured scene background. It must start at zero and keep moving.
        if (at[3]..at[4]).contains(&i) {
            let offset = i - at[3];
            let pos = (25 * 80 + 40) * 3;
            let rgb = &pic[pos..pos + 3];
            if offset < 19 {
                assert!(
                    rgb[0] > 165 && rgb[1] < 60,
                    "restored first frame {i}: {rgb:?}"
                );
            }
            if (32..40).contains(&offset) {
                assert!(rgb[0] < 70 && rgb[1] > 80, "restored video {i}: {rgb:?}");
            }
        }
        let expected = match at.partition_point(|t| *t <= i) {
            0 | 6 => [224u8, 30, 28],
            1 | 4 => [140, 28, 181],
            2 | 5 => [19, 29, 42],
            3 => [24, 45, 197],
            _ => unreachable!(),
        };
        assert!(
            pic[..3]
                .iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) < 28),
            "wrong cover at {i}: {:?}, expected {expected:?} {at:?}",
            &pic[..3]
        );
    }
    let sound = decode(file, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let pcm = sound
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect::<Vec<_>>();
    let peak = pcm[(at[0] + 5) * 1920..(at[5] - 5) * 1920]
        .iter()
        .map(|v| v.unsigned_abs())
        .max()
        .unwrap();
    assert!(peak <= 2, "audible backup {peak}");
    assert!(super::media::amplitude(&pcm, 9600, 500.) > 3400.);
    assert!(super::media::amplitude(&pcm, pcm.len() - 14400, 500.) > 3400.);
    json!({"frames":frames.len(),"audio":audio.len(),"boundaries":at,"cover_peak":peak})
}

#[test]
#[ignore = "requires Windows Media Foundation and FFmpeg, generated MP4 locked temporarily"]
fn locked_backup_recovers_while_primary_stays_covered() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let profile_dir = root.join("Orange Streaming");
    let store = ImageStore::new(&profile_dir);
    let profile = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let mut cfg = config(root, &profile);
    let mut music = super::media::generate(&store, root, "wav");
    music.repeat = true;
    let mut primary = Scene::new(1, "private primary".into());
    primary.background = [224, 30, 28];
    primary.add(Input::Media { clip: music }).unwrap();
    let mut clip = super::media::generate(&store, root, "mp4");
    let path = store.media_path(&clip.file).unwrap();
    clip.stretch = true;
    let mut standby = Scene::new(4, "private loop".into());
    standby.background = [140, 28, 181];
    standby.add(Input::Media { clip }).unwrap();
    standby.layers[0].landscape.bounds = Rect {
        x: 100,
        y: 100,
        w: 800,
        h: 800,
    };
    standby.layers[0].portrait.bounds = standby.layers[0].landscape.bounds;
    let standby = orange_program::standby::silent_copy(&standby).unwrap();
    let movie = json!({"mode":"scene","scene":standby});
    let builtin = json!({"mode":"builtin"});
    let mut card = Scene::new(5, "private blue".into());
    card.background = [24, 45, 197];
    let blue = json!({"mode":"scene","scene":card});
    cfg["scene"] = json!(primary);
    cfg["local_backup"] = json!(standby);
    cfg["mix"] = json!({});
    cfg["recording"]["container"] = "mp4".into();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("net{i}")));
    let (mut process, addr) = start_executable(
        &worker(),
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let live = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|all| all.len() == 2 && all.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(
        replace(&addr, 0, builtin.clone())["error"],
        "standby changed"
    );
    std::thread::sleep(Duration::from_millis(1150));
    let on = switch(&addr, 0, true, None);
    let start = on["standby"]["sample_48k"].as_u64().unwrap();
    hold(&addr, start);
    let file = std::fs::File::open(&path).unwrap();
    // Windows byte-range locks also prevent the next loop from reading
    // an already cached file. No overwrite, deletion or external device.
    let handle = HANDLE(file.as_raw_handle());
    let len = u32::try_from(file.metadata().unwrap().len()).unwrap();
    unsafe {
        LockFile(handle, 0, 0, len, 0).unwrap();
    }
    let clock = Instant::now();
    let lost = wait(&addr, |s| {
        s["standby"]["backup_missing"] == true
            && s["standby"]["sample_48k"]
                .as_u64()
                .is_some_and(|t| t > start)
    });
    let elapsed = clock.elapsed().as_millis();
    let missing = lost["standby"]["sample_48k"].as_u64().unwrap();
    assert_eq!(lost["standby"]["active"], true);
    assert_eq!(
        replace(&addr, 1, movie.clone())["error"],
        "invalid standby scene"
    );
    hold(&addr, missing);
    let card_at = applied(&addr, 1, blue);
    assert_eq!(
        replace(&addr, 1, builtin.clone())["error"],
        "standby changed"
    );
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_standby","session_id":ID,"active":false,"expected":1,"scene_version":0})
        )["error"],
        "standby changed"
    );
    unsafe {
        UnlockFile(handle, 0, 0, len, 0).unwrap();
    }
    drop(file);
    let mut invalid = Scene::new(8, "private forbidden".into());
    invalid
        .add(Input::Avatar {
            digest: "3".repeat(64),
        })
        .unwrap();
    assert_eq!(
        replace(&addr, 2, json!({"mode":"scene","scene":invalid}))["error"],
        "invalid standby scene"
    );
    assert_eq!(
        admin(&addr, json!({"command":"snapshot"}))["standby"]["revision"],
        2
    );
    hold(&addr, card_at);
    let repaired = applied(&addr, 2, movie);
    hold(&addr, repaired + 48000);
    let safe = applied(&addr, 3, builtin);
    hold(&addr, safe);
    let off = switch(&addr, 4, false, Some(0));
    let end = off["standby"]["sample_48k"].as_u64().unwrap();
    hold(&addr, end + 24000);
    let local = finish(&mut process, &addr, root, &profile);
    let times = [start, missing, card_at, repaired, safe, end];
    let mut result =
        json!({"lock_to_observation_ms":elapsed,"sample_48k":times,"mp4":verify(&local,&times,0)});
    for (index, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let name = ["wide", "tall"][index];
        let dest = live["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == name)
            .unwrap();
        result[name] = verify(
            &root.join(format!("net{index}.flv")),
            &times,
            dest["source_origin_ms"].as_u64().unwrap() * 48,
        );
    }
    let mut diag = vec![];
    orange_sessions::export(&profile_dir, 1, ID, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert!(
        !text.contains("private ")
            && !text.contains("127.0.0.1")
            && text.contains("备用媒体不可用")
    );
    assert_eq!(text.matches("更换备用画面").count(), 2);
    assert_eq!(text.matches("改用内置暂停画面").count(), 1);
    eprintln!("{result}");
    if let Some(dir) = evidence("file-fault") {
        std::fs::write(dir.join("result.json"), result.to_string()).unwrap();
        std::fs::write(dir.join("diagnostics.jsonl"), text).unwrap();
    }
}
