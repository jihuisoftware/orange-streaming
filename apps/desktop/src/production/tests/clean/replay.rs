//! Saved recording-only pictures and sound must never reach the live receivers.
mod postroll;
mod stills;
use super::*;
use orange_program::{scene::media::Clip, video::Rate};
use std::path::Path;

fn ffmpeg() -> Command {
    Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
}

fn input(dir: &Path) -> Editor {
    let file = dir.join("private.wav");
    assert!(
        ffmpeg()
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=1350:sample_rate=48000:duration=16",
                "-c:a",
                "pcm_s16le",
                "-n"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let store = ImageStore::new(&background::root());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.sends.stream = false;
    clip.sends.recording = true;
    clip.sends.monitor = false;
    clip.repeat = true;
    let mut scene = Scene::new(1, "Replay isolation".into());
    scene.background = [12, 215, 27];
    scene.add(Input::Media { clip }).unwrap();
    scene.add(Input::Solid { rgb: [222, 26, 12] }).unwrap();
    scene.layers[1].overlay = true;
    let mut deck = Deck::default();
    deck.scenes[0] = scene;
    let mut editor = Editor::with_assets(deck, Ok(store)).independent();
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(12);
    while editor.ready().is_none() {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.edit(ui, |_| Ok(())));
        });
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(15));
    }
    editor
}

fn inspect(path: &Path, private: bool) -> Value {
    let decode = |args: &[&str]| {
        let out = ffmpeg()
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args(args)
            .arg("pipe:1")
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        out.stdout
    };
    let video = decode(&[
        "-an",
        "-vf",
        "scale=8:8:flags=area",
        "-pix_fmt",
        "rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
    ]);
    let (frames, extra) = video.as_chunks::<192>();
    assert!(frames.len() >= 25 && extra.is_empty());
    for frame in frames {
        for &[r, g, b] in frame.as_chunks::<3>().0 {
            if private {
                assert!(g > 175 && r < 55 && b < 65, "private {r} {g} {b}");
            } else {
                assert!(r > 175 && g < 65 && b < 55, "public {r} {g} {b}");
            }
        }
    }
    let audio = decode(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let samples = audio.as_chunks::<2>().0;
    assert!(samples.len() >= 48000);
    let peak = samples
        .iter()
        .map(|pair| i16::from_le_bytes(*pair).unsigned_abs())
        .max()
        .unwrap();
    if private {
        assert!(peak > 2000);
    } else {
        assert!(peak <= 5, "recording sound escaped: {peak}");
    }
    json!({"frames":frames.len(),"peak":peak,"samples":samples.len()})
}

fn observe(panel: &Panel, ready: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let s = panel.instant.observation().expect("preview closed");
        if ready(&s) {
            return s;
        }
        assert!(Instant::now() < until, "preview {s}");
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
#[ignore = "requires an isolated studio profile, packaged worker, FFmpeg and native playback"]
fn saved_replay_stays_private_while_both_outputs_and_recording_continue() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) = prepare(&format!("live-replay-{}", rate.fps()));
        let mut editor = input(&dir);
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = ports
            .each_ref()
            .map(|p| p.local_addr().unwrap().to_string());
        drop(ports);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        panel.profile.rate = rate;
        panel.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        panel.recording.as_mut().unwrap().clean = true;
        panel.open = true;
        begin(&mut panel, &editor);
        let ctx = egui::Context::default();
        let click = |p: &mut Panel, e: &mut Editor, label: &str| {
            preload::click_in(&ctx, p, e, label, &["studio-check"]);
        };
        let status = |p: &Panel, check: fn(&Value) -> bool| wait(p.active.as_ref().unwrap(), check);
        let initial = status(&panel, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 800
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        let session = initial["session_id"].as_str().unwrap();
        assert_eq!(initial["recording"]["clean"], true);
        click(&mut panel, &mut editor, "开启缓存");
        status(&panel, |s| {
            s["recording"]["replay"]["available_ms"]
                .as_u64()
                .unwrap_or(0)
                >= 3400
        });
        click(&mut panel, &mut editor, "保存回放  F4");
        let one = status(&panel, |s| {
            s["recording"]["replay"]["last"]["clip"]["number"] == 1
        });
        assert_eq!(one["recording"]["replay"]["last"]["registered"], true);
        click(&mut panel, &mut editor, "静音查看回放");
        let playing = observe(&panel, |s| {
            s["peak"].as_u64().unwrap_or_default() > 2000
                && s["rgb"][1].as_u64().unwrap_or_default() > 170
        });
        click(&mut panel, &mut editor, "暂停");
        let held = observe(&panel, |s| s["paused"] == true && s["rgb"].is_array());
        thread::sleep(Duration::from_millis(180));
        assert_eq!(panel.instant.observation().unwrap(), held);
        click(&mut panel, &mut editor, "逐帧对齐音画");
        let waveform = observe(&panel, |s| s["waveform"].as_u64().unwrap_or_default() > 300);
        click(&mut panel, &mut editor, "返回静音回放");
        observe(&panel, |s| s["paused"] == true && s["rgb"].is_array());
        click(&mut panel, &mut editor, "保存回放  F4");
        let two = status(&panel, |s| {
            s["recording"]["replay"]["last"]["clip"]["number"] == 2
        });
        assert_eq!(two["recording"]["replay"]["last"]["registered"], true);
        assert_eq!(panel.instant.observation().unwrap()["number"], 1);
        click(&mut panel, &mut editor, "查看最新回放");
        let second = observe(&panel, |s| {
            s["number"] == 2 && s["rgb"][1].as_u64().unwrap_or_default() > 170
        });
        click(&mut panel, &mut editor, "关闭回放预览");
        assert!(panel.instant.observation().is_none());
        click(&mut panel, &mut editor, "关闭并清空");
        let end = status(&panel, |s| s["recording"]["replay"]["seconds"] == 0);
        assert_eq!(end["recording"]["state"], "recording");
        assert_eq!(end["recording"]["replay"]["count"], 2);
        assert_eq!(end["recording"]["replay"]["revision"], 4);
        assert_eq!(end["scene"]["version"], initial["scene"]["version"]);
        for i in 0..2 {
            assert_eq!(
                end["destinations"][i]["connection"],
                initial["destinations"][i]["connection"]
            );
            assert_eq!(end["destinations"][i]["state"], "sending");
        }
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let history = orange_sessions::record(&background::root(), 1, session).unwrap();
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        assert_eq!(history.saved_clips.len(), 2);
        let clips = history
            .saved_clips
            .iter()
            .map(|c| {
                let info = inspect(Path::new(&c.path), true);
                assert_eq!(info["frames"], c.frames);
                info
            })
            .collect::<Vec<_>>();
        let public = ["wide.flv", "tall.flv"].map(|f| inspect(&dir.join(f), false));
        let original = inspect(Path::new(&history.recordings[0].path), true);
        println!(
            "Live replay evidence {}",
            json!({"fps":rate.fps(),"playing":playing,"held":held,
            "waveform":waveform,"second":second,"same_connections":true,
            "buffer_revision":4,"public":public,"recording":original,"clips_newest_first":clips})
        );
    }
}
