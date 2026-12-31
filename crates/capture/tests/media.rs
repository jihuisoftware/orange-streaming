//! Run against each OS decoder without a camera, a real audio endpoint or a server.
#![cfg(any(windows, target_os = "macos"))]
#[cfg(windows)]
#[path = "media/paths.rs"]
mod paths;
use orange_capture::player::{Players, measure_sync, measure_sync_span};
use orange_program::{
    calibration::Span,
    monitor_feed::SAMPLES,
    scene::{
        ImageStore, Input, Scene,
        capture::Frames,
        media::{Clip, Transport},
    },
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

fn source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/media")
        .join(name)
}
fn record(name: &str, values: serde_json::Value) {
    let Some(dir) = std::env::var_os("ORANGE_NATIVE_MEDIA_REPORT") else {
        return;
    };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).unwrap();
    let report = serde_json::json!({
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION"),
        "real_output_device":false,"measurements":values
    });
    fs::write(
        dir.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}
fn pull(players: &mut Players, tick: u64, frames: &mut Frames) -> [i16; SAMPLES] {
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        let mut pcm = [0; SAMPLES];
        players.sample(tick * SAMPLES as u64, frames, &mut pcm);
        let p = &players.statuses()[0];
        assert_eq!(p.error, None);
        if !p.buffering {
            return pcm;
        }
        assert!(Instant::now() < until, "stalled at {tick}");
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn load(store: &ImageStore, file: &str) -> (Players, PathBuf) {
    let key = store.import_clip(&source(file)).unwrap();
    let library_file = store.media_path(&key).unwrap();
    let mut scene = Scene::new(1, "本地解码".into());
    scene
        .add(Input::Media {
            clip: Clip::new(key),
        })
        .unwrap();
    let mut players = Players::default();
    players.sync(store, &scene).unwrap();
    let start = Instant::now();
    if let Err(reason) = players.prepare(Duration::from_secs(12)) {
        let format = match file {
            "pulses.mp4" => "mp4",
            "stereo.mp3" => "mp3",
            "stereo.m4a" => "m4a",
            _ => "unknown",
        };
        let cause = match reason {
            "媒体预加载超时" => "timeout",
            "Windows 无法打开此媒体文件" | "Windows 无法打开本地媒体流" => "open",
            "Windows 无法读取本地媒体流" => "decoder",
            "媒体解码失败，请检查文件和系统解码器" => "decoder",
            "无法读取媒体时长" | "媒体时长无效" => "duration",
            "MP4 中没有可用视频轨道" | "没有可用音轨" | "没有可解码的视频帧" => {
                "track"
            }
            "不支持此媒体音轨格式" | "音频块长度无效" => "format",
            "音频时间戳异常" | "视频时间戳异常" => "clock",
            _ => "other",
        };
        eprintln!(
            "Media preparation {format} {cause} {}",
            start.elapsed().as_millis()
        );
        panic!("native media preparation failed: {reason}");
    }
    (players, library_file)
}

// A UI player stops asynchronously. Give the decoder a chance to release
// its file pin before TempDir tries to remove the disposable media library.
fn retire(players: Players, _file: &std::path::Path) {
    drop(players);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::OpenOptions::new().read(true).share_mode(0).open(_file) {
                Ok(_) => break,
                Err(error) if error.raw_os_error() == Some(32) && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(error) => panic!("native media pin was not released: {error}"),
            }
        }
    }
}

#[test]
fn local_mp4_has_real_video_audio_and_seekable_transport() {
    let root = orange_program::local_media::scratch().unwrap();
    let (mut p, library_file) = load(&ImageStore::new(root.path()), "pulses.mp4");
    let mut frames = Frames::new();
    let mut peaks = vec![];
    for t in 0..35 {
        let pcm = pull(&mut p, t, &mut frames);
        peaks.push(pcm.iter().map(|n| n.unsigned_abs()).max().unwrap());
    }
    assert!(peaks.iter().any(|v| *v > 900));
    let image = frames[&1].clone();
    assert_eq!(image.dimensions(), (320, 180));
    let yellow = image.get_pixel(60, 50).0;
    assert!(
        yellow[0] > 160 && yellow[1] > 160 && yellow[2] < 60,
        "{yellow:?}"
    );
    let mark = p.statuses()[0].position;
    p.control(1, Transport::Pause);
    for tick in 35..46 {
        assert_eq!(pull(&mut p, tick, &mut frames), [0; SAMPLES]);
        assert!(std::sync::Arc::ptr_eq(&image, &frames[&1]));
        assert_eq!(p.statuses()[0].position, mark);
    }
    p.control(1, Transport::Play);
    pull(&mut p, 46, &mut frames);
    assert_eq!(p.statuses()[0].position, mark + SAMPLES as u64);
    p.control(1, Transport::Restart);
    pull(&mut p, 47, &mut frames);
    assert_eq!(p.statuses()[0].position, 0);
    record(
        "movie",
        serde_json::json!({"size":image.dimensions(),"yellow":yellow,"peaks":peaks,"pause_position":mark,"restart_position":p.statuses()[0].position}),
    );
    retire(p, &library_file);
}

#[test]
fn calibration_preserves_offsets_and_can_cancel() {
    let path = source("pulses.mp4");
    let report = measure_sync(&path, |_| true).unwrap();
    assert!(report.pairs.len() >= 15);
    for target in [-200., 0., 200.] {
        let hits = report
            .pairs
            .iter()
            .filter(|m| (m.offset_ms - target).abs() < 12.)
            .count();
        assert!(hits >= 4, "{target} ms: {:?}", report.pairs);
    }
    assert_eq!(
        measure_sync_span(&path, Span::Full, |v| v < 15).unwrap_err(),
        "检测已取消"
    );
    record("sync", serde_json::to_value(report).unwrap());
}
fn energy(pcm: &[i16], hz: f64) -> f64 {
    let (mut a, mut b) = (0., 0.);
    for (i, &v) in pcm.iter().enumerate() {
        let phase = std::f64::consts::TAU * hz * i as f64 / 48000.;
        a += f64::from(v) * phase.cos();
        b += f64::from(v) * phase.sin();
    }
    2. * a.hypot(b) / pcm.len() as f64
}
#[test]
fn stereo_music_is_downmixed_and_resampled_to_the_programme_clock() {
    let root = orange_program::local_media::scratch().unwrap();
    let store = ImageStore::new(root.path());
    for file in ["stereo.mp3", "stereo.m4a"] {
        let (mut p, library_file) = load(&store, file);
        let mut frames = Frames::new();
        let mut pcm = vec![];
        for t in 0..30 {
            let block = pull(&mut p, t, &mut frames);
            if t >= 5 {
                pcm.extend(block)
            }
            assert!(frames.is_empty());
        }
        assert_eq!(pcm.len(), 48000);
        let left = energy(&pcm, 440.);
        let right = energy(&pcm, 660.);
        let other = energy(&pcm, 1250.);
        assert!(
            left > 1700. && right > 1600. && other < 120.,
            "{file} {left} {right} {other}"
        );
        for t in 30..60 {
            pull(&mut p, t, &mut frames);
        }
        assert!(p.statuses()[0].finished);
        assert_eq!(pull(&mut p, 60, &mut frames), [0; SAMPLES]);
        record(
            file,
            serde_json::json!({"duration_samples":p.statuses()[0].duration,"measured_samples":pcm.len(),"amplitudes":{"440":left,"660":right,"1250":other}}),
        );
        retire(p, &library_file);
    }
}
